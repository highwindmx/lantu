//! Share one video sample between the two floating panels. mpv owns
//! the reply until the next wait_event. No frame or path is written to disk.
use crate::mpv::{Event, Handle, Mpv};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    ffi::{CStr, c_char},
    ptr::null,
    sync::mpsc,
    time::{Duration, Instant},
};

#[repr(C)]
struct Node {
    value: Data,
    format: i32,
}
#[repr(C)]
union Data {
    number: i64,
    bytes: *const Bytes,
    map: *const Map,
    text: *const c_char,
}
#[repr(C)]
struct Map {
    count: i32,
    values: *const Node,
    keys: *const *const c_char,
}
#[repr(C)]
struct Bytes {
    data: *const u8,
    len: usize,
}

struct Frame<'a> {
    width: usize,
    height: usize,
    stride: usize,
    pixels: &'a [u8],
    red: usize,
}
impl Frame<'_> {
    fn read(e: &Event) -> Option<Frame<'_>> {
        if e.id != 5 || e.error < 0 {
            return None;
        }
        // MPV_EVENT_COMMAND_REPLY contains an mpv_event_command whose first field
        // is the result node. Only accept the documented 8-bit packed formats.
        unsafe {
            let node = e.data.cast::<Node>().as_ref()?;
            if node.format != 8 {
                return None;
            }
            let map = node.value.map.as_ref()?;
            let field = |key: &str, format| {
                for i in 0..map.count as usize {
                    let name = CStr::from_ptr(*map.keys.add(i));
                    let n = &*map.values.add(i);
                    if name.to_bytes() == key.as_bytes() && n.format == format {
                        return Some(n);
                    }
                }
                None
            };
            let number = |k| usize::try_from(field(k, 4)?.value.number).ok();
            let width = number("w")?;
            let height = number("h")?;
            let stride = number("stride")?;
            let bytes = field("data", 9)?.value.bytes.as_ref()?;
            let red = match CStr::from_ptr(field("format", 1)?.value.text).to_bytes() {
                b"bgr0" | b"bgra" => 2,
                b"rgb0" | b"rgba" => 0,
                _ => return None,
            };
            if width == 0
                || height == 0
                || width.checked_mul(4)? > stride
                || height.checked_mul(stride)? > bytes.len
                || bytes.data.is_null()
            {
                return None;
            }
            Some(Frame {
                width,
                height,
                stride,
                red,
                pixels: std::slice::from_raw_parts(bytes.data, bytes.len),
            })
        }
    }
    fn sample(&self, [left, top, w, h]: [i32; 4], [x0, y0, width, height]: Rect) -> String {
        // 32 x 40 cells, each averaged from a 4 x 4 subgrid. Preserve letterboxing.
        let mut rgb = Vec::with_capacity(32 * 40 * 3);
        let coord = |i: i32, n: i32, len: i32, start: i32, extent: i32, pixels: usize| {
            let x = (i as f64 + 0.5) * len as f64 / n as f64 - start as f64;
            let t = x / extent as f64;
            (0.0..1.0)
                .contains(&t)
                .then_some((t * pixels as f64) as usize)
        };
        for row in 0..40 {
            for col in 0..32 {
                let mut sum = [0u16; 3];
                for j in 0..4 {
                    let Some(y) = coord(row * 4 + j, 160, height, top - y0, h, self.height) else {
                        continue;
                    };
                    for i in 0..4 {
                        let Some(x) = coord(col * 4 + i, 128, width, left - x0, w, self.width)
                        else {
                            continue;
                        };
                        let p = &self.pixels[y * self.stride + x * 4..];
                        for (s, k) in sum.iter_mut().zip([self.red, 1, 2 - self.red]) {
                            *s += p[k] as u16
                        }
                    }
                }
                rgb.extend(sum.map(|v| (v / 16) as u8));
            }
        }
        STANDARD.encode(rgb)
    }
}

pub type Rect = [i32; 4];
pub type Regions = [Option<Rect>; 2];
pub type Samples = [Option<String>; 2];

fn capture(m: &Mpv, revision: u64) -> bool {
    let args = [c"screenshot-raw".as_ptr(), c"video".as_ptr(), null()];
    unsafe {
        type Command = unsafe extern "C" fn(Handle, u64, *const *const c_char) -> i32;
        m.symbol::<Command>(c"mpv_command_async")
            .is_ok_and(|command| command(m.handle, revision, args.as_ptr()) >= 0)
    }
}

// Even an asynchronous screenshot waits for the VO and renders a full HDR
// frame to SDR. Keep that work off the presentation clock. This silent reader
// sees the original video, before VSR/RTX HDR, and has no display or audio device.
struct Reader {
    tx: mpsc::SyncSender<(f64, f64)>,
    rx: mpsc::Receiver<(f64, Vec<u8>)>,
}

