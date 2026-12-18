//! A path between the app and a server that the test bends: it holds
//! each of the server's answers for a delay, so the round trip grows,
//! loses a share of the voice it passes, and can cut the link and refuse
//! new ones until it is mended.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::task::AbortHandle;
use tokio::time::Instant;

#[derive(Default)]
struct Bends {
    delay_ms: AtomicU64,
    /// One in this many datagrams to the app is lost; none at 0.
    lose_one_in: AtomicU64,
    cut: AtomicBool,
    links: Mutex<Vec<AbortHandle>>,
}

pub struct Path {
    pub addr: SocketAddr,
    bends: Arc<Bends>,
}

impl Path {
    /// A path to `server`, TCP and UDP on one port, as the server listens.
    pub fn to(server: SocketAddr) -> Path {
        let bends = Arc::new(Bends::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let shared = bends.clone();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async move {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = listener.local_addr().unwrap();
                let udp = UdpSocket::bind(addr).await.unwrap();
                tx.send(addr).unwrap();
                tokio::spawn(datagrams(udp, server, shared.clone()));
                loop {
                    let Ok((app, _)) = listener.accept().await else {
                        continue;
                    };
                    if shared.cut.load(Ordering::SeqCst) {
                        continue;
                    }
                    let Ok(up) = TcpStream::connect(server).await else {
                        continue;
                    };
                    let _ = app.set_nodelay(true);
                    let _ = up.set_nodelay(true);
                    let (app_read, app_write) = app.into_split();
                    let (up_read, mut up_write) = up.into_split();
                    let there = tokio::spawn(async move {
                        let mut app_read = app_read;
                        let _ = tokio::io::copy(&mut app_read, &mut up_write).await;
                    });
                    let back = tokio::spawn(held(up_read, app_write, shared.clone()));
                    let mut links = shared.links.lock().unwrap();
                    links.extend([there.abort_handle(), back.abort_handle()]);
                }
            });
        });
        Path {
            addr: rx.recv().unwrap(),
            bends,
        }
    }

    /// Each answer from now on comes `delay` late.
    pub fn delay(&self, delay: Duration) {
        (self.bends.delay_ms).store(delay.as_millis() as u64, Ordering::SeqCst);
    }

    /// One in `n` voice datagrams to the app is lost from now on; none
    /// at 0.
    pub fn lose_one_in(&self, n: u64) {
        self.bends.lose_one_in.store(n, Ordering::SeqCst);
    }

    /// Drops every link and refuses new ones.
    pub fn cut(&self) {
        self.bends.cut.store(true, Ordering::SeqCst);
        for link in self.bends.links.lock().unwrap().drain(..) {
            link.abort();
        }
    }

    pub fn mend(&self) {
        self.bends.cut.store(false, Ordering::SeqCst);
    }
}

/// The server's bytes to the app, each read sent once its delay passed.
async fn held(
    mut from: tokio::net::tcp::OwnedReadHalf,
    mut to: tokio::net::tcp::OwnedWriteHalf,
    bends: Arc<Bends>,
) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    let writer = tokio::spawn(async move {
        while let Some((due, bytes)) = rx.recv().await {
            tokio::time::sleep_until(due).await;
            if to.write_all(&bytes).await.is_err() {
                return;
            }
        }
    });
    let mut buf = vec![0; 64 * 1024];
    while let Ok(n) = from.read(&mut buf).await {
        if n == 0 {
            break;
        }
        let delay = Duration::from_millis(bends.delay_ms.load(Ordering::SeqCst));
        if tx
            .send((Instant::now() + delay, buf[..n].to_vec()))
            .is_err()
        {
            break;
        }
    }
    drop(tx);
    let _ = writer.await;
}

/// Voice both ways, as it comes, while the path is not cut.
async fn datagrams(app_side: UdpSocket, server: SocketAddr, bends: Arc<Bends>) {
    let up = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut app = None;
    let mut passed = 0u64;
    let (mut a, mut b) = (vec![0; 2048], vec![0; 2048]);
    loop {
        tokio::select! {
            got = app_side.recv_from(&mut a) => {
                let Ok((n, from)) = got else { continue };
                app = Some(from);
                if !bends.cut.load(Ordering::SeqCst) {
                    let _ = up.send_to(&a[..n], server).await;
                }
            }
            got = up.recv(&mut b) => {
                let Ok(n) = got else { continue };
                passed += 1;
                let one_in = bends.lose_one_in.load(Ordering::SeqCst);
                if one_in > 0 && passed.is_multiple_of(one_in) {
                    continue;
                }
                if let (Some(to), false) = (app, bends.cut.load(Ordering::SeqCst)) {
                    let _ = app_side.send_to(&b[..n], to).await;
                }
            }
        }
    }
}
