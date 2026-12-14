//! A fresh native process per enhanced scan. The executable, Caffe models
//! and notices are embedded at build time. Only pixels cross the pipes.
use image::GrayImage;
use lovelypic_core::qr::{WeChatCode, WeChatDecoder, MAX_HITS, MAX_SIDE};
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const WORKER: &str = "wechat-qr.exe";
const MAX_BYTES: usize = 8192;

macro_rules! embedded {
    ($($file:literal),*) => {
        &[$(($file, include_bytes!(concat!(env!("WECHAT_QR_DIR"), "/", $file)).as_slice())),*]
    };
}

const FILES: &[(&str, &[u8])] = embedded!(
    "wechat-qr.exe",
    "detect.prototxt",
    "detect.caffemodel",
    "sr.prototxt",
    "sr.caffemodel",
    "NOTICE.txt"
);

/// Start lazily so that flat images, quick scans and bit-plane scans don't
/// touch disk or incur native startup time.
pub(crate) struct Engine<'a> {
    worker: Option<Worker>,
    cancelled: &'a (dyn Fn() -> bool + Sync),
}

impl<'a> Engine<'a> {
    pub(crate) fn new(cancelled: &'a (dyn Fn() -> bool + Sync)) -> Self {
        Self {
            worker: None,
            cancelled,
        }
    }
}

impl WeChatDecoder for Engine<'_> {
    fn detect(&mut self, image: &GrayImage, fine: bool) -> Result<Vec<WeChatCode>, String> {
        if self.worker.is_none() {
            self.worker = Some(Worker::start().map_err(|e| e.to_string())?);
        }
        let result = self
            .worker
            .as_mut()
            .unwrap()
            .detect(image, fine, self.cancelled);
        if result.is_err() {
            self.worker = None;
        }
        result.map_err(|e| e.to_string())
    }
}

struct Worker {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    _dir: tempfile::TempDir,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    fn start() -> io::Result<Self> {
        let dir = tempfile::Builder::new().prefix("LovelyPic-QR-").tempdir()?;
        for (name, bytes) in FILES {
            let mut file = std::fs::File::create_new(dir.path().join(name))?;
            file.write_all(bytes)?;
        }
        // Relative model paths in the child also support non-ASCII profiles.
        let mut child = Command::new(dir.path().join(WORKER))
            .current_dir(dir.path())
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self {
            input: child.stdin.take().expect("piped child stdin"),
            output: child.stdout.take().expect("piped child stdout"),
            child,
            _dir: dir,
        })
    }

    fn detect(
        &mut self,
        image: &GrayImage,
        fine: bool,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> io::Result<Vec<WeChatCode>> {
        let (width, height) = image.dimensions();
        if ![width, height].iter().all(|d| (21..=MAX_SIDE).contains(d)) {
            return Err(io::Error::other("Invalid QR image dimensions"));
        }
        let Self {
            child,
            input,
            output,
            ..
        } = self;
        // A native call may stall either end of a pipe. Killing only this
        // worker releases blocked reads/writes and leaves quircs available.
        std::thread::scope(|scope| {
            let (done, signal) = mpsc::channel::<()>();
            scope.spawn(move || {
                let start = Instant::now();
                while matches!(
                    signal.recv_timeout(Duration::from_millis(80)),
                    Err(RecvTimeoutError::Timeout)
                ) {
                    if cancelled() || start.elapsed() >= Duration::from_secs(15) {
                        let _ = child.kill();
                        break;
                    }
                }
            });
            for n in [width, height, u32::from(fine)] {
                input.write_all(&n.to_le_bytes())?;
            }
            input.write_all(image.as_raw())?;
            input.flush()?;
            let reply = read_reply(output);
            drop(done);
            reply
        })
    }
}

fn read_reply(mut pipe: impl Read) -> io::Result<Vec<WeChatCode>> {
    let mut word = [0u8; 4];
    pipe.read_exact(&mut word)?;
    let count = u32::from_le_bytes(word) as usize;
    if count > MAX_HITS {
        return Err(io::Error::other("Too many WeChat results"));
    }
    let mut hits = Vec::with_capacity(count);
    for _ in 0..count {
        pipe.read_exact(&mut word)?;
        let len = u32::from_le_bytes(word) as usize;
        if len > MAX_BYTES {
            return Err(io::Error::other("Oversize WeChat result"));
        }
        let mut corners = [(0., 0.); 4];
        for (x, y) in &mut corners {
            pipe.read_exact(&mut word)?;
            *x = f32::from_le_bytes(word);
            pipe.read_exact(&mut word)?;
            *y = f32::from_le_bytes(word);
        }
        let mut bytes = vec![0; len];
        pipe.read_exact(&mut bytes)?;
        hits.push(WeChatCode { bytes, corners });
    }
    Ok(hits)
}

#[cfg(test)]
mod tests;
