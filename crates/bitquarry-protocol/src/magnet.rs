//! Parsing for v1 BitTorrent magnet links (BEP 9).

use std::fmt;
use std::net::Ipv6Addr;
use std::str::FromStr;

pub const MAX_MAGNET_URI_LEN: usize = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Magnet {
    pub info_hash: [u8; 20],
    pub display_name: Option<String>,
    pub trackers: Vec<String>,
    pub peers: Vec<MagnetPeer>,
}

impl Magnet {
    pub fn parse(input: &str) -> Result<Self, MagnetError> {
        if input.len() > MAX_MAGNET_URI_LEN {
            return Err(MagnetError::InputTooLong {
                limit: MAX_MAGNET_URI_LEN,
                actual: input.len(),
            });
        }
        let scheme = input.get(..7).ok_or(MagnetError::InvalidScheme)?;
        if !scheme.eq_ignore_ascii_case("magnet:") {
            return Err(MagnetError::InvalidScheme);
        }
        let remainder = &input[7..];
        let query = remainder
            .strip_prefix('?')
            .ok_or(MagnetError::MissingQuery)?
            .split('#')
            .next()
            .unwrap_or_default();

        let mut info_hash = None;
        let mut saw_v2_topic = false;
        let mut display_name = None;
        let mut trackers = Vec::new();
        let mut peers = Vec::new();

        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = percent_decode(raw_key)?;
            let value = percent_decode(raw_value)?;
            match key.to_ascii_lowercase().as_str() {
                "xt" => {
                    if let Some(hash_text) = strip_ascii_prefix(&value, "urn:btih:") {
                        let parsed = parse_btih(hash_text)?;
                        if let Some(existing) = info_hash {
                            if existing != parsed {
                                return Err(MagnetError::ConflictingInfoHashes);
                            }
                        } else {
                            info_hash = Some(parsed);
                        }
                    } else if strip_ascii_prefix(&value, "urn:btmh:").is_some() {
                        saw_v2_topic = true;
                    }
                }
                "dn" if display_name.is_none() && !value.is_empty() => {
                    reject_nul(&value, "display name")?;
                    display_name = Some(value);
                }
                "tr" if !value.is_empty() => {
                    reject_nul(&value, "tracker")?;
                    trackers.push(value);
                }
                "x.pe" if !value.is_empty() => peers.push(parse_peer(&value)?),
                _ => {}
            }
        }

        let info_hash = match info_hash {
            Some(hash) => hash,
            None if saw_v2_topic => return Err(MagnetError::UnsupportedV2Only),
            None => return Err(MagnetError::MissingInfoHash),
        };

        Ok(Self {
            info_hash,
            display_name,
            trackers,
            peers,
        })
    }
}

impl FromStr for Magnet {
    type Err = MagnetError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        Self::parse(input)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MagnetPeer {
    pub host: String,
    pub port: u16,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MagnetError {
    InputTooLong { limit: usize, actual: usize },
    InvalidScheme,
    MissingQuery,
    InvalidPercentEncoding,
    InvalidUtf8,
    MissingInfoHash,
    InvalidInfoHash,
    ConflictingInfoHashes,
    UnsupportedV2Only,
    InvalidPeerAddress(String),
    NulByte(&'static str),
}

impl fmt::Display for MagnetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLong { limit, actual } => {
                write!(formatter, "magnet URI is {actual} bytes; limit is {limit}")
            }
            Self::InvalidScheme => formatter.write_str("magnet URI must start with 'magnet:'"),
            Self::MissingQuery => formatter.write_str("magnet URI has no query"),
            Self::InvalidPercentEncoding => {
                formatter.write_str("magnet URI contains invalid percent encoding")
            }
            Self::InvalidUtf8 => formatter.write_str("magnet parameter is not valid UTF-8"),
            Self::MissingInfoHash => formatter.write_str("magnet URI has no v1 btih topic"),
            Self::InvalidInfoHash => {
                formatter.write_str("btih must be 40 hexadecimal or 32 Base32 characters")
            }
            Self::ConflictingInfoHashes => {
                formatter.write_str("magnet URI contains conflicting v1 info hashes")
            }
            Self::UnsupportedV2Only => {
                formatter.write_str("BitTorrent v2-only magnets are not supported")
            }
            Self::InvalidPeerAddress(peer) => write!(formatter, "invalid x.pe address '{peer}'"),
            Self::NulByte(field) => write!(formatter, "{field} contains a NUL byte"),
        }
    }
}

