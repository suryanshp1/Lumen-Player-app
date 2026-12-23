use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const CHUNK_SIZE: u64 = 65_536;

/// Computes the OpenSubtitles 64-bit movie hash (file_size + sum of first & last 64 KiB as u64 LE).
pub fn opensubtitles_hash(path: &Path) -> io::Result<(u64, String)> {
    let mut file = File::open(path)?;
    let file_size = file.metadata()?.len();
    let mut hash: u64 = file_size;

    let mut buf = vec![0u8; CHUNK_SIZE as usize];
    let head_read = file.read(&mut buf)?;
    for chunk in buf[..head_read].chunks_exact(8) {
        let word = u64::from_le_bytes(chunk.try_into().unwrap());
        hash = hash.wrapping_add(word);
    }

    let tail_offset = file_size.saturating_sub(CHUNK_SIZE);
    file.seek(SeekFrom::Start(tail_offset))?;
    let tail_read = file.read(&mut buf)?;
    for chunk in buf[..tail_read].chunks_exact(8) {
        let word = u64::from_le_bytes(chunk.try_into().unwrap());
        hash = hash.wrapping_add(word);
    }

    Ok((file_size, format!("{hash:016x}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn computes_deterministic_hash() {
        let tmp = std::env::temp_dir().join("lumen_osdb_hash_test.bin");
        let mut f = File::create(&tmp).unwrap();
        f.write_all(&vec![0x42u8; 131_072]).unwrap();
        let (sz, hex) = opensubtitles_hash(&tmp).unwrap();
        assert_eq!(sz, 131_072);
        assert_eq!(hex.len(), 16);
        let _ = std::fs::remove_file(tmp);
    }
}
