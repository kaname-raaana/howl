//! The pictures of shares that wait for one link.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use howl_proto::ShareId;
use tokio::sync::Notify;

/// The JPEG of a share's newest still, which the server keeps and each
/// waiting link holds.
pub type Jpeg = Arc<[u8]>;

/// What the hub puts for one link apart from its `OUTBOX`, whose places
/// count messages: a few of these large ones would hold a slow link back
/// while its places fill, and drop it. Here only the newest still of a
/// share waits, so a link that falls behind misses some and stays.
#[derive(Clone, Default)]
pub struct Stills(Arc<Waiting>);

#[derive(Default)]
struct Waiting {
    /// Oldest share first.
    stills: Mutex<VecDeque<(ShareId, Option<Jpeg>)>>,
    came: Notify,
}

impl Stills {
    fn waiting(&self) -> MutexGuard<'_, VecDeque<(ShareId, Option<Jpeg>)>> {
        self.0.stills.lock().unwrap()
    }

    /// `jpeg` waits in place of an older one of `share`; `None` takes away
    /// what the link has.
    pub fn put(&self, share: ShareId, jpeg: Option<Jpeg>) {
        let mut stills = self.waiting();
        match stills.iter_mut().find(|(s, _)| *s == share) {
            Some((_, old)) => *old = jpeg,
            None => stills.push_back((share, jpeg)),
        }
        self.0.came.notify_one();
    }

    /// The share ended.
    pub fn forget(&self, share: ShareId) {
        self.waiting().retain(|(s, _)| *s != share);
    }

    /// The link's user left the channel of every share here.
    pub fn clear(&self) {
        self.waiting().clear();
    }

    /// Once one waits.
    pub async fn ready(&self) {
        while self.waiting().is_empty() {
            self.0.came.notified().await;
        }
    }

    /// The oldest one, if the link has sent all else, as `idle` tells: what
    /// the hub queued before a still, such as the share's start, goes
    /// before it. The lock holds the hub's next still back meanwhile, so
    /// `idle` counts all that came before those here.
    pub fn take(&self, idle: impl FnOnce() -> bool) -> Option<(ShareId, Option<Jpeg>)> {
        let mut stills = self.waiting();
        idle().then(|| stills.pop_front())?
    }
}
