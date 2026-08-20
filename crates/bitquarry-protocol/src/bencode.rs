//! Bencode decoding and canonical encoding.

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

/// Conservative defaults suitable for torrent metainfo and peer metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodeLimits {
    /// Maximum total encoded input size.
    pub max_input_len: usize,
    /// Maximum nested list/dictionary depth. The root is depth zero.
    pub max_depth: usize,
    /// Maximum byte-string length, including dictionary keys.
    pub max_string_len: usize,
    /// Maximum decimal digits in an integer, excluding a leading minus sign.
    pub max_integer_digits: usize,
    /// Maximum total decoded values. Dictionary keys count toward this limit.
    pub max_values: usize,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self {
            max_input_len: 16 * 1024 * 1024,
            max_depth: 64,
            max_string_len: 8 * 1024 * 1024,
            max_integer_digits: 19,
            max_values: 1_000_000,
        }
    }
}

/// A decoded bencode value. Parsed byte strings borrow from the input, while
/// callers constructing values for encoding may use owned bytes.
pub type DictionaryEntry<'a> = (Cow<'a, [u8]>, Value<'a>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value<'a> {
    Bytes(Cow<'a, [u8]>),
    Integer(i64),
    List(Vec<Value<'a>>),
    Dictionary(Vec<DictionaryEntry<'a>>),
}

impl<'a> Value<'a> {
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes.as_ref()),
            _ => None,
        }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value<'a>]> {
        match self {
            Self::List(values) => Some(values),
            _ => None,
        }
    }

    pub fn as_dictionary(&self) -> Option<&[DictionaryEntry<'a>]> {
        match self {
            Self::Dictionary(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn dictionary_get(&self, key: &[u8]) -> Option<&Value<'a>> {
        let entries = self.as_dictionary()?;
        entries
            .binary_search_by(|(entry_key, _)| entry_key.as_ref().cmp(key))
            .ok()
            .map(|index| &entries[index].1)
    }
}

/// A decoded document and the exact encoded span of its top-level `info`
/// value, when present.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Document<'a> {
    input: &'a [u8],
    value: Value<'a>,
    info_span: Option<Range<usize>>,
}

impl<'a> Document<'a> {
    pub fn value(&self) -> &Value<'a> {
        &self.value
    }

    pub fn into_value(self) -> Value<'a> {
        self.value
    }

    pub fn top_level_info_span(&self) -> Option<Range<usize>> {
        self.info_span.clone()
    }

    pub fn top_level_info_bytes(&self) -> Option<&'a [u8]> {
        self.info_span
            .as_ref()
            .map(|span| &self.input[span.clone()])
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodeError {
    pub offset: usize,
    pub kind: DecodeErrorKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DecodeErrorKind {
    InputTooLarge { limit: usize, actual: usize },
    UnexpectedEnd,
    UnexpectedByte(u8),
    TrailingData,
    NestingTooDeep { limit: usize },
    StringTooLong { limit: usize, actual: usize },
    InvalidStringLength,
    InvalidInteger,
    IntegerTooLong { limit: usize },
    IntegerOutOfRange,
    TooManyValues { limit: usize },
    DictionaryKeysOutOfOrder,
    DuplicateDictionaryKey,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid bencode at byte {}: {}",
            self.offset, self.kind
        )
    }
}

impl std::error::Error for DecodeError {}

impl fmt::Display for DecodeErrorKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge { limit, actual } => {
                write!(formatter, "input is {actual} bytes; limit is {limit}")
            }
            Self::UnexpectedEnd => formatter.write_str("unexpected end of input"),
            Self::UnexpectedByte(byte) => write!(formatter, "unexpected byte 0x{byte:02x}"),
            Self::TrailingData => formatter.write_str("trailing data after root value"),
            Self::NestingTooDeep { limit } => {
                write!(formatter, "nesting exceeds limit of {limit}")
            }
            Self::StringTooLong { limit, actual } => {
                write!(formatter, "byte string is {actual} bytes; limit is {limit}")
            }
            Self::InvalidStringLength => formatter.write_str("invalid byte-string length"),
            Self::InvalidInteger => formatter.write_str("non-canonical integer"),
            Self::IntegerTooLong { limit } => {
                write!(formatter, "integer has more than {limit} digits")
            }
            Self::IntegerOutOfRange => formatter.write_str("integer is outside the i64 range"),
            Self::TooManyValues { limit } => {
                write!(formatter, "decoded value count exceeds limit of {limit}")
            }
            Self::DictionaryKeysOutOfOrder => {
                formatter.write_str("dictionary keys are not in bytewise order")
            }
            Self::DuplicateDictionaryKey => formatter.write_str("duplicate dictionary key"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EncodeError {
    DuplicateDictionaryKey(Vec<u8>),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateDictionaryKey(key) => {
                write!(formatter, "duplicate dictionary key {:?}", key)
            }
        }
    }
}

