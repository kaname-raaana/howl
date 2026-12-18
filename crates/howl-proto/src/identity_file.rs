//! A private key sealed with a passphrase, as a file the user carries to
//! another device: Argon2id turns the passphrase into the key of an
//! XChaCha20-Poly1305 box that holds the private key.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305};

use crate::key::Keypair;

/// The first bytes of every identity file, whatever its format.
const MAGIC: [u8; 8] = *b"HOWL-ID\0";
/// The one format this build writes and reads.
const FORMAT: u8 = 1;
const SALT: usize = 16;
const NONCE: usize = 24;
const TAG: usize = 16;
/// The magic, the format, the KDF's cost, the salt and the nonce: the
/// box's associated data, so a change to any of them fails the box too.
const HEADER: usize = MAGIC.len() + 1 + 4 + 4 + 1 + SALT + NONCE;
const LEN: usize = HEADER + 32 + TAG;

/// What Argon2id costs: 64 MiB, three passes, one lane. On an Apple M5
/// Pro one derivation takes about 0.1 s; a phone takes a few times that.
const COST: Kdf = Kdf {
    memory_kib: 64 * 1024,
    passes: 3,
    lanes: 1,
};
/// The most a file may ask for: a damaged or crafted one must not make a
/// phone allocate gigabytes or work for minutes.
const MOST: Kdf = Kdf {
    memory_kib: 256 * 1024,
    passes: 16,
    lanes: 4,
};

/// The cost of the Argon2id derivation, as the file names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Kdf {
    memory_kib: u32,
    passes: u32,
    lanes: u8,
}

impl Kdf {
    fn within(self, most: Kdf) -> bool {
        (1..=most.lanes).contains(&self.lanes)
            && (1..=most.passes).contains(&self.passes)
            && (8 * u32::from(self.lanes)..=most.memory_kib).contains(&self.memory_kib)
    }

    fn derive(self, passphrase: &[u8], salt: &[u8; SALT]) -> [u8; 32] {
        let params = Params::new(
            self.memory_kib,
            self.passes,
            u32::from(self.lanes),
            Some(32),
        )
        .expect("the cost is within Argon2's bounds");
        let mut key = [0; 32];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(passphrase, salt, &mut key)
            .expect("the salt and the output have Argon2's lengths");
        key
    }
}

/// An identity file as it lies on disk: a header in the clear, then the
/// private key in its box.
#[derive(Clone, Debug, PartialEq, Eq)]
struct IdentityFile {
    kdf: Kdf,
    salt: [u8; SALT],
    nonce: [u8; NONCE],
    boxed: [u8; 32 + TAG],
}

impl IdentityFile {
    fn header(&self) -> [u8; HEADER] {
        let mut header = [0; HEADER];
        let mut at = 0;
        let mut put = |bytes: &[u8]| {
            header[at..at + bytes.len()].copy_from_slice(bytes);
            at += bytes.len();
        };
        put(&MAGIC);
        put(&[FORMAT]);
        put(&self.kdf.memory_kib.to_le_bytes());
        put(&self.kdf.passes.to_le_bytes());
        put(&[self.kdf.lanes]);
        put(&self.salt);
        put(&self.nonce);
        header
    }

    fn to_bytes(&self) -> Vec<u8> {
        [&self.header()[..], &self.boxed].concat()
    }

    fn parse(bytes: &[u8]) -> Result<Self, OpenError> {
        if bytes.get(..MAGIC.len()) != Some(&MAGIC[..]) {
            return Err(OpenError::NotIdentity);
        }
        match bytes.get(MAGIC.len()) {
            Some(&FORMAT) => {}
            Some(&later) if later > FORMAT => return Err(OpenError::Newer),
            _ => return Err(OpenError::NotIdentity),
        }
        let bytes: &[u8; LEN] = bytes.try_into().map_err(|_| OpenError::NotIdentity)?;
        let mut at = MAGIC.len() + 1;
        let mut take = |n: usize| {
            at += n;
            &bytes[at - n..at]
        };
        let u32_at = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let kdf = Kdf {
            memory_kib: u32_at(take(4)),
            passes: u32_at(take(4)),
            lanes: take(1)[0],
        };
        let file = IdentityFile {
            kdf,
            salt: take(SALT).try_into().unwrap(),
            nonce: take(NONCE).try_into().unwrap(),
            boxed: take(32 + TAG).try_into().unwrap(),
        };
        if !kdf.within(MOST) {
            return Err(OpenError::NotIdentity);
        }
        Ok(file)
    }
}

