//! What differs by platform, and only that.

use std::io;
use std::path::Path;

/// Refuses the key at `path` when users other than its owner may read or
/// write it: on Unix, a group or other bit of its mode. A missing key
/// passes, as the runner writes a new one with mode 0600.
pub(crate) fn check_private(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = match std::fs::metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            read => read?.permissions().mode() & 0o777,
        };
        if mode & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "open to other users (mode {mode:03o}); run chmod 600 {}",
                    path.display()
                ),
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use crate::state::State;

    #[test]
    fn a_key_others_may_read_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let state = State::open(dir.path()).unwrap();
        let key = state.key().unwrap().public().to_owned();
        let path = dir.path().join("key");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let e = state.key().err().expect("a key mode 0644 is refused");
        assert!(e.to_string().contains(&*path.to_string_lossy()), "{e}");
        assert!(e.to_string().contains("chmod 600"), "{e}");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(state.key().unwrap().public(), &key);
    }
}
