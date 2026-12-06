//! Output writing for the frozen pre-M5 diagnostic: one direct file under `/tmp`, never overwritten.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// Accepts only one direct filename beneath `/tmp`.
///
/// # Errors
///
/// Returns an error for non-`/tmp`, relative, nested, traversal, or empty paths.
pub fn validate_pre_m5_output_path(path: &Path) -> Result<(), String> {
    let relative = path.strip_prefix("/tmp").map_err(|_| {
        format!(
            "pre-M5 diagnostic output must be directly under /tmp: {}",
            path.display()
        )
    })?;
    let mut components = relative.components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return Err(format!(
            "pre-M5 diagnostic output must be one direct filename under /tmp without nesting or traversal: {}",
            path.display()
        ));
    }
    Ok(())
}

/// A validated output path, checked before the run starts so a collision fails fast.
pub(crate) struct PreM5Output {
    path: PathBuf,
}

impl PreM5Output {
    /// Validates the path and refuses an existing target (including a symlink).
    pub(crate) fn prepare(path: &Path) -> Result<Self, String> {
        validate_pre_m5_output_path(path)?;
        if fs::symlink_metadata(path).is_ok() {
            return Err(format!(
                "pre-M5 diagnostic output already exists; refusing to overwrite: {}",
                path.display()
            ));
        }
        Ok(Self {
            path: path.to_path_buf(),
        })
    }

    /// Writes a temporary sibling, then hard-links it into place (fails if the name now exists).
    pub(crate) fn publish(self, bytes: &[u8]) -> Result<(), String> {
        let name = self
            .path
            .file_name()
            .ok_or_else(|| "pre-M5 diagnostic output has no file name".to_owned())?;
        let temp = self.path.with_file_name(format!(
            ".{}.{}.partial",
            name.to_string_lossy(),
            std::process::id()
        ));
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|e| format!("cannot create {}: {e}", temp.display()))?;
            file.write_all(bytes)
                .and_then(|()| file.sync_all())
                .map_err(|e| format!("cannot write {}: {e}", temp.display()))?;
            fs::hard_link(&temp, &self.path).map_err(|e| {
                format!(
                    "cannot publish pre-M5 diagnostic output {} without overwrite: {e}",
                    self.path.display()
                )
            })
        })();
        let _ = fs::remove_file(&temp);
        result
    }
}

/// Validates the path, then writes `bytes` without overwriting an existing file.
///
/// # Errors
///
/// Returns path, collision, or I/O errors.
pub fn write_pre_m5_output(path: &Path, bytes: &[u8]) -> Result<(), String> {
    PreM5Output::prepare(path)?.publish(bytes)
}
