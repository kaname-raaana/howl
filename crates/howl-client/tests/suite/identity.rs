//! Moving a user to another device with an identity file.

use std::future::Future;

use crate::common::{TestServer, User};
use howl_client::{IdentityError, Imported, Refusal, Status};

fn wait<T>(answer: impl Future<Output = T>) -> T {
    let rt = tokio::runtime::Builder::new_current_thread().build();
    rt.unwrap().block_on(answer)
}

/// Bob's identity file makes Ann's device Bob: it logs in as him, and
/// his own device is signed out. A wrong passphrase changes nothing, and
/// using the file a second time changes nothing either.
#[test]
fn an_imported_identity_logs_in_as_its_user_and_signs_the_other_device_out() {
    let server = TestServer::start(&["Lobby"]);
    let key = server.key();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut ann = User::start(d1.path(), "Ann", &[&server]);
    let mut bob = User::start(d2.path(), "Bob", &[&server]);
    ann.connect(key);
    bob.connect(key);
    let (a, b) = (ann.me(), bob.me());

    let short = wait(bob.client.export_identity("short"));
    assert_eq!(short, Err(IdentityError::TooShort));
    let file = wait(bob.client.export_identity("correct horse")).unwrap();
    let wrong = wait(ann.client.open_identity(file.clone(), "correct hors"));
    assert_eq!(wrong.err(), Some(IdentityError::WrongPassphrase));
    let cut = wait(
        ann.client
            .open_identity(file[..40].to_vec(), "correct horse"),
    );
    assert_eq!(cut.err(), Some(IdentityError::NotIdentity));
    assert_eq!(ann.me(), a, "a failed open leaves the key");

    let opened = wait(ann.client.open_identity(file.clone(), "correct horse")).unwrap();
    assert!(!opened.same());
    assert_eq!(
        wait(ann.client.use_identity(opened)),
        Ok(Imported::Replaced)
    );
    assert_eq!(ann.me(), b, "the key on disk is Bob's");
    ann.until("online as Bob", |u| {
        u.online(key) && u.room(key).is_some_and(|r| r.me == b)
    });
    assert_eq!(ann.settings.as_ref().unwrap().me, b);
    bob.until("Bob's device signed out", |u| {
        u.status(key) == Some(&Status::Refused(Refusal::Replaced))
    });
    ann.until("Ann gone from the room", |u| {
        u.room(key)
            .is_some_and(|r| r.members.iter().all(|m| m.id != a))
    });

    let again = wait(ann.client.open_identity(file, "correct horse")).unwrap();
    assert!(again.same());
    assert_eq!(wait(ann.client.use_identity(again)), Ok(Imported::Same));
    assert!(ann.online(key));
}
