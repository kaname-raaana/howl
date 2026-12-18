//! The runner's state directory: the extension's key, which is its
//! identity on the server, and the server it registered with, so a later
//! run needs no link.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use howl_proto::{Invite, Keypair, ServerKey, load_or_create_keypair};

/// The private key. `load_or_create_keypair` writes it through a
/// temporary file, which is created with mode 0600 on Unix.
const KEY: &str = "key";
/// The server's `howl://` link without a token.
const SERVER: &str = "server";

pub struct State {
    dir: PathBuf,
}

impl State {
    pub fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_owned(),
        })
    }

    pub fn key(&self) -> io::Result<Keypair> {
        load_or_create_keypair(&self.dir.join(KEY))
    }

    /// The server's address and key, as `set_server` kept them; `None`
    /// before the first registration.
    pub fn server(&self) -> io::Result<Option<(String, ServerKey)>> {
        let path = self.dir.join(SERVER);
        let text = match fs::read_to_string(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            read => read?,
        };
        let invite = Invite::parse(&text).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} holds no howl:// link", path.display()),
            )
        })?;
        Ok(Some((invite.addr, invite.key)))
    }

    pub fn set_server(&self, addr: &str, key: ServerKey) -> io::Result<()> {
        let link = Invite {
            addr: addr.to_owned(),
            key,
            token: None,
            channel: None,
        }
        .link();
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        writeln!(file, "{link}")?;
        file.persist(self.dir.join(SERVER))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_and_the_server_outlast_a_run() {
        let dir = tempfile::tempdir().unwrap();
        let state = State::open(&dir.path().join("state")).unwrap();
        assert_eq!(state.server().unwrap(), None);
        let key = state.key().unwrap();
        let server = ServerKey([7; 32]);
        state.set_server("127.0.0.1:7900", server).unwrap();
        let again = State::open(&dir.path().join("state")).unwrap();
        assert_eq!(again.key().unwrap().public(), key.public());
        assert_eq!(
            again.server().unwrap(),
            Some(("127.0.0.1:7900".into(), server))
        );
    }
}
