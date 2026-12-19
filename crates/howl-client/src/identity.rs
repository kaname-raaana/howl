//! Moving this user to another device: an identity file of the key, sealed
//! with a passphrase the user types, and its use in place of the key this
//! device has. A server lets one session of a user in at a time, so the
//! device that last logs in signs the other out (`Refusal::Replaced`).

use howl_proto::{Keypair, OpenError};
use unicode_normalization::UnicodeNormalization;

/// The fewest characters a passphrase may have.
pub const MIN_PASSPHRASE: usize = 8;

/// Why moving the identity did not happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityError {
    /// The passphrase has fewer than `MIN_PASSPHRASE` characters.
    TooShort,
    /// The file is no identity file, or is cut short.
    NotIdentity,
    /// A later build of Howl wrote the file.
    Newer,
    /// The passphrase is wrong, or the file was changed.
    WrongPassphrase,
    /// The new key could not be written; the old one is still in use.
    NotWritten,
    /// The client stopped before it answered.
    Stopped,
}

impl From<OpenError> for IdentityError {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::NotIdentity => IdentityError::NotIdentity,
            OpenError::Newer => IdentityError::Newer,
            OpenError::WrongPassphrase => IdentityError::WrongPassphrase,
        }
    }
}

/// An identity file opened with its passphrase, not yet in use.
pub struct Opened {
    pub(crate) pair: Keypair,
    pub(crate) same: bool,
}

impl Opened {
    /// It is the identity this device uses already, so using it changes
    /// nothing.
    pub fn same(&self) -> bool {
        self.same
    }
}

/// What using an opened identity did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Imported {
    /// The device is the file's user now, and reconnects as them.
    Replaced,
    /// The device was that user already: nothing changed.
    Same,
}

/// Whether `passphrase` is long enough to seal an identity with.
pub fn passphrase_fits(passphrase: &str) -> bool {
    passphrase.nfc().count() >= MIN_PASSPHRASE
}

/// The bytes the key derivation reads: NFC, so text that two systems
/// compose differently opens the same file.
pub(crate) fn passphrase_bytes(passphrase: &str) -> Vec<u8> {
    passphrase.nfc().collect::<String>().into_bytes()
}
