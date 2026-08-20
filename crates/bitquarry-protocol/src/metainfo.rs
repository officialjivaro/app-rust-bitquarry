//! Normalized BitTorrent v1 metainfo parsing.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;

use sha1::{Digest, Sha1};

use crate::bencode::{self, DecodeError, Value};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Metainfo {
    /// SHA-1 of the exact encoded top-level `info` dictionary.
    pub info_hash: [u8; 20],
    pub name: String,
    pub piece_length: u64,
    pub piece_hashes: Vec<[u8; 20]>,
    /// Paths are relative to the selected download directory. A multi-file
    /// path includes the torrent's root `name` as its first component.
    pub files: Vec<TorrentFile>,
    pub total_length: u64,
    pub tracker_tiers: Vec<Vec<String>>,
    pub private: bool,
    pub kind: MetainfoKind,
}

impl Metainfo {
    pub fn from_bytes(input: &[u8]) -> Result<Self, MetainfoError> {
        let document = bencode::decode(input).map_err(MetainfoError::Bencode)?;
        let root = dictionary(document.value(), "metainfo")?;
        let info_value = get(root, b"info").ok_or(MetainfoError::MissingField("info"))?;
        let info = dictionary(info_value, "info")?;
        let raw_info = document
            .top_level_info_bytes()
            .ok_or(MetainfoError::MissingField("info"))?;

        let meta_version = match get(info, b"meta version") {
            Some(value) => {
                let version = integer(value, "info.meta version")?;
                if version != 2 {
                    return Err(MetainfoError::InvalidField {
                        field: "info.meta version",
                        reason: "only meta version 2 is defined",
                    });
                }
                Some(version)
            }
            None => None,
        };
        let has_file_tree = get(info, b"file tree").is_some();
        if meta_version == Some(2) && !has_file_tree {
            return Err(MetainfoError::InvalidField {
                field: "info.file tree",
                reason: "meta version 2 requires a file tree",
            });
        }
        if has_file_tree && meta_version != Some(2) {
            return Err(MetainfoError::InvalidField {
                field: "info.meta version",
                reason: "a v2 file tree requires meta version 2",
            });
        }
        let has_v2_markers = meta_version == Some(2);
        let has_pieces = get(info, b"pieces").is_some();
        let has_legacy_layout = get(info, b"length").is_some() || get(info, b"files").is_some();
        if has_v2_markers && (!has_pieces || !has_legacy_layout) {
            return Err(MetainfoError::UnsupportedV2Only);
        }
        if !has_pieces {
            return Err(MetainfoError::MissingField("info.pieces"));
        }

        let name = text(
            get(info, b"name").ok_or(MetainfoError::MissingField("info.name"))?,
            "info.name",
        )?;
        validate_component_for_field(&name, "info.name")?;

        let piece_length_i64 = integer(
            get(info, b"piece length").ok_or(MetainfoError::MissingField("info.piece length"))?,
            "info.piece length",
        )?;
        let piece_length = u64::try_from(piece_length_i64)
            .ok()
            .filter(|length| *length > 0 && *length <= u64::from(u32::MAX))
            .ok_or(MetainfoError::InvalidField {
                field: "info.piece length",
                reason: "must be between 1 and u32::MAX",
            })?;

        let (files, total_length) = parse_files(info, &name)?;
        let pieces = bytes(
            get(info, b"pieces").ok_or(MetainfoError::MissingField("info.pieces"))?,
            "info.pieces",
        )?;
        if pieces.len() % 20 != 0 {
            return Err(MetainfoError::InvalidField {
                field: "info.pieces",
                reason: "length must be a multiple of 20 bytes",
            });
        }

        let expected_piece_count = if total_length == 0 {
            0
        } else {
            ((total_length - 1) / piece_length) + 1
        };
        if expected_piece_count > u64::from(u32::MAX) {
            return Err(MetainfoError::InvalidField {
                field: "info.pieces",
                reason: "piece count exceeds the v1 wire protocol range",
            });
        }
        let actual_piece_count = pieces.len() / 20;
        if u64::try_from(actual_piece_count).ok() != Some(expected_piece_count) {
            return Err(MetainfoError::PieceCountMismatch {
                expected: expected_piece_count,
                actual: actual_piece_count,
            });
        }
        let piece_hashes = pieces
            .chunks_exact(20)
            .map(|chunk| {
                let mut hash = [0_u8; 20];
                hash.copy_from_slice(chunk);
                hash
            })
            .collect();

        let private = match get(info, b"private") {
            None => false,
            Some(value) => match integer(value, "info.private")? {
                0 => false,
                1 => true,
                _ => {
                    return Err(MetainfoError::InvalidField {
                        field: "info.private",
                        reason: "must be 0 or 1",
                    });
                }
            },
        };

        let digest = Sha1::digest(raw_info);
        let mut info_hash = [0_u8; 20];
        info_hash.copy_from_slice(&digest);

        Ok(Self {
            info_hash,
            name,
            piece_length,
            piece_hashes,
            files,
            total_length,
            tracker_tiers: parse_tracker_tiers(root)?,
            private,
            kind: if has_v2_markers {
                MetainfoKind::HybridV1
            } else {
                MetainfoKind::V1
            },
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetainfoKind {
    V1,
    /// A BEP 52 hybrid accepted through its complete v1 compatibility fields.
    HybridV1,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TorrentFile {
    pub path: Vec<String>,
    pub length: u64,
    pub offset: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MetainfoError {
    Bencode(DecodeError),
    RootMustBeDictionary(&'static str),
    MissingField(&'static str),
    WrongType(&'static str),
    InvalidUtf8(&'static str),
    InvalidField {
        field: &'static str,
        reason: &'static str,
    },
    UnsafePathComponent {
        field: &'static str,
        component: String,
        reason: PathComponentError,
    },
    ConflictingFilePath(Vec<String>),
    TotalLengthOverflow,
    PieceCountMismatch {
        expected: u64,
        actual: usize,
    },
    UnsupportedV2Only,
}

impl fmt::Display for MetainfoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bencode(error) => error.fmt(formatter),
            Self::RootMustBeDictionary(field) => write!(formatter, "{field} must be a dictionary"),
            Self::MissingField(field) => write!(formatter, "missing required field {field}"),
            Self::WrongType(field) => write!(formatter, "{field} has the wrong bencode type"),
            Self::InvalidUtf8(field) => write!(formatter, "{field} is not valid UTF-8"),
            Self::InvalidField { field, reason } => write!(formatter, "invalid {field}: {reason}"),
            Self::UnsafePathComponent {
                field,
                component,
                reason,
            } => write!(
                formatter,
                "unsafe Windows path component {component:?} in {field}: {reason}"
            ),
            Self::ConflictingFilePath(path) => {
                write!(
                    formatter,
                    "file path conflicts on Windows: {}",
                    path.join("/")
                )
            }
            Self::TotalLengthOverflow => formatter.write_str("total torrent length overflows u64"),
            Self::PieceCountMismatch { expected, actual } => write!(
                formatter,
                "piece hash count mismatch: expected {expected}, found {actual}"
            ),
            Self::UnsupportedV2Only => {
                formatter.write_str("BitTorrent v2-only metainfo is not supported")
            }
        }
    }
}

impl std::error::Error for MetainfoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bencode(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PathComponentError {
    Empty,
    Dot,
    DotDot,
    Separator,
    InvalidCharacter(char),
    ControlCharacter,
    TrailingDotOrSpace,
    ReservedWindowsName,
    TooLong,
}

impl fmt::Display for PathComponentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("component is empty"),
            Self::Dot => formatter.write_str("'.' is not a file name"),
            Self::DotDot => formatter.write_str("'..' would escape the download directory"),
            Self::Separator => formatter.write_str("component contains a path separator"),
            Self::InvalidCharacter(character) => {
                write!(
                    formatter,
                    "component contains Windows-reserved character {character:?}"
                )
            }
            Self::ControlCharacter => formatter.write_str("component contains a control character"),
            Self::TrailingDotOrSpace => formatter.write_str("component ends with a dot or space"),
            Self::ReservedWindowsName => {
                formatter.write_str("component is a reserved Windows name")
            }
            Self::TooLong => formatter.write_str("component exceeds 255 UTF-16 code units"),
        }
    }
}

impl std::error::Error for PathComponentError {}

/// Validates one path component using conservative Windows filename rules.
pub fn validate_windows_path_component(component: &str) -> Result<(), PathComponentError> {
    if component.is_empty() {
        return Err(PathComponentError::Empty);
    }
    if component == "." {
        return Err(PathComponentError::Dot);
    }
    if component == ".." {
        return Err(PathComponentError::DotDot);
    }
    if component.contains('/') || component.contains('\\') {
        return Err(PathComponentError::Separator);
    }
    if component.ends_with('.') || component.ends_with(' ') {
        return Err(PathComponentError::TrailingDotOrSpace);
    }
    if component.chars().any(char::is_control) {
        return Err(PathComponentError::ControlCharacter);
    }
    if let Some(character) = component
        .chars()
        .find(|character| matches!(character, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return Err(PathComponentError::InvalidCharacter(character));
    }
    if component.encode_utf16().count() > 255 {
        return Err(PathComponentError::TooLong);
    }

    let basename = component
        .split('.')
        .next()
        .unwrap_or(component)
        .to_uppercase();
    let basename_bytes = basename.as_bytes();
    let reserved = matches!(basename.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (basename_bytes.len() == 4
            && (&basename_bytes[..3] == b"COM" || &basename_bytes[..3] == b"LPT")
            && matches!(basename_bytes[3], b'1'..=b'9'))
        || matches!(
            basename.as_str(),
            "COM¹" | "COM²" | "COM³" | "LPT¹" | "LPT²" | "LPT³"
        );
    if reserved {
        return Err(PathComponentError::ReservedWindowsName);
    }
    Ok(())
}

type Dictionary<'a> = [(Cow<'a, [u8]>, Value<'a>)];

fn dictionary<'value, 'data>(
    value: &'value Value<'data>,
    field: &'static str,
) -> Result<&'value Dictionary<'data>, MetainfoError> {
    value
        .as_dictionary()
        .ok_or(MetainfoError::RootMustBeDictionary(field))
}

fn get<'value, 'data>(
    dictionary: &'value Dictionary<'data>,
    key: &[u8],
) -> Option<&'value Value<'data>> {
    dictionary
        .binary_search_by(|(entry_key, _)| entry_key.as_ref().cmp(key))
        .ok()
        .map(|index| &dictionary[index].1)
}

fn bytes<'value>(
    value: &'value Value<'_>,
    field: &'static str,
) -> Result<&'value [u8], MetainfoError> {
    value.as_bytes().ok_or(MetainfoError::WrongType(field))
}

fn integer(value: &Value<'_>, field: &'static str) -> Result<i64, MetainfoError> {
    value.as_integer().ok_or(MetainfoError::WrongType(field))
}

fn text(value: &Value<'_>, field: &'static str) -> Result<String, MetainfoError> {
    let value =
        std::str::from_utf8(bytes(value, field)?).map_err(|_| MetainfoError::InvalidUtf8(field))?;
    Ok(value.to_owned())
}

fn parse_files(
    info: &Dictionary<'_>,
    root_name: &str,
) -> Result<(Vec<TorrentFile>, u64), MetainfoError> {
    match (get(info, b"length"), get(info, b"files")) {
        (Some(_), Some(_)) => Err(MetainfoError::InvalidField {
            field: "info",
            reason: "must contain exactly one of length or files",
        }),
        (None, None) => Err(MetainfoError::MissingField("info.length or info.files")),
        (Some(length), None) => {
            let length = nonnegative_length(length, "info.length")?;
            Ok((
                vec![TorrentFile {
                    path: vec![root_name.to_owned()],
                    length,
                    offset: 0,
                }],
                length,
            ))
        }
        (None, Some(files)) => {
            let files = files
                .as_list()
                .ok_or(MetainfoError::WrongType("info.files"))?;
            if files.is_empty() {
                return Err(MetainfoError::InvalidField {
                    field: "info.files",
                    reason: "must contain at least one file",
                });
            }

            let mut normalized_files = Vec::with_capacity(files.len());
            let mut total_length = 0_u64;
            let mut file_paths = HashSet::new();
            let mut directory_paths = HashSet::new();
            for file in files {
                let file = dictionary(file, "info.files[]")?;
                let length = nonnegative_length(
                    get(file, b"length")
                        .ok_or(MetainfoError::MissingField("info.files[].length"))?,
                    "info.files[].length",
                )?;
                let path_values = get(file, b"path")
                    .ok_or(MetainfoError::MissingField("info.files[].path"))?
                    .as_list()
                    .ok_or(MetainfoError::WrongType("info.files[].path"))?;
                if path_values.is_empty() {
                    return Err(MetainfoError::InvalidField {
                        field: "info.files[].path",
                        reason: "must have at least one component",
                    });
                }

                let mut path = Vec::with_capacity(path_values.len() + 1);
                path.push(root_name.to_owned());
                for value in path_values {
                    let component = text(value, "info.files[].path[]")?;
                    validate_component_for_field(&component, "info.files[].path[]")?;
                    path.push(component);
                }
                register_windows_path(&path, &mut file_paths, &mut directory_paths)?;

                let offset = total_length;
                total_length = total_length
                    .checked_add(length)
                    .ok_or(MetainfoError::TotalLengthOverflow)?;
                normalized_files.push(TorrentFile {
                    path,
                    length,
                    offset,
                });
            }
            Ok((normalized_files, total_length))
        }
    }
}

fn nonnegative_length(value: &Value<'_>, field: &'static str) -> Result<u64, MetainfoError> {
    u64::try_from(integer(value, field)?).map_err(|_| MetainfoError::InvalidField {
        field,
        reason: "must be non-negative",
    })
}

fn validate_component_for_field(component: &str, field: &'static str) -> Result<(), MetainfoError> {
    validate_windows_path_component(component).map_err(|reason| {
        MetainfoError::UnsafePathComponent {
            field,
            component: component.to_owned(),
            reason,
        }
    })
}

fn register_windows_path(
    path: &[String],
    file_paths: &mut HashSet<String>,
    directory_paths: &mut HashSet<String>,
) -> Result<(), MetainfoError> {
    let normalized: Vec<String> = path.iter().map(|part| part.to_lowercase()).collect();
    for end in 1..normalized.len() {
        let prefix = path_key(&normalized[..end]);
        if file_paths.contains(&prefix) {
            return Err(MetainfoError::ConflictingFilePath(path.to_vec()));
        }
    }
    let complete = path_key(&normalized);
    if file_paths.contains(&complete) || directory_paths.contains(&complete) {
        return Err(MetainfoError::ConflictingFilePath(path.to_vec()));
    }
    file_paths.insert(complete);
    for end in 1..normalized.len() {
        directory_paths.insert(path_key(&normalized[..end]));
    }
    Ok(())
}

fn path_key(parts: &[String]) -> String {
    parts.join("\0")
}

fn parse_tracker_tiers(root: &Dictionary<'_>) -> Result<Vec<Vec<String>>, MetainfoError> {
    let mut seen = HashSet::new();
    if let Some(announce_list) = get(root, b"announce-list") {
        let tiers = announce_list
            .as_list()
            .ok_or(MetainfoError::WrongType("announce-list"))?;
        let mut normalized = Vec::new();
        for tier in tiers {
            let tier = tier
                .as_list()
                .ok_or(MetainfoError::WrongType("announce-list[]"))?;
            let mut normalized_tier = Vec::new();
            for tracker in tier {
                let tracker = tracker_text(tracker, "announce-list[][]")?;
                if seen.insert(tracker.clone()) {
                    normalized_tier.push(tracker);
                }
            }
            if !normalized_tier.is_empty() {
                normalized.push(normalized_tier);
            }
        }
        return Ok(normalized);
    }

    match get(root, b"announce") {
        Some(value) => Ok(vec![vec![tracker_text(value, "announce")?]]),
        None => Ok(Vec::new()),
    }
}

fn tracker_text(value: &Value<'_>, field: &'static str) -> Result<String, MetainfoError> {
    let tracker = text(value, field)?;
    if tracker.is_empty() || tracker.chars().any(char::is_control) {
        return Err(MetainfoError::InvalidField {
            field,
            reason: "tracker URL must be non-empty and contain no control characters",
        });
    }
    Ok(tracker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bencode::encode_canonical;

    fn owned_bytes(value: impl Into<Vec<u8>>) -> Value<'static> {
        Value::Bytes(Cow::Owned(value.into()))
    }

    fn dictionary(entries: Vec<(&'static [u8], Value<'static>)>) -> Value<'static> {
        Value::Dictionary(
            entries
                .into_iter()
                .map(|(key, value)| (Cow::Borrowed(key), value))
                .collect(),
        )
    }

    fn piece_hashes(count: usize) -> Value<'static> {
        let mut hashes = Vec::with_capacity(count * 20);
        for index in 0..count {
            hashes.extend(std::iter::repeat_n(index as u8, 20));
        }
        owned_bytes(hashes)
    }

    fn torrent(
        info: Value<'static>,
        root_entries: Vec<(&'static [u8], Value<'static>)>,
    ) -> Vec<u8> {
        let mut entries = root_entries;
        entries.push((b"info", info));
        encode_canonical(&dictionary(entries)).unwrap()
    }

    #[test]
    fn parses_single_file_and_hashes_exact_info_dictionary() {
        let info = dictionary(vec![
            (b"length", Value::Integer(5)),
            (b"name", owned_bytes(b"file.txt")),
            (b"piece length", Value::Integer(5)),
            (b"pieces", piece_hashes(1)),
            (b"private", Value::Integer(1)),
        ]);
        let encoded_info = encode_canonical(&info).unwrap();
        let bytes = torrent(
            info,
            vec![(b"announce", owned_bytes(b"https://tracker.example/a"))],
        );
        let metainfo = Metainfo::from_bytes(&bytes).unwrap();

        let expected = Sha1::digest(encoded_info);
        assert_eq!(metainfo.info_hash.as_slice(), expected.as_slice());
        assert_eq!(metainfo.name, "file.txt");
        assert_eq!(metainfo.total_length, 5);
        assert_eq!(metainfo.files[0].path, ["file.txt"]);
        assert_eq!(metainfo.files[0].offset, 0);
        assert!(metainfo.private);
        assert_eq!(metainfo.tracker_tiers, [["https://tracker.example/a"]]);
        assert_eq!(metainfo.kind, MetainfoKind::V1);
    }

    #[test]
    fn normalizes_multi_file_paths_offsets_and_tracker_tiers() {
        let files = Value::List(vec![
            dictionary(vec![
                (b"length", Value::Integer(3)),
                (
                    b"path",
                    Value::List(vec![owned_bytes(b"a"), owned_bytes(b"one.bin")]),
                ),
            ]),
            dictionary(vec![
                (b"length", Value::Integer(7)),
                (b"path", Value::List(vec![owned_bytes(b"two.bin")])),
            ]),
        ]);
        let info = dictionary(vec![
            (b"files", files),
            (b"name", owned_bytes(b"bundle")),
            (b"piece length", Value::Integer(4)),
            (b"pieces", piece_hashes(3)),
        ]);
        let announce_list = Value::List(vec![
            Value::List(vec![
                owned_bytes(b"https://one"),
                owned_bytes(b"https://two"),
            ]),
            Value::List(vec![
                owned_bytes(b"https://one"),
                owned_bytes(b"udp://three:80"),
            ]),
        ]);
        let bytes = torrent(
            info,
            vec![
                (b"announce", owned_bytes(b"https://ignored")),
                (b"announce-list", announce_list),
            ],
        );
        let metainfo = Metainfo::from_bytes(&bytes).unwrap();

        assert_eq!(metainfo.total_length, 10);
        assert_eq!(metainfo.files[0].path, ["bundle", "a", "one.bin"]);
        assert_eq!(metainfo.files[0].offset, 0);
        assert_eq!(metainfo.files[1].path, ["bundle", "two.bin"]);
        assert_eq!(metainfo.files[1].offset, 3);
        assert_eq!(
            metainfo.tracker_tiers,
            [
                vec!["https://one".to_owned(), "https://two".to_owned()],
                vec!["udp://three:80".to_owned()]
            ]
        );
    }

    #[test]
    fn identifies_v2_only_and_accepts_hybrid_v1() {
        let v2_only = dictionary(vec![
            (b"file tree", dictionary(Vec::new())),
            (b"meta version", Value::Integer(2)),
            (b"name", owned_bytes(b"v2")),
            (b"piece length", Value::Integer(16_384)),
        ]);
        assert_eq!(
            Metainfo::from_bytes(&torrent(v2_only, Vec::new())).unwrap_err(),
            MetainfoError::UnsupportedV2Only
        );

        let hybrid = dictionary(vec![
            (b"file tree", dictionary(Vec::new())),
            (b"length", Value::Integer(1)),
            (b"meta version", Value::Integer(2)),
            (b"name", owned_bytes(b"hybrid.bin")),
            (b"piece length", Value::Integer(16_384)),
            (b"pieces", piece_hashes(1)),
        ]);
        let metainfo = Metainfo::from_bytes(&torrent(hybrid, Vec::new())).unwrap();
        assert_eq!(metainfo.kind, MetainfoKind::HybridV1);
    }

    #[test]
    fn rejects_piece_count_mismatches_and_bad_piece_blob_lengths() {
        let info = dictionary(vec![
            (b"length", Value::Integer(6)),
            (b"name", owned_bytes(b"file")),
            (b"piece length", Value::Integer(5)),
            (b"pieces", piece_hashes(1)),
        ]);
        assert!(matches!(
            Metainfo::from_bytes(&torrent(info, Vec::new())),
            Err(MetainfoError::PieceCountMismatch {
                expected: 2,
                actual: 1
            })
        ));

        let info = dictionary(vec![
            (b"length", Value::Integer(1)),
            (b"name", owned_bytes(b"file")),
            (b"piece length", Value::Integer(1)),
            (b"pieces", owned_bytes(vec![0; 19])),
        ]);
        assert!(matches!(
            Metainfo::from_bytes(&torrent(info, Vec::new())),
            Err(MetainfoError::InvalidField {
                field: "info.pieces",
                ..
            })
        ));
    }

    #[test]
    fn rejects_unsafe_windows_path_components() {
        let cases = [
            ("", PathComponentError::Empty),
            (".", PathComponentError::Dot),
            ("..", PathComponentError::DotDot),
            ("a/b", PathComponentError::Separator),
            ("a\\b", PathComponentError::Separator),
            ("bad:name", PathComponentError::InvalidCharacter(':')),
            ("trailing.", PathComponentError::TrailingDotOrSpace),
            ("NUL.txt", PathComponentError::ReservedWindowsName),
            ("com1", PathComponentError::ReservedWindowsName),
            ("LPT².log", PathComponentError::ReservedWindowsName),
        ];
        for (component, expected) in cases {
            assert_eq!(
                validate_windows_path_component(component).unwrap_err(),
                expected,
                "case {component:?}"
            );
        }
        assert!(validate_windows_path_component("a safe file.txt").is_ok());
        assert_eq!(
            validate_windows_path_component(&"x".repeat(256)).unwrap_err(),
            PathComponentError::TooLong
        );
    }

    #[test]
    fn rejects_case_insensitive_duplicate_and_file_directory_conflicts() {
        let duplicate_files = Value::List(vec![
            dictionary(vec![
                (b"length", Value::Integer(1)),
                (b"path", Value::List(vec![owned_bytes(b"File.bin")])),
            ]),
            dictionary(vec![
                (b"length", Value::Integer(1)),
                (b"path", Value::List(vec![owned_bytes(b"file.BIN")])),
            ]),
        ]);
        let info = dictionary(vec![
            (b"files", duplicate_files),
            (b"name", owned_bytes(b"root")),
            (b"piece length", Value::Integer(2)),
            (b"pieces", piece_hashes(1)),
        ]);
        assert!(matches!(
            Metainfo::from_bytes(&torrent(info, Vec::new())),
            Err(MetainfoError::ConflictingFilePath(_))
        ));

        let prefix_files = Value::List(vec![
            dictionary(vec![
                (b"length", Value::Integer(1)),
                (b"path", Value::List(vec![owned_bytes(b"node")])),
            ]),
            dictionary(vec![
                (b"length", Value::Integer(1)),
                (
                    b"path",
                    Value::List(vec![owned_bytes(b"node"), owned_bytes(b"child")]),
                ),
            ]),
        ]);
        let info = dictionary(vec![
            (b"files", prefix_files),
            (b"name", owned_bytes(b"root")),
            (b"piece length", Value::Integer(2)),
            (b"pieces", piece_hashes(1)),
        ]);
        assert!(matches!(
            Metainfo::from_bytes(&torrent(info, Vec::new())),
            Err(MetainfoError::ConflictingFilePath(_))
        ));
    }

    #[test]
    fn rejects_negative_lengths_invalid_utf8_and_noncanonical_bencode() {
        let negative = dictionary(vec![
            (b"length", Value::Integer(-1)),
            (b"name", owned_bytes(b"file")),
            (b"piece length", Value::Integer(1)),
            (b"pieces", owned_bytes(Vec::new())),
        ]);
        assert!(matches!(
            Metainfo::from_bytes(&torrent(negative, Vec::new())),
            Err(MetainfoError::InvalidField {
                field: "info.length",
                ..
            })
        ));

        let invalid_utf8 = dictionary(vec![
            (b"length", Value::Integer(0)),
            (b"name", owned_bytes(vec![0xff])),
            (b"piece length", Value::Integer(1)),
            (b"pieces", owned_bytes(Vec::new())),
        ]);
        assert!(matches!(
            Metainfo::from_bytes(&torrent(invalid_utf8, Vec::new())),
            Err(MetainfoError::InvalidUtf8("info.name"))
        ));

        assert!(matches!(
            Metainfo::from_bytes(b"d4:infod4:name1:x6:lengthi0e12:piece lengthi1e6:pieces0:ee"),
            Err(MetainfoError::Bencode(_))
        ));
    }

    #[test]
    fn rejects_total_length_overflow() {
        let files = Value::List(
            [b"one".as_slice(), b"two".as_slice(), b"three".as_slice()]
                .into_iter()
                .map(|name| {
                    dictionary(vec![
                        (b"length", Value::Integer(i64::MAX)),
                        (b"path", Value::List(vec![owned_bytes(name)])),
                    ])
                })
                .collect(),
        );
        let info = dictionary(vec![
            (b"files", files),
            (b"name", owned_bytes(b"root")),
            (b"piece length", Value::Integer(1)),
            (b"pieces", owned_bytes(Vec::new())),
        ]);
        assert_eq!(
            Metainfo::from_bytes(&torrent(info, Vec::new())).unwrap_err(),
            MetainfoError::TotalLengthOverflow
        );
    }
}
