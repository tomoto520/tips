//! Single-instance guard using an advisory lock on `<data_dir>/tips.lock`.
//!
//! `std::fs::File::try_lock` is cross-platform (flock on Unix, LockFileEx on
//! Windows) and the OS releases the lock automatically when the process exits,
//! so a stale lock file left on disk never blocks the next launch.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

pub const LOCK_FILE_NAME: &str = "tips.lock";

#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
    path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockError {
    AlreadyRunning,
    Io(String),
}

impl InstanceLock {
    pub fn acquire_in(data_dir: &Path) -> Result<Self, LockError> {
        std::fs::create_dir_all(data_dir)
            .map_err(|err| LockError::Io(format!("create data dir {}: {err}", data_dir.display())))?;
        let path = data_dir.join(LOCK_FILE_NAME);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|err| LockError::Io(format!("open lock file {}: {err}", path.display())))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file, path }),
            Err(TryLockError::WouldBlock) => Err(LockError::AlreadyRunning),
            Err(TryLockError::Error(err)) => Err(LockError::Io(format!(
                "lock {}: {err}",
                path.display()
            ))),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "tips-lock-{tag}-{}-{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn second_acquire_is_blocked_until_first_releases() {
        let dir = temp_dir("guard");
        let first = InstanceLock::acquire_in(&dir).unwrap();
        assert_eq!(first.path(), dir.join("tips.lock"));
        let second = InstanceLock::acquire_in(&dir);
        assert!(matches!(second, Err(LockError::AlreadyRunning)));
        drop(first);
        // The lock file may remain on disk, but the advisory lock is released.
        let third = InstanceLock::acquire_in(&dir).unwrap();
        drop(third);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