impl std::error::Error for EncodeError {}

pub fn decode(input: &[u8]) -> Result<Document<'_>, DecodeError> {
    decode_with_limits(input, DecodeLimits::default())
}

pub fn decode_with_limits(input: &[u8], limits: DecodeLimits) -> Result<Document<'_>, DecodeError> {
    if input.len() > limits.max_input_len {
        return Err(DecodeError {
            offset: 0,
            kind: DecodeErrorKind::InputTooLarge {
                limit: limits.max_input_len,
                actual: input.len(),
            },
        });
    }

    let mut parser = Parser {
        input,
        cursor: 0,
        limits,
        values: 0,
        info_span: None,
    };
    let value = parser.parse_value(0)?;
    if parser.cursor != input.len() {
        return Err(parser.error(DecodeErrorKind::TrailingData));
    }

    Ok(Document {
        input,
        value,
        info_span: parser.info_span,
    })
}

/// Encodes a value canonically. Dictionary entries are ordered bytewise and
/// duplicate keys are rejected.
pub fn encode_canonical(value: &Value<'_>) -> Result<Vec<u8>, EncodeError> {
    let mut output = Vec::new();
    encode_value(value, &mut output)?;
    Ok(output)
}

fn encode_value(value: &Value<'_>, output: &mut Vec<u8>) -> Result<(), EncodeError> {
    match value {
        Value::Bytes(bytes) => {
            output.extend_from_slice(bytes.len().to_string().as_bytes());
            output.push(b':');
            output.extend_from_slice(bytes);
        }
        Value::Integer(integer) => {
            output.push(b'i');
            output.extend_from_slice(integer.to_string().as_bytes());
            output.push(b'e');
        }
        Value::List(values) => {
            output.push(b'l');
            for value in values {
                encode_value(value, output)?;
            }
            output.push(b'e');
        }
        Value::Dictionary(entries) => {
            let mut ordered: Vec<_> = entries.iter().collect();
            ordered.sort_by(|left, right| left.0.as_ref().cmp(right.0.as_ref()));
            for pair in ordered.windows(2) {
                if pair[0].0.as_ref() == pair[1].0.as_ref() {
                    return Err(EncodeError::DuplicateDictionaryKey(
                        pair[0].0.as_ref().to_vec(),
                    ));
                }
            }

            output.push(b'd');
            for (key, value) in ordered {
                encode_value(&Value::Bytes(Cow::Borrowed(key.as_ref())), output)?;
                encode_value(value, output)?;
            }
            output.push(b'e');
        }
    }
    Ok(())
}

struct Parser<'a> {
    input: &'a [u8],
    cursor: usize,
    limits: DecodeLimits,
    values: usize,
    info_span: Option<Range<usize>>,
}

impl<'a> Parser<'a> {
    fn parse_value(&mut self, depth: usize) -> Result<Value<'a>, DecodeError> {
        if depth > self.limits.max_depth {
            return Err(self.error(DecodeErrorKind::NestingTooDeep {
                limit: self.limits.max_depth,
            }));
        }
        self.bump_value()?;

