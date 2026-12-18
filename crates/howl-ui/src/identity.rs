//! 导出身份 and 导入身份 in 身份: this user carried to another device in a
//! file sealed with a passphrase. A server lets one device of a user in at
//! a time, so the words say what an import does to the other device.

use std::sync::Arc;

use howl_client::Imported;
use nsh_core::picker::{FilePickRequest, PickedStatus};
use nsh_core::prelude::*;

use crate::live::{Kept, Live, Shell, core};
use crate::scene::{Answer, Confirm};
use crate::strings;
use crate::task::outlive;
use crate::transfer::{Outcome, Problem, Transfer, import_confirm, passphrase_problem};

/// The largest file the picker reads: an identity file is about a
/// hundred bytes, so anything larger is no identity file.
const MOST_BYTES: u64 = 4096;

impl Live {
    /// 导出身份…: the form that takes the passphrase.
    pub fn start_export(self) {
        self.transfer.set(Transfer::Export { problem: None });
    }

    /// 取消: the form closes, and nothing was written.
    pub fn cancel_transfer(self) {
        self.transfer.set(Transfer::Idle);
    }

    /// 导出: seals this user's key with `first` once `second` repeats it,
    /// and lets the user keep the file where they choose
    /// (`Shell::keep_file`). The file Howl wrote for that goes after.
    pub fn export_identity(self, shell: impl Shell, first: &str, second: &str) {
        if let Some(problem) = passphrase_problem(first, second) {
            let problem = Some(problem);
            return self.transfer.set(Transfer::Export { problem });
        }
        let Some((sealing, dir)) = core(|c| (c.export_identity(first), c.handed_dir().to_owned()))
        else {
            return;
        };
        self.transfer.set(Transfer::Working);
        outlive(async move {
            let ended = match sealing.await {
                Ok(file) => {
                    let path = dir.join(strings::IDENTITY_FILE_NAME.get());
                    let written = std::fs::create_dir_all(&dir)
                        .and_then(|()| std::fs::write(&path, file))
                        .is_ok();
                    let kept = match written {
                        true => shell.keep_file(path.clone()).await,
                        false => Kept::Failed,
                    };
                    let _ = std::fs::remove_file(&path);
                    match kept {
                        Kept::Kept => Transfer::Ended(Outcome::Exported),
                        Kept::Cancelled => Transfer::Idle,
                        Kept::Failed => Transfer::Ended(Outcome::Failed(Problem::NotSaved)),
                    }
                }
                Err(e) => Transfer::Export {
                    problem: Some(e.into()),
                },
            };
            self.transfer.set(ended);
        });
    }

    /// 导入身份…: the system's picker for the file, then the form for its
    /// passphrase. A cancelled pick changes nothing.
    pub fn pick_identity(self) {
        let picking = pick_files(FilePickRequest::new(false, 1).max_size(MOST_BYTES));
        outlive(async move {
            let Some(file) = picking.await.into_iter().next() else {
                return;
            };
            let problem = (file.status != PickedStatus::Read).then_some(Problem::NotIdentity);
            let file = Arc::new(file.data.bytes().to_vec());
            self.transfer.set(Transfer::Import { file, problem });
        });
    }

    /// 导入: opens the picked file with `passphrase`. A file of the
    /// identity in use ends there; any other replaces this device's
    /// identity once the user confirmed `import_confirm`, which `ask`
    /// shows. A wrong passphrase keeps the file for another try.
    pub fn import_identity<F>(self, passphrase: &str, ask: impl FnOnce(Confirm) -> F + 'static)
    where
        F: Future<Output = Answer> + 'static,
    {
        let Transfer::Import { file, .. } = self.transfer.get_untracked() else {
            return;
        };
        let Some(opening) = core(|c| c.open_identity(file.to_vec(), passphrase)) else {
            return;
        };
        self.transfer.set(Transfer::Working);
        outlive(async move {
            let opened = match opening.await {
                Ok(opened) if opened.same() => {
                    return self.transfer.set(Transfer::Ended(Outcome::Same));
                }
                Ok(opened) => opened,
                Err(e) => {
                    let problem = Some(e.into());
                    return self.transfer.set(Transfer::Import { file, problem });
                }
            };
            if ask(import_confirm()).await != Answer::Action {
                return self.transfer.set(Transfer::Idle);
            }
            let Some(using) = core(|c| c.use_identity(opened)) else {
                return;
            };
            let outcome = match using.await {
                Ok(Imported::Replaced) => Outcome::Imported,
                Ok(Imported::Same) => Outcome::Same,
                Err(e) => Outcome::Failed(e.into()),
            };
            self.transfer.set(Transfer::Ended(outcome));
        });
    }
}