/// Why an identity file did not open. A wrong passphrase and a damaged
/// box look the same: either fails the box's tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    #[error("not a Howl identity file")]
    NotIdentity,
    #[error("an identity file of a later Howl")]
    Newer,
    #[error("a wrong passphrase, or a damaged file")]
    WrongPassphrase,
}

impl Keypair {
    /// This key sealed with `passphrase`, as an identity file's bytes. It
    /// takes one Argon2id derivation, so run it off any thread that must
    /// not wait.
    pub fn export(&self, passphrase: &[u8]) -> Vec<u8> {
        self.export_at(passphrase, COST)
    }

    fn export_at(&self, passphrase: &[u8], kdf: Kdf) -> Vec<u8> {
        let mut salt = [0; SALT];
        let mut nonce = [0; NONCE];
        getrandom::fill(&mut salt).expect("the system random source works");
        getrandom::fill(&mut nonce).expect("the system random source works");
        let mut file = IdentityFile {
            kdf,
            salt,
            nonce,
            boxed: [0; 32 + TAG],
        };
        let cipher = XChaCha20Poly1305::new(&kdf.derive(passphrase, &salt).into());
        let payload = Payload {
            msg: self.private(),
            aad: &file.header(),
        };
        let boxed = (cipher.encrypt(&nonce.into(), payload)).expect("32 bytes fit one box");
        file.boxed.copy_from_slice(&boxed);
        file.to_bytes()
    }

    /// The key an identity file holds, opened with `passphrase`. It takes
    /// one Argon2id derivation, as `export` does.
    pub fn import(bytes: &[u8], passphrase: &[u8]) -> Result<Keypair, OpenError> {
        let file = IdentityFile::parse(bytes)?;
        let cipher = XChaCha20Poly1305::new(&file.kdf.derive(passphrase, &file.salt).into());
        let payload = Payload {
            msg: &file.boxed,
            aad: &file.header(),
        };
        let private = (cipher.decrypt(&file.nonce.into(), payload))
            .map_err(|_| OpenError::WrongPassphrase)?;
        let private = private.try_into().map_err(|_| OpenError::NotIdentity)?;
        Ok(Keypair::from_private(private))
    }
}

