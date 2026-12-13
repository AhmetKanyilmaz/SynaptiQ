//! Bounded inspection of the little-endian, single-file GGUF format.
use std::collections::HashSet;
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

const MAX_HEADER: u64 = 64 * 1024 * 1024;
const MAX_KEYS: u64 = 4_096;
const MAX_TENSORS: u64 = 65_536;
const MAX_ARRAY: u64 = 4_194_304;
const MAX_NAME: u64 = 4_096;
const MAX_TENSOR_NAME: usize = 63;
const DEFAULT_ALIGNMENT: u64 = 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GgufMetadata {
    pub name: Option<String>,
    pub architecture: String,
    pub file_type: Option<u32>,
    pub bytes: u64,
    pub context_length: Option<u32>,
    pub tensor_count: u64,
    pub version: u32,
}

#[derive(Debug)]
pub enum GgufError {
    Io(io::Error),
    Invalid(&'static str),
    UnsupportedVersion(u32),
    UnsupportedTensorType(u32),
}

impl fmt::Display for GgufError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "could not read GGUF: {error}"),
            Self::Invalid(reason) => write!(f, "invalid GGUF: {reason}"),
            Self::UnsupportedVersion(version) => write!(f, "unsupported GGUF version: {version}"),
            Self::UnsupportedTensorType(kind) => write!(f, "unsupported GGUF tensor type: {kind}"),
        }
    }
}

impl std::error::Error for GgufError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for GgufError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Self::Invalid("truncated metadata or tensor table")
        } else {
            Self::Io(error)
        }
    }
}

/// Inspect metadata and tensor extents without loading model weights.
/// This validates the container, while the inference backend validates the
/// architecture and tensor set when it opens the model.
pub fn inspect(path: &Path) -> Result<GgufMetadata, GgufError> {
    if !path.metadata()?.is_file() {
        return Err(GgufError::Invalid("expected a regular file"));
    }
    let file = File::open(path)?;
    let bytes = file.metadata()?.len();
    inspect_reader(BufReader::new(file), bytes)
}

struct Reader<R> {
    inner: R,
    consumed: u64,
    limit: u64,
}

impl<R: Read> Reader<R> {
    fn reserve(&mut self, bytes: u64) -> Result<(), GgufError> {
        if bytes > self.limit - self.consumed {
            return Err(GgufError::Invalid("incomplete or oversized header"));
        }
        self.consumed += bytes;
        Ok(())
    }

    fn read(&mut self, bytes: &mut [u8]) -> Result<(), GgufError> {
        self.reserve(bytes.len() as u64)?;
        Ok(self.inner.read_exact(bytes)?)
    }

    fn int<const N: usize>(&mut self) -> Result<[u8; N], GgufError> {
        let mut bytes = [0; N];
        self.read(&mut bytes)?;
        Ok(bytes)
    }

    fn u32(&mut self) -> Result<u32, GgufError> {
        Ok(u32::from_le_bytes(self.int()?))
    }

    fn u64(&mut self) -> Result<u64, GgufError> {
        Ok(u64::from_le_bytes(self.int()?))
    }

    fn skip(&mut self, bytes: u64) -> Result<(), GgufError> {
        self.reserve(bytes)?;
        if io::copy(&mut self.inner.by_ref().take(bytes), &mut io::sink())? != bytes {
            return Err(GgufError::Invalid("truncated metadata value"));
        }
        Ok(())
    }

    fn string(&mut self) -> Result<String, GgufError> {
        let length = self.u64()?;
        if length > MAX_NAME {
            return Err(GgufError::Invalid("oversized metadata name or text field"));
        }
        let mut bytes = vec![0; length as usize];
        self.read(&mut bytes)?;
        String::from_utf8(bytes).map_err(|_| GgufError::Invalid("invalid metadata text encoding"))
    }

    fn typed_string(&mut self, kind: u32) -> Result<String, GgufError> {
        if kind != 8 {
            return Err(GgufError::Invalid("expected a string metadata value"));
        }
        self.string()
    }

