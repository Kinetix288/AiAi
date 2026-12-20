use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

/// Maximum metadata prefix bytes to read from a GGUF file (16 MiB).
/// Keeps header inspection instantaneous even on multi-GB sharded models.
const MAX_HEADER_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TENSOR_COUNT: u64 = 1_000_000;
const MAX_KV_ENTRIES: u64 = 16_384;
const MAX_ARRAY_LEN: u64 = 2_000_000;
const MAX_STRING_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GgufMetadata {
    pub architecture: Option<String>,
    pub block_count: Option<u32>,
    pub head_count: Option<u32>,
    pub head_count_kv: Option<u32>,
    pub embedding_length: Option<u32>,
    pub context_length: Option<u32>,
    pub key_length: Option<u32>,
    pub value_length: Option<u32>,
}

impl GgufMetadata {
    /// Returns effective per-layer K and V head dimensions if sufficient metadata is present.
    pub fn kv_head_dims(&self) -> Option<(u32, u32, u32, u32)> {
        let layers = self.block_count.filter(|&v| v > 0)?;
        let heads = self.head_count.filter(|&v| v > 0)?;
        let kv_heads = self.head_count_kv.filter(|&v| v > 0).unwrap_or(heads);
        let fallback_dim = self
            .embedding_length
            .filter(|&e| e > 0)
            .map(|e| e / heads)
            .filter(|&d| d > 0);
        let k_dim = self.key_length.filter(|&v| v > 0).or(fallback_dim)?;
        let v_dim = self.value_length.filter(|&v| v > 0).or(Some(k_dim))?;
        Some((layers, kv_heads, k_dim, v_dim))
    }
}

#[derive(Debug, Clone)]
enum SimpleVal {
    Str(String),
    U32(u32),
}

fn read_u8<R: Read>(r: &mut R) -> io::Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

fn read_u32<R: Read>(r: &mut R) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn skip_exact<R: Read>(r: &mut R, mut n: u64) -> io::Result<()> {
    let mut buf = [0u8; 4096];
    while n > 0 {
        let chunk = (n as usize).min(buf.len());
        r.read_exact(&mut buf[..chunk])?;
        n -= chunk as u64;
    }
    Ok(())
}

fn read_gguf_string<R: Read>(r: &mut R) -> io::Result<String> {
    let len = read_u64(r)?;
    if len > MAX_STRING_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "GGUF string exceeds safety limit",
        ));
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn fixed_scalar_size(vtype: u32) -> Option<u64> {
    match vtype {
        0 | 1 | 7 => Some(1),  // uint8, int8, bool
        2 | 3 => Some(2),      // uint16, int16
        4 | 5 | 6 => Some(4),  // uint32, int32, float32
        10 | 11 | 12 => Some(8), // uint64, int64, float64
        _ => None,
    }
}

fn read_or_skip_value<R: Read>(
    r: &mut R,
    vtype: u32,
    capture: bool,
    depth: u8,
) -> io::Result<Option<SimpleVal>> {
    if depth > 4 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "GGUF nested array depth exceeded",
        ));
    }
    match vtype {
        0 => {
            let v = read_u8(r)?;
            Ok(capture.then_some(SimpleVal::U32(v as u32)))
        }
        1 | 7 => {
            let _ = read_u8(r)?;
            Ok(None)
        }
        2 => {
            let mut b = [0u8; 2];
            r.read_exact(&mut b)?;
            Ok(capture.then_some(SimpleVal::U32(u16::from_le_bytes(b) as u32)))
        }
        3 => {
            skip_exact(r, 2)?;
            Ok(None)
        }
        4 => {
            let v = read_u32(r)?;
            Ok(capture.then_some(SimpleVal::U32(v)))
        }
        5 => {
            let v = read_u32(r)? as i32;
            Ok((capture && v >= 0).then_some(SimpleVal::U32(v as u32)))
        }
        6 => {
            skip_exact(r, 4)?;
            Ok(None)
        }
        10 => {
            let v = read_u64(r)?;
            Ok((capture && v <= u32::MAX as u64).then_some(SimpleVal::U32(v as u32)))
        }
        11 => {
            let v = read_u64(r)? as i64;
            Ok((capture && v >= 0 && v <= u32::MAX as i64).then_some(SimpleVal::U32(v as u32)))
        }
        12 => {
            skip_exact(r, 8)?;
            Ok(None)
        }
        8 => {
            if capture {
                Ok(Some(SimpleVal::Str(read_gguf_string(r)?)))
            } else {
                let len = read_u64(r)?;
                if len > MAX_HEADER_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "GGUF skipped string exceeds header bound",
                    ));
                }
                skip_exact(r, len)?;
                Ok(None)
            }
        }
        9 => {
            let elem_type = read_u32(r)?;
            let count = read_u64(r)?;
            if count > MAX_ARRAY_LEN {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "GGUF array length exceeds safety limit",
                ));
            }
            // Per-layer arrays (e.g. attention.head_count_kv on hybrid models): take max if uint32/int32
            if capture && matches!(elem_type, 4 | 5) && count > 0 && count <= 512 {
                let mut max_v: u32 = 0;
                for _ in 0..count {
                    let raw = read_u32(r)?;
                    let val = if elem_type == 5 {
                        (raw as i32).max(0) as u32
                    } else {
                        raw
                    };
                    if val > max_v {
                        max_v = val;
                    }
                }
                return Ok(Some(SimpleVal::U32(max_v)));
            }
            if let Some(sz) = fixed_scalar_size(elem_type) {
                let total = count.checked_mul(sz).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "GGUF array size overflow")
                })?;
                skip_exact(r, total)?;
                return Ok(None);
            }
            for _ in 0..count {
                read_or_skip_value(r, elem_type, false, depth + 1)?;
            }
            Ok(None)
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Unsupported GGUF value type {}", vtype),
        )),
    }
}