/// Puts `pair` at `path` in place of the key there. The new key is
/// written and synced to a temporary file beside it first, then moved
/// over the old one, so the path holds the old key or the new one,
/// whole, whenever the process stops.
pub fn replace_keypair(path: &Path, pair: &Keypair) -> io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty());
    let mut file = tempfile::NamedTempFile::new_in(dir.unwrap_or(Path::new(".")))?;
    file.write_all(pair.private())?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    // The rename lives in the directory: sync it too where a directory
    // opens as a file (not on Windows, whose rename is already durable).
    if let Some(dir) = dir
        && let Ok(dir) = fs::File::open(dir)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The least cost Argon2id takes, so a test spends no time on it.
    const CHEAP: Kdf = Kdf {
        memory_kib: 8,
        passes: 1,
        lanes: 1,
    };

    #[test]
    fn an_export_imports_as_the_same_key() {
        let pair = Keypair::generate();
        let file = pair.export_at(b"correct horse", CHEAP);
        assert_eq!(file.len(), LEN);
        let back = Keypair::import(&file, b"correct horse").unwrap();
        assert_eq!(back.public(), pair.public());
        assert_eq!(back.private(), pair.private());
    }

    #[test]
    fn two_exports_of_one_key_differ() {
        let pair = Keypair::generate();
        let (a, b) = (
            pair.export_at(b"pass", CHEAP),
            pair.export_at(b"pass", CHEAP),
        );
        assert_ne!(a, b, "a new salt and nonce each time");
    }

    #[test]
    fn a_wrong_passphrase_fails() {
        let file = Keypair::generate().export_at(b"correct horse", CHEAP);
        let wrong = Keypair::import(&file, b"correct hors").map(|p| *p.public());
        assert_eq!(wrong, Err(OpenError::WrongPassphrase));
    }

    /// A flipped bit anywhere past the magic and the format fails: in the
    /// header through the associated data, in the box through its tag.
    #[test]
    fn a_damaged_file_fails() {
        let file = Keypair::generate().export_at(b"pass", CHEAP);
        for at in MAGIC.len() + 1..file.len() {
            let mut bad = file.clone();
            bad[at] ^= 1;
            let opened = Keypair::import(&bad, b"pass").map(|p| *p.public());
            assert!(opened.is_err(), "byte {at} changed, and it opened");
        }
    }

    #[test]
    fn a_short_or_long_file_is_no_identity() {
        let file = Keypair::generate().export_at(b"pass", CHEAP);
        for bad in [&file[..file.len() - 1], &file[..HEADER], &[][..]] {
            let opened = Keypair::import(bad, b"pass").map(|p| *p.public());
            assert_eq!(opened, Err(OpenError::NotIdentity));
        }
        let long = [&file[..], &[0]].concat();
        let opened = Keypair::import(&long, b"pass").map(|p| *p.public());
        assert_eq!(opened, Err(OpenError::NotIdentity));
        let key_file = Keypair::generate().private().to_vec();
        let opened = Keypair::import(&key_file, b"pass").map(|p| *p.public());
        assert_eq!(opened, Err(OpenError::NotIdentity));
    }

    #[test]
    fn a_later_format_says_so() {
        let mut file = Keypair::generate().export_at(b"pass", CHEAP);
        file[MAGIC.len()] = FORMAT + 1;
        // A later format may have another length too.
        file.push(0);
        let opened = Keypair::import(&file, b"pass").map(|p| *p.public());
        assert_eq!(opened, Err(OpenError::Newer));
        file[MAGIC.len()] = 0;
        let opened = Keypair::import(&file, b"pass").map(|p| *p.public());
        assert_eq!(opened, Err(OpenError::NotIdentity));
    }

    /// A file that asks for more work than `MOST` is refused before any.
    #[test]
    fn a_cost_out_of_bounds_is_refused() {
        let over = [
            Kdf {
                memory_kib: MOST.memory_kib + 1,
                ..COST
            },
            Kdf {
                passes: MOST.passes + 1,
                ..COST
            },
            Kdf { lanes: 0, ..COST },
        ];
        for kdf in over {
            let file = IdentityFile {
                kdf,
                salt: [0; SALT],
                nonce: [0; NONCE],
                boxed: [0; 32 + TAG],
            };
            let opened = Keypair::import(&file.to_bytes(), b"pass").map(|p| *p.public());
            assert_eq!(opened, Err(OpenError::NotIdentity), "{kdf:?}");
        }
        assert!(COST.within(MOST));
    }

    #[test]
    fn a_replace_leaves_the_new_key_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("id.key");
        let old = crate::load_or_create_keypair(&path).unwrap();
        let new = Keypair::generate();
        replace_keypair(&path, &new).unwrap();
        let read = crate::load_or_create_keypair(&path).unwrap();
        assert_eq!(read.public(), new.public());
        assert_ne!(read.public(), old.public());
        let left: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "no temporary file stays");
    }

    /// Prints what one derivation at `COST` takes on this machine:
    /// `cargo test --release -p howl-proto identity_file::tests::cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn cost() {
        let salt = [7; SALT];
        for _ in 0..3 {
            let start = std::time::Instant::now();
            COST.derive(b"correct horse battery", &salt);
            println!("one derivation: {:?}", start.elapsed());
        }
    }
}
