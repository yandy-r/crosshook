use std::fmt::Write as _;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use sha2::{Digest, Sha256};

/// A regular file and the stat used to bound its read and stamp the cache row.
pub(crate) struct TrainerFile<'a> {
    path: &'a Path,
    file: File,
    stat: Metadata,
}

impl<'a> TrainerFile<'a> {
    pub(crate) fn open(path: &'a Path) -> Option<Self> {
        // A FIFO at this path must not block before we can check its type.
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(nix::libc::O_NONBLOCK)
            .open(path)
            .ok()?;
        let stat = file.metadata().ok()?;
        stat.is_file().then_some(Self { path, file, stat })
    }

    pub(crate) fn stat(&self) -> &Metadata {
        &self.stat
    }

    pub(crate) fn path(&self) -> &Path {
        self.path
    }

    pub(crate) fn hash(mut self) -> Option<String> {
        let hash = hash_exact_bytes(&mut self.file, self.stat.len()).ok()?;
        let after = self.path.metadata().ok()?;
        (after.dev() == self.stat.dev()
            && after.ino() == self.stat.ino()
            && after.len() == self.stat.len()
            && after.mtime() == self.stat.mtime()
            && after.mtime_nsec() == self.stat.mtime_nsec()
            && after.ctime() == self.stat.ctime()
            && after.ctime_nsec() == self.stat.ctime_nsec())
        .then_some(hash)
    }
}

/// Returns a lowercase SHA-256 digest for a regular file using constant memory.
/// Returns `None` when opening or reading fails, or the stat changes during the read.
pub fn hash_trainer_file(path: &Path) -> Option<String> {
    TrainerFile::open(path)?.hash()
}

fn hash_exact_bytes(reader: &mut impl Read, mut remaining: u64) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    while remaining > 0 {
        let count = remaining.min(buffer.len() as u64) as usize;
        let chunk = &mut buffer[..count];
        reader.read_exact(chunk)?;
        hasher.update(chunk);
        remaining -= count as u64;
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trainer_hash_reads_only_the_measured_length() {
        let bytes = vec![b'x'; 128 * 1024 + 1];
        let mut reader = io::Cursor::new(&bytes);
        let measured = (bytes.len() - 1) as u64;
        let hash = hash_exact_bytes(&mut reader, measured).unwrap();
        assert_eq!(reader.position(), measured);
        assert_eq!(
            hash,
            "15601535eca4a38b7e31ad6494861121cb9f84ccf55d4beb6a707d4f7a87813d"
        );
    }

    #[test]
    fn trainer_hash_rejects_a_short_read() {
        let mut reader = &b"abc"[..];
        let error = hash_exact_bytes(&mut reader, 4).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }
}
