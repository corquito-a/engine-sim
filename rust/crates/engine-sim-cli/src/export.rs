//! Publish one complete export using a same-directory temporary file.
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(crate) fn write(
    path: &str,
    serialize: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<(), String> {
    publish(Path::new(path), serialize)
        .map_err(|error| format!("could not write {}: {}", path, error))
}

fn publish(
    path: &Path,
    serialize: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    publish_with_tickets(path, serialize, || NEXT.fetch_add(1, Ordering::Relaxed))
}

fn publish_with_tickets(
    path: &Path,
    serialize: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    mut next: impl FnMut() -> usize,
) -> io::Result<()> {
    // Do not replace a symlink, directory or device with an ordinary file.
    let permissions = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {
            if metadata.permissions().readonly() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "export destination is read-only",
                ));
            }
            Some(metadata.permissions())
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "export destination must be a regular file, not a symlink, directory or device",
            ))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut opened = None;
    for _ in 0..64 {
        let name = format!(".engine-sim-export-{}-{}.tmp", std::process::id(), next());
        let temporary = parent.join(name);
        // A caller can choose our generated temporary name as its destination.
        // Renaming a file onto itself succeeds, after which the cleanup guard
        // would delete the published output. Compare basenames, since relative
        // spellings such as `file` and `./file` can denote the same path.
        if temporary.file_name() == path.file_name() {
            continue;
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        // Temporary output should not expose data more widely than a private
        // destination before its existing permissions have been restored.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&temporary) {
            Ok(file) => {
                opened = Some((Temporary(temporary), file));
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    let (temporary, file) = opened.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not reserve an export temporary file",
        )
    })?;
    {
        let mut writer = BufWriter::new(file);
        serialize_and_flush(&mut writer, serialize)?;
        if let Some(permissions) = permissions {
            writer.get_ref().set_permissions(permissions)?;
        }
        // Close before rename, including on Windows. No publication happens
        // when serialization or flushing reports a failure.
    }
    fs::rename(&temporary.0, path)?;
    Ok(())
}

fn serialize_and_flush(
    writer: &mut dyn Write,
    serialize: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    serialize(writer)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn directory() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "engine-sim-export-tests-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }
    #[test]
    fn buffered_write_errors_and_flush_errors_are_not_ignored() {
        struct Failed {
            fail_write: bool,
        }
        impl Write for Failed {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.fail_write {
                    Err(io::Error::new(io::ErrorKind::Other, "disk full"))
                } else {
                    Ok(bytes.len())
                }
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::new(io::ErrorKind::Other, "flush failed"))
            }
        }
        for fail_write in [false, true] {
            let mut buffered = BufWriter::new(Failed { fail_write });
            assert!(
                serialize_and_flush(&mut buffered, |w| w.write_all(b"small buffered export"))
                    .is_err()
            );
        }
    }

    #[test]
    fn failed_serialization_preserves_destination_and_removes_temporary() {
        for existing in [false, true] {
            let dir = directory();
            let path = dir.join("output");
            if existing {
                fs::write(&path, b"original").unwrap();
            }
            let result = publish(&path, |writer| {
                writer.write_all(b"partial output")?;
                Err(io::Error::new(io::ErrorKind::Other, "injected disk full"))
            });
            assert!(result.is_err());
            if existing {
                assert_eq!(fs::read(&path).unwrap(), b"original");
            } else {
                assert!(!path.exists());
            }
            assert_eq!(fs::read_dir(&dir).unwrap().count(), usize::from(existing));
            fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn unwinding_serializer_removes_temporary_without_publishing() {
        let dir = directory();
        let path = dir.join("output");
        fs::write(&path, b"original").unwrap();
        let panic = std::panic::catch_unwind(|| {
            let _ = publish(&path, |writer| {
                writer.write_all(b"partial")?;
                panic!("injected serializer panic");
            });
        });
        assert!(panic.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn destination_matching_generated_temporary_name_is_not_deleted() {
        let dir = directory();
        let path = dir.join(format!(".engine-sim-export-{}-7.tmp", std::process::id()));
        let mut ticket = 6;
        publish_with_tickets(
            &path,
            |w| w.write_all(b"complete"),
            || {
                ticket += 1;
                ticket
            },
        )
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"complete");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn successful_replacement_and_rename_failure_clean_up() {
        let dir = directory();
        let path = dir.join("output");
        fs::write(&path, b"original").unwrap();
        publish(&path, |w| w.write_all(b"complete")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"complete");
        let blocked = dir.join("blocked");
        // Simulate a destination changing after preflight but before rename.
        assert!(publish(&blocked, |w| {
            fs::create_dir(&blocked)?;
            w.write_all(b"new")
        })
        .is_err());
        assert!(blocked.is_dir());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn private_permissions_are_preserved_and_readonly_files_are_not_replaced() {
        use std::os::unix::fs::PermissionsExt;
        let dir = directory();
        let path = dir.join("private");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        publish(&path, |w| w.write_all(b"new")).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(publish(&path, |w| w.write_all(b"bad")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_rejected_without_modifying_the_target() {
        let dir = directory();
        let target = dir.join("target");
        let link = dir.join("link");
        fs::write(&target, b"original").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(publish(&link, |w| w.write_all(b"new")).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        fs::remove_dir_all(dir).unwrap();
    }
}
