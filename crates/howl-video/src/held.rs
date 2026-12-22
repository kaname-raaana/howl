//! A phone's screen, captured once from the share's start to its end,
//! across the encoders that come and go as watchers do. Apple does not say
//! that a second stream may start on one pick of the user's, so a share
//! never asks for one: the picture and the sound both come from this one.
//! Built for a Mac's tests as well, where the same calls run.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::CVPixelBuffer;
use objc2_foundation::NSError;
use objc2_screen_capture_kit::{
    SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType,
};

use crate::encode::Layers;
use crate::screen::{Found, answer, filter_of, refused, size_of};
use crate::size::fit;
use crate::sound::{Ear, listen};
use crate::{Codec, Error, Source, lock};

/// How long an encoder waits for the capture to start: the old one's stop
/// and the new one's start each take the system 5 s at most.
const START: Duration = Duration::from_secs(10);

/// SCStreamErrorFailedToStartAudioCapture.
const NO_SOUND: i32 = -3818;

type Stopped = Box<dyn FnOnce(Error) + Send>;

enum Phase {
    Starting,
    /// The stream, held for its drop, which stops it.
    Running(#[allow(dead_code)] Stream),
    Ended(Error),
}

/// The capture that the share holds.
struct Shot {
    source: Source,
    /// Each capture's own, as a stream may tell of itself after the next
    /// one took its place.
    number: u64,
    size: (u32, u32),
    phase: Phase,
    /// Told once if the capture ends by itself.
    stopped: Option<Stopped>,
    /// The newest picture, for an encoder that comes while the screen is
    /// still and gives no next one.
    last: Option<Shown>,
    /// The running encoder's.
    layers: Weak<Layers>,
    /// The running hearing's.
    ear: Weak<Mutex<Ear>>,
}

struct Shown(CFRetained<CVPixelBuffer>, CMTime);
// SAFETY: a captured picture is not changed once it came, and any thread
// may release it.
unsafe impl Send for Shown {}

static SHOT: Mutex<Option<Shot>> = Mutex::new(None);
/// Each change of the shot's phase, for an encoder that waits for it.
static CHANGED: Condvar = Condvar::new();

/// Runs `job` after those before it, on the one thread that starts and
/// stops streams: the system takes its time for each, and an old stream
/// stops before the next one starts.
fn in_turn(job: impl FnOnce() + Send + 'static) {
    static JOBS: OnceLock<Sender<Box<dyn FnOnce() + Send>>> = OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (jobs, rx) = channel::<Box<dyn FnOnce() + Send>>();
        thread::spawn(move || rx.into_iter().for_each(|job| job()));
        jobs
    });
    let _ = jobs.send(Box::new(job));
}

fn is_held(number: u64) -> bool {
    lock(&SHOT).as_ref().is_some_and(|s| s.number == number)
}

/// Captures the screen that `goal` names until it names another source or
/// none. See the crate's `hold`.
pub fn hold(goal: Option<&Source>, stopped: impl FnOnce(Error) + Send + 'static) {
    static NUMBERS: AtomicU64 = AtomicU64::new(0);

    let want = goal.filter(|s| matches!(s, Source::Screen(_)));
    let mut shot = lock(&SHOT);
    if let Some(s) = shot.as_mut().filter(|s| Some(&s.source) == want) {
        if let Phase::Ended(e) = s.phase {
            drop(shot);
            stopped(e);
        } else {
            s.stopped = Some(Box::new(stopped));
        }
        return;
    }
    let old = shot.take();
    CHANGED.notify_all();
    let Some(source) = want else {
        drop(shot);
        if old.is_some() {
            in_turn(move || drop(old));
        }
        return;
    };
    let number = NUMBERS.fetch_add(1, Ordering::Relaxed);
    *shot = Some(Shot {
        source: source.clone(),
        number,
        size: (0, 0),
        phase: Phase::Starting,
        stopped: Some(Box::new(stopped)),
        last: None,
        layers: Weak::new(),
        ear: Weak::new(),
    });
    drop(shot);
    let source = source.clone();
    in_turn(move || {
        drop(old);
        // The share may have ended while the old stream stopped.
        if !is_held(number) {
            return;
        }
        let started = filter_of(&source).and_then(|filter| Stream::start(&filter, number));
        let mut shot = lock(&SHOT);
        let Some(s) = shot.as_mut().filter(|s| s.number == number) else {
            // The share ended meanwhile; the stream goes outside the lock,
            // as its last picture may wait for it.
            drop(shot);
            return drop(started);
        };
        match started {
            // It may have ended by itself already.
            Ok(_) if matches!(s.phase, Phase::Ended(_)) => {}
            Ok((stream, size)) => {
                (s.phase, s.size) = (Phase::Running(stream), size);
                CHANGED.notify_all();
            }
            Err(e) => {
                drop(shot);
                ended(number, e);
            }
        }
    });
}