    fn typed_u32(&mut self, kind: u32) -> Result<u32, GgufError> {
        if kind != 4 {
            return Err(GgufError::Invalid(
                "expected an unsigned 32-bit metadata value",
            ));
        }
        self.u32()
    }

    fn skip_value(&mut self, kind: u32) -> Result<(), GgufError> {
        if kind == 8 {
            let length = self.u64()?;
            return self.skip(length);
        }
        if kind != 9 {
            return self.skip(scalar_bytes(kind)?);
        }
        let element = self.u32()?;
        let count = self.u64()?;
        if count > MAX_ARRAY {
            return Err(GgufError::Invalid("oversized metadata array"));
        }
        if element == 8 {
            for _ in 0..count {
                let length = self.u64()?;
                self.skip(length)?;
            }
            Ok(())
        } else {
            self.skip(scalar_bytes(element)? * count)
        }
    }
}

fn scalar_bytes(kind: u32) -> Result<u64, GgufError> {
    match kind {
        0 | 1 | 7 => Ok(1),
        2 | 3 => Ok(2),
        4..=6 => Ok(4),
        10..=12 => Ok(8),
        _ => Err(GgufError::Invalid("unknown or nested metadata value type")),
    }
}

fn inspect_reader(inner: impl Read, bytes: u64) -> Result<GgufMetadata, GgufError> {
    let mut reader = Reader {
        inner,
        consumed: 0,
        limit: bytes.min(MAX_HEADER),
    };
    if &reader.int::<4>()? != b"GGUF" {
        return Err(GgufError::Invalid("bad magic"));
    }
    let version = reader.u32()?;
    if !matches!(version, 2 | 3) {
        return Err(GgufError::UnsupportedVersion(version));
    }
    let tensor_count = reader.u64()?;
    let key_count = reader.u64()?;
    if !(1..=MAX_TENSORS).contains(&tensor_count) || key_count > MAX_KEYS {
        return Err(GgufError::Invalid("invalid metadata or tensor count"));
    }
    let mut name = None;
    let mut architecture = None;
    let mut file_type = None;
    let mut contexts = Vec::new();
    let mut alignment = DEFAULT_ALIGNMENT;
    let mut keys = HashSet::new();
    for _ in 0..key_count {
        let key = reader.string()?;
        let kind = reader.u32()?;
        match key.as_str() {
            "general.architecture" => architecture = Some(reader.typed_string(kind)?),
            "general.name" => name = Some(reader.typed_string(kind)?),
            "general.file_type" => file_type = Some(reader.typed_u32(kind)?),
            "general.type" => {
                if reader.typed_string(kind)? != "model" {
                    return Err(GgufError::Invalid("expected a generation model"));
                }
            }
            "general.alignment" => {
                alignment = u64::from(reader.typed_u32(kind)?);
                if !alignment.is_power_of_two() || alignment > MAX_NAME {
                    return Err(GgufError::Invalid("invalid data alignment"));
                }
            }
            "split.count" => {
                let count = if kind == 2 {
                    u32::from(u16::from_le_bytes(reader.int()?))
                } else {
                    reader.typed_u32(kind)?
                };
                if count != 1 {
                    return Err(GgufError::Invalid("split GGUF needs multiple files"));
                }
            }
            key if key.ends_with(".context_length") => {
                contexts.push((key.to_owned(), reader.typed_u32(kind)?));
            }
            _ => reader.skip_value(kind)?,
        }
        if key.is_empty() || key.contains('\0') || !keys.insert(key) {
            return Err(GgufError::Invalid("empty or duplicate metadata key"));
        }
    }

    let architecture = architecture
        .filter(|arch| {
            !arch.is_empty()
                && arch
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
        .ok_or(GgufError::Invalid("missing or invalid model architecture"))?;
    let context_key = format!("{architecture}.context_length");
    let context_length = contexts
        .into_iter()
        .find_map(|(key, length)| (key == context_key).then_some(length));

    let data_bytes = tensor_bytes(&mut reader, tensor_count, alignment)?;
    let data_offset = padded(reader.consumed, alignment)?;
    if data_bytes > bytes || data_offset > bytes - data_bytes {
        return Err(GgufError::Invalid("truncated tensor data"));
    }
    Ok(GgufMetadata {
        name,
        architecture,
        file_type,
        bytes,
        context_length,
        tensor_count,
        version,
    })
}

fn tensor_bytes(
    reader: &mut Reader<impl Read>,
    tensor_count: u64,
    alignment: u64,
) -> Result<u64, GgufError> {
    let mut names = HashSet::new();
    let mut next_offset = 0_u64;
    for _ in 0..tensor_count {
        let name = reader.string()?;
        if name.is_empty()
            || name.len() > MAX_TENSOR_NAME
            || name.contains('\0')
            || !names.insert(name)
        {
            return Err(GgufError::Invalid("invalid or duplicate tensor name"));
        }
        let dims = reader.u32()?;
        if dims > 4 {
            return Err(GgufError::Invalid("invalid tensor dimensions"));
        }
        let row = if dims == 0 { 1 } else { reader.u64()? };
        let mut rows = 1_u64;
        for _ in 1..dims {
            rows = rows
                .checked_mul(reader.u64()?)
                .ok_or(GgufError::Invalid("tensor dimensions overflow"))?;
        }
        let (block, size) = tensor_layout(reader.u32()?)?;
        if row == 0 || rows == 0 || !row.is_multiple_of(block) || row > i64::MAX as u64 / rows {
            return Err(GgufError::Invalid("invalid quantized tensor shape"));
        }
        if reader.u64()? != next_offset {
            return Err(GgufError::Invalid("noncontiguous tensor offsets"));
        }
        let bytes = (row / block)
            .checked_mul(size)
            .and_then(|width| width.checked_mul(rows))
            .ok_or(GgufError::Invalid("tensor data size overflows"))?;
        next_offset = next_offset
            .checked_add(padded(bytes, alignment)?)
            .ok_or(GgufError::Invalid("tensor data offset overflows"))?;
    }
    Ok(next_offset)
}

fn padded(value: u64, alignment: u64) -> Result<u64, GgufError> {
    let mask = alignment - 1;
    value
        .checked_add(mask)
        .map(|rounded| rounded & !mask)
        .ok_or(GgufError::Invalid("alignment overflows"))
}

// Element count and byte size of a tensor block, from the pinned GGML format.
// Removed types are intentionally absent.
fn tensor_layout(kind: u32) -> Result<(u64, u64), GgufError> {
    let layout = match kind {
        0 | 26 => (1, 4),
        1 | 25 | 30 => (1, 2),
        2 | 20 => (32, 18),
        3 => (32, 20),
        6 => (32, 22),
        7 => (32, 24),
        8 => (32, 34),
        9 => (32, 36),
        10 => (256, 84),
        11 | 21 => (256, 110),
        12 => (256, 144),
        13 => (256, 176),
        14 => (256, 210),
        15 => (256, 292),
        16 | 35 => (256, 66),
        17 => (256, 74),
        18 => (256, 98),
        19 => (256, 50),
        22 => (256, 82),
        23 => (256, 136),
        24 => (1, 1),
        27 | 28 => (1, 8),
        29 => (256, 56),
        34 => (256, 54),
        39 => (32, 17),
        40 => (64, 36),
        41 => (128, 18),
        42 => (64, 18),
        _ => return Err(GgufError::UnsupportedTensorType(kind)),
    };
    Ok(layout)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    fn string(bytes: &mut Vec<u8>, value: &str) {
        bytes.extend_from_slice(&(value.len() as u64).to_le_bytes());
        bytes.extend_from_slice(value.as_bytes());
    }

    fn string_entry(bytes: &mut Vec<u8>, key: &str, value: &str) {
        string(bytes, key);
        bytes.extend_from_slice(&8_u32.to_le_bytes());
        string(bytes, value);
    }

    fn u32_entry(bytes: &mut Vec<u8>, key: &str, value: u32) {
        string(bytes, key);
        bytes.extend_from_slice(&4_u32.to_le_bytes());
        bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn fixture() -> Vec<u8> {
        fixture_with(0, |_| {})
    }

    fn fixture_with(extra_count: u64, extra: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut bytes = b"GGUF".to_vec();
        bytes.extend_from_slice(&3_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u64.to_le_bytes());
        bytes.extend_from_slice(&(4 + extra_count).to_le_bytes());
        string_entry(&mut bytes, "general.architecture", "qwen3");
        string_entry(&mut bytes, "general.name", "Qwen test");
        u32_entry(&mut bytes, "general.file_type", 15);
        u32_entry(&mut bytes, "qwen3.context_length", 4096);
        extra(&mut bytes);
        string(&mut bytes, "token_embd.weight");
        bytes.extend_from_slice(&1_u32.to_le_bytes());
        bytes.extend_from_slice(&256_u64.to_le_bytes());
        bytes.extend_from_slice(&12_u32.to_le_bytes());
        bytes.extend_from_slice(&0_u64.to_le_bytes());
        bytes.resize(bytes.len().next_multiple_of(32) + 160, 0);
        bytes
    }

    fn parse(bytes: &[u8]) -> Result<GgufMetadata, GgufError> {
        inspect_reader(Cursor::new(bytes), bytes.len() as u64)
    }

    #[test]
    fn validates_qwen_metadata_and_q4_k_tensor() {
        let bytes = fixture();
        let meta = parse(&bytes).unwrap();
        assert_eq!(meta.architecture, "qwen3");
        assert_eq!(meta.name.as_deref(), Some("Qwen test"));
        assert_eq!(meta.file_type, Some(15));
        assert_eq!(meta.context_length, Some(4096));
        assert_eq!(meta.tensor_count, 1);
        assert_eq!(meta.bytes, bytes.len() as u64);
    }

    #[test]
    fn rejects_unbounded_counts_and_truncated_tensor_data() {
        let mut bytes = fixture();
        assert!(parse(&bytes[..bytes.len() - 33]).is_err());
        bytes[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(parse(&bytes).is_err());
    }

    #[test]
    fn rejects_duplicate_keys_split_models_and_nested_arrays() {
        let duplicate = fixture_with(1, |bytes| {
            string_entry(bytes, "general.architecture", "qwen3");
        });
        assert!(parse(&duplicate).is_err());
        let split = fixture_with(1, |bytes| u32_entry(bytes, "split.count", 2));
        assert!(parse(&split).is_err());
        let nested = fixture_with(1, |bytes| {
            string(bytes, "tokenizer.invalid");
            bytes.extend_from_slice(&9_u32.to_le_bytes());
            bytes.extend_from_slice(&9_u32.to_le_bytes());
            bytes.extend_from_slice(&1_u64.to_le_bytes());
        });
        assert!(parse(&nested).is_err());
    }

    #[test]
    fn accepts_v2_and_rejects_tensor_offset_and_shape_mismatches() {
        let mut bytes = fixture();
        bytes[4..8].copy_from_slice(&2_u32.to_le_bytes());
        assert_eq!(parse(&bytes).unwrap().version, 2);
        let name = b"token_embd.weight";
        let dims = bytes
            .windows(name.len())
            .position(|field| field == name)
            .unwrap()
            + name.len();
        let offset = dims + 16;
        bytes[offset..offset + 8].copy_from_slice(&32_u64.to_le_bytes());
        assert!(parse(&bytes).is_err());
        bytes[offset..offset + 8].copy_from_slice(&0_u64.to_le_bytes());
        bytes[dims + 4..dims + 12].copy_from_slice(&1_u64.to_le_bytes());
        assert!(parse(&bytes).is_err());
    }
}