        match self.peek()? {
            b'i' => self.parse_integer(),
            b'l' => self.parse_list(depth),
            b'd' => self.parse_dictionary(depth),
            b'0'..=b'9' => self.parse_bytes().map(Value::Bytes),
            byte => Err(self.error(DecodeErrorKind::UnexpectedByte(byte))),
        }
    }

    fn parse_integer(&mut self) -> Result<Value<'a>, DecodeError> {
        let start = self.cursor;
        self.cursor += 1;
        let payload_start = self.cursor;
        while self.peek()? != b'e' {
            self.cursor += 1;
        }
        let payload = &self.input[payload_start..self.cursor];
        self.cursor += 1;

        let (negative, digits) = match payload.first() {
            Some(b'-') => (true, &payload[1..]),
            _ => (false, payload),
        };
        if digits.is_empty()
            || !digits.iter().all(u8::is_ascii_digit)
            || (digits.len() > 1 && digits[0] == b'0')
            || (negative && digits == b"0")
        {
            return Err(DecodeError {
                offset: start,
                kind: DecodeErrorKind::InvalidInteger,
            });
        }
        if digits.len() > self.limits.max_integer_digits {
            return Err(DecodeError {
                offset: start,
                kind: DecodeErrorKind::IntegerTooLong {
                    limit: self.limits.max_integer_digits,
                },
            });
        }

        let text = std::str::from_utf8(payload).map_err(|_| DecodeError {
            offset: start,
            kind: DecodeErrorKind::InvalidInteger,
        })?;
        let integer = text.parse::<i64>().map_err(|_| DecodeError {
            offset: start,
            kind: DecodeErrorKind::IntegerOutOfRange,
        })?;
        Ok(Value::Integer(integer))
    }

    fn parse_list(&mut self, depth: usize) -> Result<Value<'a>, DecodeError> {
        self.cursor += 1;
        let mut values = Vec::new();
        loop {
            match self.peek()? {
                b'e' => {
                    self.cursor += 1;
                    return Ok(Value::List(values));
                }
                _ => values.push(self.parse_value(depth + 1)?),
            }
        }
    }

    fn parse_dictionary(&mut self, depth: usize) -> Result<Value<'a>, DecodeError> {
        self.cursor += 1;
        let mut entries: Vec<DictionaryEntry<'a>> = Vec::new();
        loop {
            match self.peek()? {
                b'e' => {
                    self.cursor += 1;
                    return Ok(Value::Dictionary(entries));
                }
                b'0'..=b'9' => {}
                byte => return Err(self.error(DecodeErrorKind::UnexpectedByte(byte))),
            }

            self.bump_value()?;
            let key = self.parse_bytes()?;
            if let Some((previous, _)) = entries.last() {
                match previous.as_ref().cmp(key.as_ref()) {
                    std::cmp::Ordering::Greater => {
                        return Err(self.error(DecodeErrorKind::DictionaryKeysOutOfOrder));
                    }
                    std::cmp::Ordering::Equal => {
                        return Err(self.error(DecodeErrorKind::DuplicateDictionaryKey));
                    }
                    std::cmp::Ordering::Less => {}
                }
            }

            let value_start = self.cursor;
            let value = self.parse_value(depth + 1)?;
            let value_end = self.cursor;
            if depth == 0 && key.as_ref() == b"info" {
                self.info_span = Some(value_start..value_end);
            }
            entries.push((key, value));
        }
    }

    fn parse_bytes(&mut self) -> Result<Cow<'a, [u8]>, DecodeError> {
        let start = self.cursor;
        while self.peek()? != b':' {
            let byte = self.input[self.cursor];
            if !byte.is_ascii_digit() {
                return Err(DecodeError {
                    offset: start,
                    kind: DecodeErrorKind::InvalidStringLength,
                });
            }
            self.cursor += 1;
        }
        let digits = &self.input[start..self.cursor];
        self.cursor += 1;
        if digits.is_empty() || (digits.len() > 1 && digits[0] == b'0') {
            return Err(DecodeError {
                offset: start,
                kind: DecodeErrorKind::InvalidStringLength,
            });
        }
        let length_text = std::str::from_utf8(digits).map_err(|_| DecodeError {
            offset: start,
            kind: DecodeErrorKind::InvalidStringLength,
        })?;
        let length = length_text.parse::<usize>().map_err(|_| DecodeError {
            offset: start,
            kind: DecodeErrorKind::InvalidStringLength,
        })?;
        if length > self.limits.max_string_len {
            return Err(DecodeError {
                offset: start,
                kind: DecodeErrorKind::StringTooLong {
                    limit: self.limits.max_string_len,
                    actual: length,
                },
            });
        }
        let end = self.cursor.checked_add(length).ok_or(DecodeError {
            offset: start,
            kind: DecodeErrorKind::InvalidStringLength,
        })?;
        if end > self.input.len() {
            return Err(DecodeError {
                offset: self.cursor,
                kind: DecodeErrorKind::UnexpectedEnd,
            });
        }
        let bytes = &self.input[self.cursor..end];
        self.cursor = end;
        Ok(Cow::Borrowed(bytes))
    }

    fn bump_value(&mut self) -> Result<(), DecodeError> {
        self.values = self.values.checked_add(1).ok_or_else(|| {
            self.error(DecodeErrorKind::TooManyValues {
                limit: self.limits.max_values,
            })
        })?;
        if self.values > self.limits.max_values {
            return Err(self.error(DecodeErrorKind::TooManyValues {
                limit: self.limits.max_values,
            }));
        }
        Ok(())
    }

    fn peek(&self) -> Result<u8, DecodeError> {
        self.input.get(self.cursor).copied().ok_or(DecodeError {
            offset: self.cursor,
            kind: DecodeErrorKind::UnexpectedEnd,
        })
    }

    fn error(&self, kind: DecodeErrorKind) -> DecodeError {
        DecodeError {
            offset: self.cursor,
            kind,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_values_and_preserves_top_level_info_bytes() {
        let input = b"d4:infod4:name4:testee";
        let document = decode(input).unwrap();
        assert_eq!(
            document.top_level_info_bytes(),
            Some(&b"d4:name4:teste"[..])
        );
        assert_eq!(document.top_level_info_span(), Some(7..21));
        assert_eq!(
            document
                .value()
                .dictionary_get(b"info")
                .and_then(|info| info.dictionary_get(b"name"))
                .and_then(Value::as_bytes),
            Some(&b"test"[..])
        );
    }

    #[test]
    fn canonical_encoder_sorts_dictionary_keys() {
        let value = Value::Dictionary(vec![
            (Cow::Borrowed(&b"z"[..]), Value::Integer(-2)),
            (Cow::Borrowed(&b"a"[..]), Value::Bytes(Cow::Borrowed(b"x"))),
        ]);
        assert_eq!(encode_canonical(&value).unwrap(), b"d1:a1:x1:zi-2ee");
    }

    #[test]
    fn canonical_encoder_rejects_duplicate_keys() {
        let value = Value::Dictionary(vec![
            (Cow::Borrowed(&b"a"[..]), Value::Integer(1)),
            (Cow::Borrowed(&b"a"[..]), Value::Integer(2)),
        ]);
        assert!(matches!(
            encode_canonical(&value),
            Err(EncodeError::DuplicateDictionaryKey(key)) if key == b"a"
        ));
    }

    #[test]
    fn rejects_noncanonical_integers_and_string_lengths() {
        for input in [
            &b"i03e"[..],
            &b"i-0e"[..],
            &b"ie"[..],
            &b"i+1e"[..],
            &b"01:a"[..],
        ] {
            assert!(decode(input).is_err(), "accepted {input:?}");
        }
        assert_eq!(decode(b"i0e").unwrap().value().as_integer(), Some(0));
    }

    #[test]
    fn rejects_out_of_order_and_duplicate_dictionary_keys() {
        assert!(matches!(
            decode(b"d1:bi1e1:ai2ee").unwrap_err().kind,
            DecodeErrorKind::DictionaryKeysOutOfOrder
        ));
        assert!(matches!(
            decode(b"d1:ai1e1:ai2ee").unwrap_err().kind,
            DecodeErrorKind::DuplicateDictionaryKey
        ));
    }

    #[test]
    fn enforces_every_resource_limit() {
        let limits = DecodeLimits {
            max_input_len: 3,
            ..DecodeLimits::default()
        };
        assert!(matches!(
            decode_with_limits(b"4:spam", limits).unwrap_err().kind,
            DecodeErrorKind::InputTooLarge { .. }
        ));

        let limits = DecodeLimits {
            max_depth: 1,
            ..DecodeLimits::default()
        };
        assert!(matches!(
            decode_with_limits(b"lli1eee", limits).unwrap_err().kind,
            DecodeErrorKind::NestingTooDeep { .. }
        ));

        let limits = DecodeLimits {
            max_string_len: 3,
            ..DecodeLimits::default()
        };
        assert!(matches!(
            decode_with_limits(b"4:spam", limits).unwrap_err().kind,
            DecodeErrorKind::StringTooLong { .. }
        ));

        let limits = DecodeLimits {
            max_integer_digits: 2,
            ..DecodeLimits::default()
        };
        assert!(matches!(
            decode_with_limits(b"i123e", limits).unwrap_err().kind,
            DecodeErrorKind::IntegerTooLong { .. }
        ));

        let limits = DecodeLimits {
            max_values: 2,
            ..DecodeLimits::default()
        };
        assert!(matches!(
            decode_with_limits(b"li1ei2ee", limits).unwrap_err().kind,
            DecodeErrorKind::TooManyValues { .. }
        ));
    }

    #[test]
    fn rejects_integer_overflow_trailing_data_and_truncation() {
        assert!(matches!(
            decode(b"i9223372036854775808e").unwrap_err().kind,
            DecodeErrorKind::IntegerOutOfRange
        ));
        assert!(matches!(
            decode(b"i1ei2e").unwrap_err().kind,
            DecodeErrorKind::TrailingData
        ));
        assert!(matches!(
            decode(b"5:abc").unwrap_err().kind,
            DecodeErrorKind::UnexpectedEnd
        ));
    }
}