/// The capture `number` ended by itself, or did not start.
fn ended(number: u64, error: Error) {
    let mut shot = lock(&SHOT);
    let Some(s) = shot.as_mut().filter(|s| s.number == number) else {
        return;
    };
    if matches!(s.phase, Phase::Ended(_)) {
        return;
    }
    let old = std::mem::replace(&mut s.phase, Phase::Ended(error));
    let (stopped, layers) = (s.stopped.take(), s.layers.upgrade());
    CHANGED.notify_all();
    drop(shot);
    // Not on the stream's own thread, which its stop may wait for.
    in_turn(move || drop(old));
    if let Some(layers) = layers {
        layers.fail(error);
    }
    if let Some(stopped) = stopped {
        stopped(error);
    }
}

/// The layers that `make` makes for the captured size get the pictures of
/// `source` from now on, the newest one at once, until they are dropped.
/// Waits for the capture to start.
pub(crate) fn show(
    source: &Source,
    make: impl FnOnce((u32, u32)) -> Result<Arc<Layers>, Error>,
) -> Result<Arc<Layers>, Error> {
    let waits = |shot: &mut Option<Shot>| {
        (shot.as_ref()).is_some_and(|s| s.source == *source && matches!(s.phase, Phase::Starting))
    };
    let (shot, _) = CHANGED
        .wait_timeout_while(lock(&SHOT), START, waits)
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let size = match shot.as_ref().filter(|s| s.source == *source) {
        Some(s) => match s.phase {
            Phase::Running(_) => s.size,
            Phase::Ended(e) => return Err(e),
            Phase::Starting => return Err(Error::System(-1)),
        },
        None => return Err(Error::Stopped),
    };
    drop(shot);
    let layers = make(size)?;
    let mut shot = lock(&SHOT);
    let running = |s: &&mut Shot| s.source == *source && matches!(s.phase, Phase::Running(_));
    let s = shot.as_mut().filter(running).ok_or(Error::Stopped)?;
    s.layers = Arc::downgrade(&layers);
    // Under the lock, so that the next picture comes after it.
    if let Some(Shown(image, at)) = &s.last {
        layers.encode(image, *at);
    }
    Ok(layers)
}

/// Hands on the share's sound until dropped.
pub struct Hearing {
    /// Held for its drop.
    _ear: Arc<Mutex<Ear>>,
}

/// As `none::hear` says: all that the phone's apps play.
pub fn hear(source: &Source, out: impl FnMut(&[f32]) + Send + 'static) -> Result<Hearing, Error> {
    let ear = Arc::new(Mutex::new(Ear::new(out)));
    let mut shot = lock(&SHOT);
    let s = (shot.as_mut().filter(|s| s.source == *source)).ok_or(Error::Stopped)?;
    s.ear = Arc::downgrade(&ear);
    Ok(Hearing { _ear: ear })
}

define_class!(
    // SAFETY: NSObject has no subclassing rules, and the ivars do not
    // implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "HowlHeldTap"]
    #[ivars = u64]
    struct Tap;

    unsafe impl NSObjectProtocol for Tap {}

    unsafe impl SCStreamOutput for Tap {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            let mut shot = lock(&SHOT);
            let Some(s) = shot.as_mut().filter(|s| s.number == *self.ivars()) else {
                return;
            };
            if kind == SCStreamOutputType::Audio {
                let ear = s.ear.upgrade();
                drop(shot);
                if let Some(ear) = ear {
                    // SAFETY: an audio sample, alive for the call.
                    unsafe { listen(&mut lock(&ear), sample) };
                }
                return;
            }
            if kind != SCStreamOutputType::Screen {
                return;
            }
            // SAFETY: the sample is alive for the call.
            let (image, at) = unsafe { (sample.image_buffer(), sample.presentation_time_stamp()) };
            // A frame with no change carries no picture.
            let Some(image) = image else {
                return;
            };
            s.last = Some(Shown(image.clone(), at));
            let layers = s.layers.upgrade();
            drop(shot);
            if let Some(layers) = layers {
                layers.encode(&image, at);
            }
        }
    }

    unsafe impl SCStreamDelegate for Tap {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &SCStream, error: &NSError) {
            ended(*self.ivars(), refused(Some(error)));
        }
    }
);

