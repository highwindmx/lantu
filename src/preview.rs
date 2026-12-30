//! One low-priority reader, independent of playback. The UI issues one
//! visible-row request at a time and keeps a bounded in-memory cache.
use crate::{Msg, field, mpv::Mpv, render};
use anyhow::{Result, ensure};
use base64::prelude::*;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;

fn probe(dir: &Path, path: &str, thumbnail: bool, data: &mut Value) -> Result<()> {
    let f = Path::new(path);
    ensure!(f.is_absolute() && f.is_file());
    data["bytes"] = json!(f.metadata()?.len());
    let m = Mpv::new(dir)?;
    for (k, v) in [
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("access-references", "no"),
        ("autoload-files", "no"),
        ("audio", "no"),
        ("sub", "no"),
        ("hwdec", "no"),
        ("vd-lavc-threads", "2"),
        ("demuxer-max-bytes", "4MiB"),
        ("hr-seek", "no"),
        ("pause", "yes"),
        ("vo", if thumbnail { "libmpv" } else { "null" }),
        ("start", if thumbnail { "12%" } else { "0" }),
    ] {
        m.option(k, v)?;
    }
    m.init()?;
    if thumbnail {
        if let Ok((w, h, bytes)) = render::frame(&m, path, 160, || metadata(&m, data)) {
            data["pixels"] = json!(BASE64_STANDARD.encode(bytes));
            data["w"] = json!(w);
            data["h"] = json!(h);
        }
    } else {
        m.command(&["loadfile", path])?;
        let start = Instant::now();
        loop {
            ensure!(start.elapsed() < Duration::from_secs(4));
            match m.wait(0.08).id {
                7 => anyhow::bail!("end"),
                8 => break,
                _ => (),
            }
        }
        metadata(&m, data);
    }
    Ok(())
}
fn metadata(m: &Mpv, data: &mut Value) {
    for (name, key) in [
        ("duration", "duration"),
        ("codec", "current-tracks/video/codec"),
        ("width", "current-tracks/video/demux-w"),
        ("height", "current-tracks/video/demux-h"),
        ("fps", "current-tracks/video/demux-fps"),
    ] {
        data[name] = json!(m.get(key));
    }
}
pub fn worker(dir: PathBuf, proxy: EventLoopProxy<Msg>) -> mpsc::Sender<Value> {
    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        use windows_sys::Win32::System::Threading::*;
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        for request in rx {
            let path = field(&request, "value");
            let mut data = json!({"event":"preview","path":path,"thumbnail":request["thumbnail"]});
            let _ = probe(&dir, path, request["thumbnail"] == true, &mut data);
            if proxy.send_event(Msg::Send(data)).is_err() {
                break;
            }
        }
    });
    tx
}