impl std::error::Error for MagnetError {}

fn parse_btih(input: &str) -> Result<[u8; 20], MagnetError> {
    match input.len() {
        40 => decode_hex(input),
        32 => decode_base32(input),
        _ => Err(MagnetError::InvalidInfoHash),
    }
}

fn decode_hex(input: &str) -> Result<[u8; 20], MagnetError> {
    let bytes = input.as_bytes();
    let mut output = [0_u8; 20];
    for (index, slot) in output.iter_mut().enumerate() {
        let high = hex_value(bytes[index * 2]).ok_or(MagnetError::InvalidInfoHash)?;
        let low = hex_value(bytes[index * 2 + 1]).ok_or(MagnetError::InvalidInfoHash)?;
        *slot = (high << 4) | low;
    }
    Ok(output)
}

fn decode_base32(input: &str) -> Result<[u8; 20], MagnetError> {
    let mut output = [0_u8; 20];
    let mut output_index = 0;
    let mut buffer = 0_u32;
    let mut buffered_bits = 0_u8;

    for byte in input.bytes() {
        let value = match byte.to_ascii_uppercase() {
            b'A'..=b'Z' => byte.to_ascii_uppercase() - b'A',
            b'2'..=b'7' => byte - b'2' + 26,
            _ => return Err(MagnetError::InvalidInfoHash),
        };
        buffer = (buffer << 5) | u32::from(value);
        buffered_bits += 5;
        if buffered_bits >= 8 {
            buffered_bits -= 8;
            output[output_index] = (buffer >> buffered_bits) as u8;
            output_index += 1;
            if buffered_bits == 0 {
                buffer = 0;
            } else {
                buffer &= (1_u32 << buffered_bits) - 1;
            }
        }
    }

    if output_index == output.len() && buffered_bits == 0 {
        Ok(output)
    } else {
        Err(MagnetError::InvalidInfoHash)
    }
}

fn parse_peer(input: &str) -> Result<MagnetPeer, MagnetError> {
    let (host, port_text) = if let Some(bracketed) = input.strip_prefix('[') {
        let close = bracketed
            .find(']')
            .ok_or_else(|| MagnetError::InvalidPeerAddress(input.to_owned()))?;
        let host = &bracketed[..close];
        let suffix = &bracketed[close + 1..];
        let port = suffix
            .strip_prefix(':')
            .ok_or_else(|| MagnetError::InvalidPeerAddress(input.to_owned()))?;
        if host.parse::<Ipv6Addr>().is_err() {
            return Err(MagnetError::InvalidPeerAddress(input.to_owned()));
        }
        (host, port)
    } else {
        let (host, port) = input
            .rsplit_once(':')
            .ok_or_else(|| MagnetError::InvalidPeerAddress(input.to_owned()))?;
        if host.is_empty()
            || host.contains(':')
            || !host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        {
            return Err(MagnetError::InvalidPeerAddress(input.to_owned()));
        }
        (host, port)
    };

    let port = port_text
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| MagnetError::InvalidPeerAddress(input.to_owned()))?;
    Ok(MagnetPeer {
        host: host.to_owned(),
        port,
    })
}