struct Stream {
    stream: Retained<SCStream>,
    /// The stream does not retain its output.
    _tap: Retained<Tap>,
}

// SAFETY: a stream may be stopped from any thread.
unsafe impl Send for Stream {}

impl Stream {
    /// Captures what `filter` shows, and its sound, at the largest size
    /// any encoder takes, which each scales down from. A share whose
    /// sound the system refuses goes on without it.
    fn start(filter: &Found, number: u64) -> Result<(Self, (u32, u32)), Error> {
        match Self::run(filter, number, true) {
            Err(Error::System(NO_SOUND)) => Self::run(filter, number, false),
            started => started,
        }
    }

    fn run(filter: &Found, number: u64, sound: bool) -> Result<(Self, (u32, u32)), Error> {
        let (width, height) = size_of(&filter.0);
        // H.264 takes the least of every codec.
        let size = fit(f64::from(width), f64::from(height), None, Codec::H264);
        // SAFETY: each object is alive and used as ScreenCaptureKit says.
        unsafe {
            let config = SCStreamConfiguration::new();
            config.setWidth(size.0 as usize);
            config.setHeight(size.1 as usize);
            if sound {
                crate::sound::ask(&config);
            }
            let tap = Tap::alloc().set_ivars(number);
            let tap: Retained<Tap> = msg_send![super(tap), init];
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter.0,
                &config,
                Some(ProtocolObject::from_ref(&*tap)),
            );
            for kind in [SCStreamOutputType::Screen, SCStreamOutputType::Audio] {
                stream
                    .addStreamOutput_type_sampleHandlerQueue_error(
                        ProtocolObject::from_ref(&*tap),
                        kind,
                        None,
                    )
                    .map_err(|e| Error::System(e.code() as i32))?;
            }
            // Made first, so that its drop stops a start with no answer in
            // time, which the system may still carry out.
            let this = Self { stream, _tap: tap };
            answer(|done| {
                this.stream.startCaptureWithCompletionHandler(Some(done));
            })??;
            Ok((this, size))
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the stream is alive.
        let _ = answer(|done| unsafe { self.stream.stopCaptureWithCompletionHandler(Some(done)) });
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    use super::*;
    use crate::encode::Compressor;
    use crate::{Layout, sources};

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn number() -> Option<u64> {
        lock(&SHOT).as_ref().map(|s| s.number)
    }

    /// Encoders come and go over one capture, which each gets a keyframe
    /// from at once, though the screen may be still, and the sound comes
    /// from it too. It ends with the share alone.
    #[test]
    fn encoders_come_and_go_over_one_capture() {
        let screen = (sources()
            .expect("this process may record the screen")
            .into_iter())
        .map(|s| s.source)
        .find(|s| matches!(s, Source::Screen(_)))
        .expect("a display");
        let layout = Layout {
            fps: 60,
            bitrate: None,
            boxes: vec![Some((1280, 720))],
        };
        hold(Some(&screen), |e| panic!("the capture ended: {e}"));
        let first = number();
        for run in 0..3 {
            let keys = Arc::new(AtomicUsize::new(0));
            let into = keys.clone();
            let layers = show(&screen, |size| {
                Compressor::layers(size, Codec::H264, &layout, move |f| {
                    if f.is_ok_and(|f| f.frame.keyframe) {
                        into.fetch_add(1, Ordering::Relaxed);
                    }
                })
            })
            .unwrap();
            until("a keyframe", || keys.load(Ordering::Relaxed) > 0);
            layers.close();
            drop(layers);
            hold(Some(&screen), |e| panic!("the capture ended: {e}"));
            assert_eq!(number(), first, "run {run}");
        }
        let heard = Arc::new(AtomicUsize::new(0));
        let into = heard.clone();
        let hearing = hear(&screen, move |pcm| {
            into.fetch_add(pcm.len(), Ordering::Relaxed);
        })
        .unwrap();
        until("the sound", || heard.load(Ordering::Relaxed) > 0);
        hold(None, |_| {});
        assert!(matches!(
            show(&screen, |_| unreachable!()),
            Err(Error::Stopped)
        ));
        drop(hearing);
        assert!(hear(&screen, |_| {}).is_err());
        // A share that ends as it starts leaves no stream behind.
        hold(Some(&screen), |e| panic!("the capture ended: {e}"));
        hold(None, |_| {});
        let (done, all) = channel();
        in_turn(move || done.send(()).unwrap());
        all.recv_timeout(START).unwrap();
        assert!(lock(&SHOT).is_none());
    }
}