fn is_interesting_key(key: &str) -> bool {
    key == "general.architecture"
        || key.ends_with(".block_count")
        || key.ends_with(".attention.head_count")
        || key.ends_with(".attention.head_count_kv")
        || key.ends_with(".embedding_length")
        || key.ends_with(".context_length")
        || key.ends_with(".attention.key_length")
        || key.ends_with(".attention.value_length")
}

/// Parses GGUF v2/v3 metadata from any `Read` stream within a bounded prefix limit.
pub fn parse_gguf_reader<R: Read>(reader: R) -> Result<GgufMetadata, String> {
    let mut r = reader.take(MAX_HEADER_BYTES);
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)
        .map_err(|e| format!("Failed reading GGUF magic: {}", e))?;
    if &magic != b"GGUF" {
        return Err("Not a valid GGUF file (bad magic)".into());
    }

    let version = read_u32(&mut r).map_err(|e| format!("Failed reading GGUF version: {}", e))?;
    if !matches!(version, 2 | 3) {
        return Err(format!("Unsupported GGUF version {}", version));
    }

    let tensor_count =
        read_u64(&mut r).map_err(|e| format!("Failed reading GGUF tensor count: {}", e))?;
    if tensor_count > MAX_TENSOR_COUNT {
        return Err(format!(
            "GGUF tensor count {} exceeds safety limit",
            tensor_count
        ));
    }
    let kv_count =
        read_u64(&mut r).map_err(|e| format!("Failed reading GGUF KV count: {}", e))?;
    if kv_count > MAX_KV_ENTRIES {
        return Err(format!("GGUF KV count {} exceeds safety limit", kv_count));
    }

    let mut raw_map: HashMap<String, SimpleVal> = HashMap::new();
    for _ in 0..kv_count {
        let key = match read_gguf_string(&mut r) {
            Ok(k) => k,
            Err(_) => break, // Stop gracefully if bounded prefix ends mid-metadata
        };
        let vtype = match read_u32(&mut r) {
            Ok(t) => t,
            Err(_) => break,
        };
        let capture = is_interesting_key(&key);
        match read_or_skip_value(&mut r, vtype, capture, 0) {
            Ok(Some(v)) => {
                raw_map.insert(key, v);
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }

    let arch = match raw_map.get("general.architecture") {
        Some(SimpleVal::Str(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    };

    let lookup_u32 = |suffix: &str| -> Option<u32> {
        if let Some(ref a) = arch {
            if let Some(SimpleVal::U32(v)) = raw_map.get(&format!("{a}.{suffix}")) {
                return Some(*v);
            }
        }
        // Fallback if general.architecture was missing or appeared after the key
        raw_map.iter().find_map(|(k, v)| {
            if k.ends_with(&format!(".{suffix}")) {
                if let SimpleVal::U32(n) = v {
                    return Some(*n);
                }
            }
            None
        })
    };

    Ok(GgufMetadata {
        architecture: arch.clone(),
        block_count: lookup_u32("block_count"),
        head_count: lookup_u32("attention.head_count"),
        head_count_kv: lookup_u32("attention.head_count_kv"),
        embedding_length: lookup_u32("embedding_length"),
        context_length: lookup_u32("context_length"),
        key_length: lookup_u32("attention.key_length"),
        value_length: lookup_u32("attention.value_length"),
    })
}

/// If `path` is a non-first split shard (e.g. `model-00002-of-00003.gguf`),
/// resolves the sibling first shard (`model-00001-of-00003.gguf`) so header
/// metadata is always read from shard 1.
pub fn resolve_primary_shard_path(path: &Path) -> std::path::PathBuf {
    let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
        return path.to_path_buf();
    };
    let lower = fname.to_ascii_lowercase();
    if let Some(of_pos) = lower.rfind("-of-") {
        if of_pos >= 6 && fname.as_bytes().get(of_pos - 6) == Some(&b'-') {
            let idx_slice = &fname[of_pos - 5..of_pos];
            if idx_slice.bytes().all(|b| b.is_ascii_digit()) && idx_slice != "00001" {
                let candidate_name = format!(
                    "{}00001{}",
                    &fname[..of_pos - 5],
                    &fname[of_pos..]
                );
                let candidate = path.with_file_name(candidate_name);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    path.to_path_buf()
}

/// Opens a GGUF file (resolving shard 1 for split models) and parses its metadata header.
pub fn parse_gguf_file(path: &Path) -> Result<GgufMetadata, String> {
    let primary = resolve_primary_shard_path(path);
    let f =
        File::open(&primary).map_err(|e| format!("Failed to open {}: {}", primary.display(), e))?;
    parse_gguf_reader(BufReader::new(f))
}

#[cfg(test)]
pub(crate) mod test_helpers {
    pub fn push_str(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as u64).to_le_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    pub fn push_kv_str(buf: &mut Vec<u8>, k: &str, v: &str) {
        push_str(buf, k);
        buf.extend_from_slice(&8u32.to_le_bytes());
        push_str(buf, v);
    }

    pub fn push_kv_u32(buf: &mut Vec<u8>, k: &str, v: u32) {
        push_str(buf, k);
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn build_gguf(entries: &[(&str, Result<u32, &str>)]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"GGUF");
        buf.extend_from_slice(&3u32.to_le_bytes());
        buf.extend_from_slice(&0u64.to_le_bytes());
        buf.extend_from_slice(&(entries.len() as u64).to_le_bytes());
        for (k, v) in entries {
            match v {
                Ok(n) => push_kv_u32(&mut buf, k, *n),
                Err(s) => push_kv_str(&mut buf, k, s),
            }
        }
        buf
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::*;
    use super::*;

    #[test]
    fn parses_llama_gqa_header() {
        let data = build_gguf(&[
            ("general.architecture", Err("llama")),
            ("llama.block_count", Ok(32)),
            ("llama.attention.head_count", Ok(32)),
            ("llama.attention.head_count_kv", Ok(8)),
            ("llama.embedding_length", Ok(4096)),
            ("llama.context_length", Ok(131072)),
        ]);
        let meta = parse_gguf_reader(&data[..]).unwrap();
        assert_eq!(meta.architecture.as_deref(), Some("llama"));
        assert_eq!(meta.block_count, Some(32));
        assert_eq!(meta.head_count, Some(32));
        assert_eq!(meta.head_count_kv, Some(8));
        assert_eq!(meta.context_length, Some(131072));
        assert_eq!(meta.kv_head_dims(), Some((32, 8, 128, 128)));
    }

    #[test]
    fn parses_qwen_with_explicit_key_value_lengths() {
        let data = build_gguf(&[
            ("general.architecture", Err("qwen2")),
            ("qwen2.block_count", Ok(48)),
            ("qwen2.attention.head_count", Ok(40)),
            ("qwen2.attention.head_count_kv", Ok(8)),
            ("qwen2.embedding_length", Ok(5120)),
            ("qwen2.context_length", Ok(32768)),
            ("qwen2.attention.key_length", Ok(128)),
            ("qwen2.attention.value_length", Ok(128)),
        ]);
        let meta = parse_gguf_reader(&data[..]).unwrap();
        assert_eq!(meta.architecture.as_deref(), Some("qwen2"));
        assert_eq!(meta.kv_head_dims(), Some((48, 8, 128, 128)));
    }

    #[test]
    fn rejects_corrupt_magic_and_handles_truncated_stream() {
        assert!(parse_gguf_reader(&b"NOPE\x03\x00\x00\x00"[..]).is_err());
        assert!(parse_gguf_reader(&b"GG"[..]).is_err());

        // Valid header claiming 2 KVs but truncated after first
        let mut trunc = Vec::new();
        trunc.extend_from_slice(b"GGUF");
        trunc.extend_from_slice(&3u32.to_le_bytes());
        trunc.extend_from_slice(&0u64.to_le_bytes());
        trunc.extend_from_slice(&2u64.to_le_bytes());
        push_kv_str(&mut trunc, "general.architecture", "llama");
        trunc.extend_from_slice(&[0x05, 0x00]); // truncated second key
        let meta = parse_gguf_reader(&trunc[..]).unwrap();
        assert_eq!(meta.architecture.as_deref(), Some("llama"));
        assert_eq!(meta.kv_head_dims(), None);
    }

    #[test]
    fn skips_scalar_and_string_arrays_and_reads_per_layer_kv_heads() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"GGUF");
        buf.extend_from_slice(&3u32.to_le_bytes());
        buf.extend_from_slice(&0u64.to_le_bytes());
        buf.extend_from_slice(&6u64.to_le_bytes());

        push_kv_str(&mut buf, "general.architecture", "gemma2");
        // String array (tokenizer.ggml.tokens) to skip cleanly
        push_str(&mut buf, "tokenizer.ggml.tokens");
        buf.extend_from_slice(&9u32.to_le_bytes()); // Array
        buf.extend_from_slice(&8u32.to_le_bytes()); // String
        buf.extend_from_slice(&2u64.to_le_bytes());
        push_str(&mut buf, "hello");
        push_str(&mut buf, "world");

        // Per-layer uint32 array for attention.head_count_kv
        push_str(&mut buf, "gemma2.attention.head_count_kv");
        buf.extend_from_slice(&9u32.to_le_bytes()); // Array
        buf.extend_from_slice(&4u32.to_le_bytes()); // Uint32
        buf.extend_from_slice(&3u64.to_le_bytes());
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(&8u32.to_le_bytes());
        buf.extend_from_slice(&4u32.to_le_bytes());

        push_kv_u32(&mut buf, "gemma2.block_count", 42);
        push_kv_u32(&mut buf, "gemma2.attention.head_count", 16);
        push_kv_u32(&mut buf, "gemma2.embedding_length", 3584);

        let meta = parse_gguf_reader(&buf[..]).unwrap();
        assert_eq!(meta.architecture.as_deref(), Some("gemma2"));
        assert_eq!(meta.head_count_kv, Some(8));
        assert_eq!(meta.kv_head_dims(), Some((42, 8, 224, 224)));
    }

    #[test]
    fn rejects_unsupported_versions_and_absurd_counts_without_oom() {
        // Unsupported versions: 0, 1, 4
        for bad_ver in [0u32, 1, 4, u32::MAX] {
            let mut buf = Vec::new();
            buf.extend_from_slice(b"GGUF");
            buf.extend_from_slice(&bad_ver.to_le_bytes());
            buf.extend_from_slice(&0u64.to_le_bytes());
            buf.extend_from_slice(&0u64.to_le_bytes());
            assert!(parse_gguf_reader(&buf[..]).is_err());
        }

        // Absurd tensor count
        let mut bad_tensors = Vec::new();
        bad_tensors.extend_from_slice(b"GGUF");
        bad_tensors.extend_from_slice(&3u32.to_le_bytes());
        bad_tensors.extend_from_slice(&u64::MAX.to_le_bytes());
        bad_tensors.extend_from_slice(&0u64.to_le_bytes());
        assert!(parse_gguf_reader(&bad_tensors[..]).is_err());

        // Absurd KV count
        let mut bad_kv = Vec::new();
        bad_kv.extend_from_slice(b"GGUF");
        bad_kv.extend_from_slice(&3u32.to_le_bytes());
        bad_kv.extend_from_slice(&0u64.to_le_bytes());
        bad_kv.extend_from_slice(&u64::MAX.to_le_bytes());
        assert!(parse_gguf_reader(&bad_kv[..]).is_err());

        // Absurd array length in metadata stops cleanly without OOM or panic
        let mut bad_arr = Vec::new();
        bad_arr.extend_from_slice(b"GGUF");
        bad_arr.extend_from_slice(&3u32.to_le_bytes());
        bad_arr.extend_from_slice(&0u64.to_le_bytes());
        bad_arr.extend_from_slice(&1u64.to_le_bytes());
        push_str(&mut bad_arr, "tokenizer.ggml.tokens");
        bad_arr.extend_from_slice(&9u32.to_le_bytes());
        bad_arr.extend_from_slice(&8u32.to_le_bytes());
        bad_arr.extend_from_slice(&u64::MAX.to_le_bytes());
        let meta = parse_gguf_reader(&bad_arr[..]).unwrap();
        assert_eq!(meta.kv_head_dims(), None);
    }

    #[test]
    fn resolves_primary_shard_for_split_gguf_filenames() {
        let dir = std::env::temp_dir().join(format!("aiai_gguf_shard_{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let shard1 = dir.join("model-00001-of-00003.gguf");
        let shard2 = dir.join("model-00002-of-00003.gguf");
        let data = build_gguf(&[
            ("general.architecture", Err("llama")),
            ("llama.block_count", Ok(32)),
            ("llama.attention.head_count", Ok(32)),
            ("llama.attention.head_count_kv", Ok(8)),
            ("llama.embedding_length", Ok(4096)),
        ]);
        std::fs::write(&shard1, &data).unwrap();
        std::fs::write(&shard2, b"not-a-header").unwrap();

        assert_eq!(resolve_primary_shard_path(&shard2), shard1);
        let parsed = parse_gguf_file(&shard2).unwrap();
        assert_eq!(parsed.block_count, Some(32));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