fn percent_decode(input: &str) -> Result<String, MagnetError> {
    let source = input.as_bytes();
    let mut output = Vec::with_capacity(source.len());
    let mut index = 0;
    while index < source.len() {
        match source[index] {
            b'%' => {
                if index + 2 >= source.len() {
                    return Err(MagnetError::InvalidPercentEncoding);
                }
                let high =
                    hex_value(source[index + 1]).ok_or(MagnetError::InvalidPercentEncoding)?;
                let low =
                    hex_value(source[index + 2]).ok_or(MagnetError::InvalidPercentEncoding)?;
                output.push((high << 4) | low);
                index += 3;
            }
            b'+' => {
                output.push(b' ');
                index += 1;
            }
            byte => {
                output.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(output).map_err(|_| MagnetError::InvalidUtf8)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn strip_ascii_prefix<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let candidate = input.get(..prefix.len())?;
    candidate
        .eq_ignore_ascii_case(prefix)
        .then(|| &input[prefix.len()..])
}

fn reject_nul(value: &str, field: &'static str) -> Result<(), MagnetError> {
    if value.contains('\0') {
        Err(MagnetError::NulByte(field))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX_HASH: &str = "000102030405060708090a0b0c0d0e0f10111213";
    const BASE32_HASH: &str = "AAAQEAYEAUDAOCAJBIFQYDIOB4IBCEQT";

    #[test]
    fn parses_hex_hash_and_repeated_parameters() {
        let uri = format!(
            "magnet:?xt=urn:btih:{HEX_HASH}&dn=Bit+Quarry%20Test\
             &tr=https%3A%2F%2Ftracker.example%2Fa\
             &tr=udp%3A%2F%2Ftracker.example%3A80\
             &x.pe=seed.example%3A6881&x.pe=%5B2001%3Adb8%3A%3A1%5D%3A51413"
        );
        let magnet = Magnet::parse(&uri).unwrap();
        assert_eq!(magnet.info_hash, std::array::from_fn(|index| index as u8));
        assert_eq!(magnet.display_name.as_deref(), Some("Bit Quarry Test"));
        assert_eq!(
            magnet.trackers,
            ["https://tracker.example/a", "udp://tracker.example:80"]
        );
        assert_eq!(
            magnet.peers,
            [
                MagnetPeer {
                    host: "seed.example".into(),
                    port: 6881,
                },
                MagnetPeer {
                    host: "2001:db8::1".into(),
                    port: 51413,
                }
            ]
        );
    }

    #[test]
    fn parses_case_insensitive_base32_hash() {
        let magnet = Magnet::parse(&format!(
            "MAGNET:?xt=URN:BTIH:{}",
            BASE32_HASH.to_ascii_lowercase()
        ))
        .unwrap();
        assert_eq!(magnet.info_hash, std::array::from_fn(|index| index as u8));
    }

    #[test]
    fn allows_duplicate_identical_topics_but_rejects_conflicts() {
        Magnet::parse(&format!(
            "magnet:?xt=urn:btih:{HEX_HASH}&xt=urn:btih:{BASE32_HASH}"
        ))
        .unwrap();

        let error = Magnet::parse(&format!(
            "magnet:?xt=urn:btih:{HEX_HASH}&xt=urn:btih:{}",
            "00".repeat(20)
        ))
        .unwrap_err();
        assert_eq!(error, MagnetError::ConflictingInfoHashes);
    }

    #[test]
    fn identifies_v2_only_magnets() {
        assert_eq!(
            Magnet::parse("magnet:?xt=urn:btmh:1220abcdef").unwrap_err(),
            MagnetError::UnsupportedV2Only
        );
    }

    #[test]
    fn rejects_bad_hash_percent_encoding_and_peer_addresses() {
        assert_eq!(
            Magnet::parse("magnet:?xt=urn:btih:not-a-hash").unwrap_err(),
            MagnetError::InvalidInfoHash
        );
        assert_eq!(
            Magnet::parse("magnet:?dn=%GG").unwrap_err(),
            MagnetError::InvalidPercentEncoding
        );
        assert!(matches!(
            Magnet::parse(&format!(
                "magnet:?xt=urn:btih:{HEX_HASH}&x.pe=2001%3Adb8%3A%3A1%3A6881"
            )),
            Err(MagnetError::InvalidPeerAddress(_))
        ));
        assert!(matches!(
            Magnet::parse(&format!("magnet:?xt=urn:btih:{HEX_HASH}&x.pe=host%3A0")),
            Err(MagnetError::InvalidPeerAddress(_))
        ));
    }

    #[test]
    fn ignores_fragment_and_unknown_parameters() {
        let magnet = Magnet::parse(&format!(
            "magnet:?ignored=yes&xt=urn:btih:{HEX_HASH}#fragment"
        ))
        .unwrap();
        assert!(magnet.trackers.is_empty());
    }

    #[test]
    fn bounds_the_total_uri_size() {
        let input = format!("magnet:?dn={}", "x".repeat(MAX_MAGNET_URI_LEN));
        assert!(matches!(
            Magnet::parse(&input),
            Err(MagnetError::InputTooLong { .. })
        ));
    }
}
