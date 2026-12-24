//! Writing small state files so that a crash or power cut cannot damage them.

use anyhow::{Context, Result};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

/// Replace `path` with `content`: afterwards the file holds either its old or
/// its new content, never a part of it, also after a power cut or on a full
/// disk. Blocking.
pub fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
    // The temporary name is fixed, so that an interrupted write leaves at most
    // one file behind and the next write reuses it. One writer at a time.
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    let written = File::create(&tmp).and_then(|mut file| {
        file.write_all(content)?;
        // Without this the rename can reach the disk before the content.
        file.sync_all()
    });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("Failed to write {}", tmp.display()));
    }
    std::fs::rename(&tmp, path).with_context(|| format!("Failed to replace {}", path.display()))?;
    // Make the rename itself durable; not possible on every platform.
    #[cfg(unix)]
    if let Some(dir) = path.parent().and_then(|dir| File::open(dir).ok()) {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_keeps_the_old_content() {
        let dir = std::env::temp_dir().join(format!("fyr-fsutil-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("camps.geojson");
        write_atomic(&path, b"old").unwrap();
        write_atomic(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        // A directory in the way of the temporary file makes the write fail.
        std::fs::create_dir(dir.join(".camps.geojson.tmp")).unwrap();
        assert!(write_atomic(&path, b"newer").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(dir);
    }
}
