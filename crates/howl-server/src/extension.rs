//! One task per extension link. It reads the extension's actions at a
//! session's pace and passes on what the hub tells it. It reads no
//! `ClientMsg`, so no extension can reach a member's or an admin's request.

use std::net::IpAddr;

use howl_proto::{
    CloseReason, ExtAct, ExtEvent, Hash, IDLE_TIMEOUT, Link, LinkError, MOVE_BURST, MOVE_WINDOW,
    RATE_BURST, RATE_WINDOW, Token, UserId, Wants, valid_mentions, valid_name, valid_say,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until, timeout};

use crate::hub::{Act, Ending, ExtLogin, OUTBOX, Outbox, ToHub};
use crate::pace::Window;
use crate::{HandshakePermit, WRITE_TIMEOUT};

/// What `Open::Extension` gives.
pub struct Opened {
    pub name: String,
    pub avatar: Option<Hash>,
    pub link: Option<Token>,
    pub wants: Wants,
}

/// Serves the link of the extension `id` until it ends, and says how, as
/// `conn::serve` does for a session.
pub async fn serve<S: AsyncRead + AsyncWrite + Unpin>(
    mut link: Link<S>,
    (id, ip, conn): (UserId, IpAddr, u64),
    opened: Opened,
    hub: mpsc::Sender<ToHub>,
    mut handshake: Option<HandshakePermit>,
) -> Ending {
    let Opened {
        name,
        avatar,
        link: token,
        wants,
    } = opened;
    if !valid_name(&name) {
        return closed(&mut link, CloseReason::BadName).await;
    }
    if !valid_name(&wants.version) {
        return closed(&mut link, CloseReason::BadMessage).await;
    }
    let (tx, mut rx) = mpsc::channel(OUTBOX);
    let (close, mut closing) = oneshot::channel();
    let (saved, unsaved) = oneshot::channel();
    // As a session's: the Welcome waits until the disk keeps the
    // extension.
    let mut unsaved = Some(unsaved);
    let login = ExtLogin {
        id,
        name,
        avatar,
        link: token,
        wants,
        ip,
        conn,
        rev: link.rev(),
        out: Outbox { tx, close },
        saved,
    };
    if hub.send(ToHub::Extension(login)).await.is_err() {
        return Ending::Lost;
    }
    let mut idle = Instant::now() + IDLE_TIMEOUT;
    let mut reads = Window::new(RATE_BURST, RATE_WINDOW);
    // Each move goes to everyone online, as a member's does.
    let mut moves = Window::new(MOVE_BURST, MOVE_WINDOW);
    let mut held: Option<ExtAct> = None;
    loop {
        let now = Instant::now();
        let mut paused = reads.wait(1, now);
        if let Some(act) = held.take() {
            let wait = match act {
                ExtAct::Move { .. } => moves.wait(1, now),
                _ => None,
            };
            if unsaved.is_some() {
                held = Some(act);
            } else if let Some(at) = wait {
                paused = Some(at);
                held = Some(act);
            } else {
                if matches!(act, ExtAct::Move { .. }) {
                    moves.spend(1, now);
                }
                let act = Act::Ext(act);
                if hub.send(ToHub::Act { id, conn, act }).await.is_err() {
                    break Ending::Lost;
                }
            }
        }
        tokio::select! {
            biased;
            reason = &mut closing => {
                let Ok(reason) = reason else { break Ending::Lost };
                break closed(&mut link, reason).await;
            }
            heard = async { unsaved.as_mut().unwrap().await }, if unsaved.is_some() => {
                if heard.is_err() {
                    break Ending::Lost;
                }
                unsaved = None;
                drop(handshake.take());
            }
            Some(event) = rx.recv(), if unsaved.is_none() => {
                if !matches!(timeout(WRITE_TIMEOUT, link.send(&event)).await, Ok(Ok(()))) {
                    break Ending::Lost;
                }
            }
            act = link.recv::<ExtAct>(), if held.is_none() && paused.is_none() => {
                let now = Instant::now();
                reads.spend(1, now);
                idle = now + IDLE_TIMEOUT;
                match act {
                    Ok(ExtAct::Say { text, mentions, .. })
                        if !valid_say(&text, false, None) || !valid_mentions(&text, &mentions) =>
                    {
                        break closed(&mut link, CloseReason::BadMessage).await;
                    }
                    Ok(act) => held = Some(act),
                    // A later revision's action: it costs a read and nothing
                    // more.
                    Err(LinkError::Unknown(e)) => eprintln!("dropped an action from {id}: {e}"),
                    Err(LinkError::Decode(_)) => {
                        break closed(&mut link, CloseReason::BadMessage).await;
                    }
                    Err(_) => break Ending::Lost,
                }
            }
            () = sleep_until(paused.unwrap_or(idle)), if paused.is_some() => {}
            () = sleep_until(idle) => break Ending::Lost,
        }
    }
}

/// Tells the extension why its link closes, and ends it.
pub async fn closed<S: AsyncRead + AsyncWrite + Unpin>(
    link: &mut Link<S>,
    reason: CloseReason,
) -> Ending {
    let _ = timeout(WRITE_TIMEOUT, link.send(&ExtEvent::Closed(reason))).await;
    Ending::Closed(reason)
}
