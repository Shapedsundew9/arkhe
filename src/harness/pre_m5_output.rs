//! Race-resistant output publication for the frozen pre-M5 diagnostic.
//!
//! The containment guarantee assumes there is no malicious same-UID or privileged peer.
//! Same-UID processes are one security principal; an unprotected Linux `O_TMPFILE` can be
//! reached through `/proc/<pid>/fd` when the writer is dumpable, and privileged peers can cross
//! the filesystem protections entirely. A colliding output *name* is still always refused
//! atomically. Runs in an unresolved untrusted same-UID environment must not be released.

use std::path::{Component, Path};

/// Accepts only one direct, regular-style filename beneath the trusted `/tmp` directory.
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

#[cfg(target_os = "linux")]
mod linux {
    use super::validate_pre_m5_output_path;
    use std::ffi::{CStr, CString};
    use std::fs::File;
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Component, Path, PathBuf};

    const ROOT_PATH: &CStr = c"/";
    const TMP_NAME: &CStr = c"tmp";
    const EMPTY_PATH: &CStr = c"";
    const O_TMPFILE_FLAGS: i32 = libc::O_RDWR | libc::O_TMPFILE | libc::O_CLOEXEC;

    /// A pinned trusted directory plus an anonymous regular inode.
    ///
    /// No named write target exists until `publish` links the completed inode into `/tmp`.
    pub(crate) struct SecurePreM5Output {
        _root: File,
        directory: File,
        anonymous: File,
        path: PathBuf,
        file_name: CString,
    }

    impl SecurePreM5Output {
        /// Validates the trusted `/tmp` boundary, final-name absence, and anonymous inode.
        pub(crate) fn prepare(path: &Path) -> Result<Self, String> {
            validate_pre_m5_output_path(path)?;
            let file_name = path
                .strip_prefix("/tmp")
                .expect("validated direct /tmp path")
                .components()
                .next()
                .and_then(|component| match component {
                    Component::Normal(name) => Some(name),
                    _ => None,
                })
                .ok_or_else(|| {
                    "pre-M5 diagnostic output is missing its direct filename".to_owned()
                })?;
            let file_name = CString::new(file_name.as_bytes()).map_err(|_| {
                "pre-M5 diagnostic output path contains an interior NUL byte".to_owned()
            })?;
            let (root, directory) = open_trusted_tmp()?;
            preflight_absent(directory.as_raw_fd(), &file_name, path)?;
            let anonymous = open_anonymous_inode(directory.as_raw_fd(), path)?;
            Ok(Self {
                _root: root,
                directory,
                anonymous,
                path: path.to_owned(),
                file_name,
            })
        }

        /// Durably completes the anonymous inode and atomically publishes it without replacement.
        ///
        /// This does not isolate the anonymous inode from a malicious same-UID or privileged peer.
        /// In particular, without `O_EXCL`, a dumpable process's `/proc/<pid>/fd` entry can expose
        /// an `O_TMPFILE` to another process in the same security principal. `O_EXCL` cannot be
        /// used because it would prevent this capability's `AT_EMPTY_PATH` publication method.
        /// Such peers can also create colliding names, but a collision after preflight is refused.
        /// The anonymous inode is never written through a movable named file.
        pub(crate) fn publish(mut self, bytes: &[u8]) -> Result<(), String> {
            self.anonymous
                .write_all(bytes)
                .and_then(|_| self.anonymous.sync_all())
                .map_err(|error| {
                    format!(
                        "failed to write and sync anonymous pre-M5 diagnostic output {}: {error}",
                        self.path.display()
                    )
                })?;

            // SAFETY: both descriptors are live; names are NUL-terminated. AT_EMPTY_PATH publishes
            // the O_TMPFILE inode, and normal hard-link creation atomically refuses EEXIST.
            let linked = unsafe {
                libc::linkat(
                    self.anonymous.as_raw_fd(),
                    EMPTY_PATH.as_ptr(),
                    self.directory.as_raw_fd(),
                    self.file_name.as_ptr(),
                    libc::AT_EMPTY_PATH,
                )
            };
            if linked != 0 {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() == Some(libc::EEXIST) {
                    return Err(format!(
                        "pre-M5 diagnostic output no-overwrite refusal: {} appeared after preflight",
                        self.path.display()
                    ));
                }
                return Err(format!(
                    "failed to atomically publish anonymous pre-M5 diagnostic output {} without replacement: {error}",
                    self.path.display()
                ));
            }
            self.directory.sync_all().map_err(|error| {
                format!(
                    "failed to sync /tmp after publishing pre-M5 diagnostic output {}: {error}",
                    self.path.display()
                )
            })
        }
    }

    fn open_trusted_tmp() -> Result<(File, File), String> {
        let root = open_trusted_root()?;
        // SAFETY: the trusted root descriptor and NUL-terminated name are live for the call.
        let fd = unsafe {
            libc::openat(
                root.as_raw_fd(),
                TMP_NAME.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if fd < 0 {
            return Err(format!(
                "refusing unavailable or symlinked /tmp beneath the trusted root: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: open returned a unique owned descriptor.
        let directory = unsafe { File::from_raw_fd(fd) };
        let opened = stat_file(&directory, "/tmp opened descriptor")?;
        let named = stat_at_nofollow(root.as_raw_fd(), TMP_NAME, "root-relative /tmp")?;
        if !same_inode(&opened, &named) {
            return Err(
                "refusing /tmp trust boundary because its opened and root-relative identities differ"
                    .to_owned(),
            );
        }
        validate_tmp_metadata(&opened)?;
        Ok((root, directory))
    }

    fn open_trusted_root() -> Result<File, String> {
        // SAFETY: the literal path is NUL-terminated and the returned descriptor is owned here.
        let fd = unsafe {
            libc::open(
                ROOT_PATH.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if fd < 0 {
            return Err(format!(
                "refusing unavailable or symlinked / trust boundary: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: open returned a unique owned descriptor.
        let root = unsafe { File::from_raw_fd(fd) };
        validate_root_metadata(&stat_file(&root, "/ opened descriptor")?)?;
        Ok(root)
    }

    pub(super) fn stat_file(file: &File, label: &str) -> Result<libc::stat, String> {
        let mut metadata: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: the descriptor and writable stat pointer are valid for this call.
        if unsafe { libc::fstat(file.as_raw_fd(), &mut metadata) } != 0 {
            return Err(format!(
                "failed to verify {label}: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(metadata)
    }

    pub(super) fn stat_at_nofollow(
        directory_fd: i32,
        name: &CStr,
        label: &str,
    ) -> Result<libc::stat, String> {
        let mut metadata: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: the descriptor, name, and writable stat pointer are live for this call.
        if unsafe {
            libc::fstatat(
                directory_fd,
                name.as_ptr(),
                &mut metadata,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } != 0
        {
            return Err(format!(
                "failed to verify {label}: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(metadata)
    }

    pub(super) fn same_inode(left: &libc::stat, right: &libc::stat) -> bool {
        left.st_dev == right.st_dev && left.st_ino == right.st_ino
    }

    pub(super) fn validate_root_metadata(metadata: &libc::stat) -> Result<(), String> {
        if metadata.st_uid != 0 {
            return Err(format!(
                "refusing / trust boundary not owned by root (uid {}): unsupported trust boundary",
                metadata.st_uid
            ));
        }
        if metadata.st_mode & libc::S_IFMT != libc::S_IFDIR {
            return Err("refusing / trust boundary that is not a physical directory".to_owned());
        }
        // For POSIX ACLs, stat's group permission bits are the effective ACL mask. Therefore
        // rejecting group write also rejects every named-user/group ACL write grant, while the
        // other-write bit rejects the effective ACL_OTHER permissions.
        if metadata.st_mode & (libc::S_IWGRP | libc::S_IWOTH) != 0 {
            return Err(
                "refusing / trust boundary writable by an effective group/other POSIX ACL class"
                    .to_owned(),
            );
        }
        Ok(())
    }

    pub(super) fn validate_tmp_metadata(metadata: &libc::stat) -> Result<(), String> {
        if metadata.st_uid != 0 {
            return Err(format!(
                "refusing /tmp trust boundary not owned by root (uid {}): unsupported trust boundary",
                metadata.st_uid
            ));
        }
        if metadata.st_mode & libc::S_IFMT != libc::S_IFDIR {
            return Err("refusing /tmp trust boundary that is not a physical directory".to_owned());
        }
        if metadata.st_mode & libc::S_ISVTX == 0 {
            return Err(
                "refusing /tmp trust boundary without the sticky bit: unsupported trust boundary"
                    .to_owned(),
            );
        }
        Ok(())
    }

    fn preflight_absent(directory_fd: i32, file_name: &CStr, path: &Path) -> Result<(), String> {
        let mut metadata: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: all pointers and the pinned directory descriptor are valid for this call.
        let found = unsafe {
            libc::fstatat(
                directory_fd,
                file_name.as_ptr(),
                &mut metadata,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if found == 0 {
            return Err(format!(
                "refusing existing pre-M5 diagnostic output name (regular file or symlink) without overwrite: {}",
                path.display()
            ));
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ENOENT) {
            return Err(format!(
                "failed to preflight pre-M5 diagnostic output {}: {error}",
                path.display()
            ));
        }
        Ok(())
    }

    fn open_anonymous_inode(directory_fd: i32, path: &Path) -> Result<File, String> {
        let dot = c".";
        // SAFETY: the descriptor and literal pathname are live; O_TMPFILE creates only an
        // anonymous inode, and the returned descriptor is immediately owned.
        let fd = unsafe { libc::openat(directory_fd, dot.as_ptr(), O_TMPFILE_FLAGS, 0o600) };
        if fd < 0 {
            return Err(format!(
                "pre-M5 diagnostic output requires Linux O_TMPFILE support under /tmp; refusing insecure fallback for {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: openat returned a unique owned descriptor.
        let anonymous = unsafe { File::from_raw_fd(fd) };
        let mut metadata: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: the descriptor and stat pointer are valid.
        if unsafe { libc::fstat(anonymous.as_raw_fd(), &mut metadata) } != 0 {
            return Err(format!(
                "failed to verify anonymous pre-M5 diagnostic output inode {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        if metadata.st_mode & libc::S_IFMT != libc::S_IFREG || metadata.st_nlink != 0 {
            return Err("O_TMPFILE did not return a regular diagnostic output inode".to_owned());
        }
        Ok(anonymous)
    }
}

#[cfg(target_os = "linux")]
pub(crate) use linux::SecurePreM5Output;

#[cfg(not(target_os = "linux"))]
pub(crate) struct SecurePreM5Output;

#[cfg(not(target_os = "linux"))]
impl SecurePreM5Output {
    pub(crate) fn prepare(path: &Path) -> Result<Self, String> {
        validate_pre_m5_output_path(path)?;
        Err("pre-M5 diagnostic output is unsupported outside Linux because O_TMPFILE atomic no-replace publication is required".to_owned())
    }

    pub(crate) fn publish(self, _bytes: &[u8]) -> Result<(), String> {
        Err("pre-M5 diagnostic output is unsupported outside Linux because O_TMPFILE atomic no-replace publication is required".to_owned())
    }
}

/// Writes a complete diagnostic object anonymously, then publishes it without overwrite.
///
/// This API never creates a named empty file. There is no fallback when Linux O_TMPFILE or
/// no-replace hard-link publication is unavailable.
///
/// # Errors
///
/// Returns path, trust-boundary, support, write, collision, or publication errors.
pub fn secure_write_pre_m5_output(path: &Path, bytes: &[u8]) -> Result<(), String> {
    SecurePreM5Output::prepare(path)?.publish(bytes)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::linux::{same_inode, stat_at_nofollow, stat_file};
    use super::linux::{validate_root_metadata, validate_tmp_metadata};
    use super::{SecurePreM5Output, secure_write_pre_m5_output};
    use std::os::fd::AsRawFd;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique(label: &str, root: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Path::new(root).join(format!(
            "arkhe_wp0b_{label}_{}_{}",
            std::process::id(),
            nonce
        ))
    }

    #[test]
    fn delayed_name_collision_is_an_explicit_no_overwrite_refusal() {
        let path = unique("delayed_collision", "/tmp");
        let output = SecurePreM5Output::prepare(&path).unwrap();
        std::fs::write(&path, b"peer-marker").unwrap();
        let error = output.publish(b"diagnostic").unwrap_err();
        assert!(error.contains("no-overwrite"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), b"peer-marker");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn moving_an_attackers_preflight_collision_cannot_move_our_inode_outside_tmp() {
        let path = unique("moved_collision", "/tmp");
        let outside = unique("moved_collision_peer", "/var/tmp");
        let output = SecurePreM5Output::prepare(&path).unwrap();
        std::fs::write(&path, b"peer-marker").unwrap();
        std::fs::rename(&path, &outside).unwrap();
        output.publish(b"diagnostic").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"diagnostic");
        assert_eq!(std::fs::read(&outside).unwrap(), b"peer-marker");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(outside).unwrap();
    }

    #[test]
    fn unsupported_nested_path_never_creates_an_empty_file_or_ancestor() {
        let root = unique("nested", "/tmp");
        let nested = root.join("report.json");
        assert!(secure_write_pre_m5_output(&nested, b"report").is_err());
        assert!(!root.exists());
    }

    fn directory_metadata(uid: libc::uid_t, mode: libc::mode_t) -> libc::stat {
        let mut metadata: libc::stat = unsafe { std::mem::zeroed() };
        metadata.st_uid = uid;
        metadata.st_mode = libc::S_IFDIR | mode;
        metadata.st_dev = 7;
        metadata.st_ino = 11;
        metadata
    }

    #[test]
    fn root_parent_metadata_requires_non_writable_effective_group_and_other_acl_classes() {
        let safe = directory_metadata(0, 0o755);
        validate_root_metadata(&safe).unwrap();

        let group_writable = directory_metadata(0, 0o775);
        let group_error = validate_root_metadata(&group_writable).unwrap_err();
        assert!(group_error.contains("POSIX ACL"), "{group_error}");

        let other_writable = directory_metadata(0, 0o757);
        let other_error = validate_root_metadata(&other_writable).unwrap_err();
        assert!(other_error.contains("POSIX ACL"), "{other_error}");

        let non_root = directory_metadata(1000, 0o755);
        assert!(
            validate_root_metadata(&non_root)
                .unwrap_err()
                .contains("root")
        );
    }

    #[test]
    fn tmp_metadata_requires_a_root_owned_sticky_physical_directory() {
        validate_tmp_metadata(&directory_metadata(0, 0o1777)).unwrap();
        assert!(
            validate_tmp_metadata(&directory_metadata(0, 0o777))
                .unwrap_err()
                .contains("sticky")
        );
        assert!(
            validate_tmp_metadata(&directory_metadata(1000, 0o1777))
                .unwrap_err()
                .contains("root")
        );
    }

    #[test]
    fn root_relative_identity_check_detects_a_renamed_replaced_tmp_assumption() {
        let root = unique("identity_parent", "/tmp");
        let opened_path = root.join("tmp");
        let moved_path = root.join("tmp_moved");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&opened_path).unwrap();
        let parent = std::fs::File::open(&root).unwrap();
        let pinned = std::fs::File::open(&opened_path).unwrap();
        let pinned_stat = stat_file(&pinned, "pinned test tmp").unwrap();
        let before = stat_at_nofollow(parent.as_raw_fd(), c"tmp", "test tmp").unwrap();
        assert!(same_inode(&pinned_stat, &before));

        std::fs::rename(&opened_path, &moved_path).unwrap();
        std::fs::create_dir(&opened_path).unwrap();
        let after = stat_at_nofollow(parent.as_raw_fd(), c"tmp", "replacement test tmp").unwrap();
        assert!(
            !same_inode(&pinned_stat, &after),
            "replacement must not share identity with the pinned directory"
        );

        std::fs::remove_dir(opened_path).unwrap();
        std::fs::remove_dir(moved_path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