// Scale tolerances in wall time, independently of the media clock. Allow
// one 120 ms UI tick for the response and half an 8 Hz sample for rounding.
fn sample_target(pts: f64, speed: f64) -> f64 {
    pts + 0.12 * speed + 0.0625
}
fn near_playhead(pos: f64, pts: f64, speed: f64) -> bool {
    (pos - pts).abs() <= 0.35 * speed + 0.125
}

impl Reader {
    fn start(path: String, hw: bool) -> Self {
        let (tx, requests) = mpsc::sync_channel(1);
        let (frames, rx) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("panel-colors".into())
            .spawn(move || {
                let _ = Self::run(&path, hw, requests, frames);
            });
        Self { tx, rx }
    }
    fn sample(&self, pts: f64, speed: f64) -> Option<Vec<u8>> {
        // Both queues hold at most one item. Never wait on the playback thread.
        let result = self.rx.try_recv();
        let _ = self.tx.try_send((sample_target(pts, speed), speed));
        let (pos, pixels) = result.ok()?;
        near_playhead(pos, pts, speed).then_some(pixels)
    }
    fn run(
        path: &str,
        hw: bool,
        requests: mpsc::Receiver<(f64, f64)>,
        frames: mpsc::SyncSender<(f64, Vec<u8>)>,
    ) -> anyhow::Result<()> {
        use windows_sys::Win32::System::Threading::*;
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        let exe = std::env::current_exe()?;
        let m = Mpv::new(exe.parent().unwrap())?;
        for (k, v) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("access-references", "no"),
            ("autoload-files", "no"),
            ("audio", "no"),
            ("sub", "no"),
            ("vo", "null"),
            ("hwdec", if hw { "d3d11va-copy" } else { "no" }),
            ("vd-lavc-threads", "2"),
            ("vd-lavc-skipframe", "nonref"),
            ("demuxer-max-bytes", "4MiB"),
            ("demuxer-readahead-secs", "0.5"),
            (
                "vf",
                "lavfi=[fps=8,scale=160:90:flags=fast_bilinear,setsar=1]",
            ),
            ("keep-open", "yes"),
        ] {
            m.option(k, v)?;
        }
        m.init()?;
        let mut rate = 0.;
        let mut ready = false;
        while let Ok((pts, speed)) = requests.recv() {
            if speed != rate {
                m.set("speed", &speed.to_string())?;
            }
            if rate == 0. {
                m.command(&["loadfile", path, "replace", "0", &format!("start={pts:.3}")])?;
            }
            rate = speed;
            loop {
                match m.wait(0.).id {
                    0 => break,
                    7 => return Ok(()),
                    21 => ready = true,
                    _ => (),
                }
            }
            if !ready {
                continue;
            }
            let Ok(pos) = m.get("time-pos").parse::<f64>() else {
                continue;
            };
            if !near_playhead(pos, pts, speed) {
                m.command(&["seek", &pts.to_string(), "absolute+exact"])?;
                m.set("pause", "no")?;
                ready = false;
                continue;
            }
            if capture(&m, 0) {
                let start = Instant::now();
                while start.elapsed() < Duration::from_millis(250) {
                    let e = m.wait(0.02);
                    if e.id == 5 {
                        if let Some(f) = Frame::read(e)
                            && f.width == 160
                            && f.height == 90
                            && f.red == 2
                        {
                            let mut pixels = Vec::with_capacity(160 * 90 * 4);
                            for row in f.pixels.chunks_exact(f.stride) {
                                pixels.extend_from_slice(&row[..640]);
                            }
                            let _ = frames.try_send((pos, pixels));
                        }
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Backdrop {
    regions: Regions,
    revision: u64,
    busy: bool,
    next: Option<Instant>,
    last: String,
    reader: Option<Reader>,
}
impl Backdrop {
    // Resizing the player can move the letterbox even when the card stays put.
    pub fn viewport_changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.last.clear();
    }
    pub fn resize(&mut self, regions: Regions) {
        if self.regions != regions {
            self.regions = regions;
            self.viewport_changed();
            if regions == [None; 2] {
                self.reader = None;
                crate::vfg::backdrop(&mut []);
            }
        }
    }
    pub fn reset(&mut self) {
        self.reader = None;
        crate::vfg::backdrop(&mut []);
        self.viewport_changed();
        self.next = None;
    }
    pub fn request(
        &mut self,
        m: &Mpv,
        pts: &str,
        playing: bool,
        native: bool,
        speed: &str,
    ) -> Option<Samples> {
        if self.regions == [None; 2] {
            return None;
        }
        if (!playing || native) && self.reader.take().is_some() {
            self.last.clear();
        }
        if self.busy
            || pts.is_empty()
            || self.last == pts
            || self.next.is_some_and(|t| Instant::now() < t)
        {
            return None;
        }
        let (pixels, red) = if playing && native {
            let mut pixels = vec![0; 160 * 90 * 4];
            if !crate::vfg::backdrop(&mut pixels) {
                return None;
            }
            (pixels, 0)
        } else if playing && crate::player::native_hdr(&m.get("video-out-params/gamma")) {
            let reader = self.reader.get_or_insert_with(|| {
                Reader::start(m.get("path"), m.get("hwdec-current") != "no")
            });
            (reader.sample(pts.parse().ok()?, speed.parse().ok()?)?, 2)
        } else {
            // Paused frames can be sampled exactly without impacting playback.
            self.reader = None;
            self.busy = capture(m, self.revision);
            self.next = Some(Instant::now() + Duration::from_millis(200));
            self.last = pts.to_string();
            return None;
        };
        let frame = Frame {
            width: 160,
            height: 90,
            stride: 640,
            red,
            pixels: &pixels,
        };
        self.last = pts.to_string();
        Some(self.sample(&frame, Self::video_rect(m)?))
    }
    pub fn reply(&mut self, m: &Mpv, e: &Event) -> Option<Samples> {
        self.busy = false;
        if self.revision != e.user {
            return None;
        }
        let frame = Frame::read(e)?;
        Some(self.sample(&frame, Self::video_rect(m)?))
    }
    fn sample(&self, frame: &Frame<'_>, video: Rect) -> Samples {
        self.regions
            .map(|region| region.map(|rect| frame.sample(video, rect)))
    }
    fn video_rect(m: &Mpv) -> Option<[i32; 4]> {
        let prop = |key: &str| m.get(&format!("osd-dimensions/{key}")).parse::<i32>().ok();
        let left = prop("ml")?;
        let top = prop("mt")?;
        let w = prop("w")? - left - prop("mr")?;
        let h = prop("h")? - top - prop("mb")?;
        if w <= 0 || h <= 0 {
            return None;
        }
        Some([left, top, w, h])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_follows_speed_and_rejects_old_frames_after_seek() {
        let (tx, requests) = mpsc::sync_channel(1);
        let (frames, rx) = mpsc::sync_channel(1);
        let reader = Reader { tx, rx };
        for speed in [0.25, 1., 1.5, 2., 4.] {
            assert!(reader.sample(8., speed).is_none());
            let (target, rate) = requests.try_recv().unwrap();
            assert_eq!(rate, speed);
            frames.send((target, vec![42])).unwrap();
            assert_eq!(reader.sample(8. + 0.12 * speed, speed), Some(vec![42]));
            // A queued request must never block a new tick, even across a seek.
            frames.send((target, vec![42])).unwrap();
            assert!(reader.sample(50., speed).is_none());
            requests.try_recv().unwrap();
        }
    }
    #[test]
    fn reader_lifetime_is_shared_by_both_panels() {
        let mut b = Backdrop::default();
        let rect = Some([0, 0, 120, 100]);
        b.resize([rect, rect]);
        let (tx, requests) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        b.reader = Some(Reader { tx, rx });
        b.resize([None, rect]);
        assert!(b.reader.is_some());
        b.resize([None, None]);
        assert_eq!(requests.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
    #[test]
    fn crop_preserves_letterbox_and_channel_order() {
        let f = Frame {
            width: 1,
            height: 1,
            stride: 4,
            pixels: &[30, 20, 10, 0],
            red: 2,
        };
        let b = STANDARD
            .decode(f.sample([0, 50, 100, 50], [0, 0, 100, 100]))
            .unwrap();
        assert_eq!(&b[..3], &[0, 0, 0]);
        assert_eq!(&b[32 * 60..32 * 60 + 3], &[10, 20, 30]);
    }

    #[test]
    fn separate_regions_share_a_frame() {
        let f = Frame {
            width: 2,
            height: 1,
            stride: 8,
            pixels: &[255, 0, 0, 0, 0, 255, 0, 0],
            red: 0,
        };
        let mut b = Backdrop::default();
        b.resize([Some([0, 10, 50, 80]), Some([50, 10, 50, 80])]);
        let [a, z] = b.sample(&f, [0, 10, 100, 80]);
        assert_eq!(
            STANDARD.decode(a.unwrap()).unwrap(),
            [255, 0, 0].repeat(1280)
        );
        assert_eq!(
            STANDARD.decode(z.unwrap()).unwrap(),
            [0, 255, 0].repeat(1280)
        );
        b.resize([None, Some([80, 0, 20, 10])]);
        let [a, z] = b.sample(&f, [0, 10, 100, 80]);
        assert!(a.is_none());
        assert_eq!(STANDARD.decode(z.unwrap()).unwrap(), vec![0; 3840]);
    }
}
