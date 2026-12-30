use crate::{
    Msg, field,
    mpv::{Hook, Log, Mpv},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    ffi::CStr,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;

fn filter(p: &Value, dir: &Path) -> Result<String> {
    let mut chain = Vec::new();
    if p["vfg"] == true {
        crate::vfg::prepare(dir)?;
        let n = |k: &str, default, min, max| p[k].as_i64().unwrap_or(default).clamp(min, max);
        let opts = format!(
            "{}_{}_{}_{}",
            n("fpsLimit", -1, -1, 240),
            n("resLimit", 2160, 0, 4320),
            n("multiple", 2, -1, 8),
            n("displayHz", 60, 1, 1000)
        );
        // mpv multiplies buffered-frames by concurrent-frames. Keep eight
        // input frames while allowing more UHD output frames in flight.
        let requests = if n("multiple", 2, -1, 8) == 2 { 8 } else { 4 };
        let buffered = 8 / requests;
        chain.push(format!(
            "vapoursynth=file=GlassVFG:buffered-frames={buffered}:concurrent-frames={requests}:user-data={opts}"
        ));
    }
    Ok(chain.join(","))
}

// The VPP ran after interpolation, so a 4K 2x clip used to produce 8K at 48 fps.
// Limit the long and short sides independently, including portrait and scope video.
fn video_filters(base: &str, vsr: bool, rtx: bool, w: u32, h: u32) -> String {
    let mut args = vec![];
    if vsr && w > 0 && h > 0 {
        let scale = 2f64
            .min(3840. / w.max(h) as f64)
            .min(2160. / w.min(h) as f64);
        if scale > 1.0 {
            args.push(format!("scale={scale}:scaling-mode=nvidia"));
        }
    }
    if rtx {
        args.push("nvidia-true-hdr=yes".into())
    }
    if args.is_empty() {
        return base.to_owned();
    }
    let sep = if base.is_empty() { "" } else { "," };
    format!("{base}{sep}d3d11vpp={}", args.join(":"))
}

fn video_format(m: &Mpv) -> (u32, u32, f64) {
    let mut fallback = (0, 0, 0.);
    for i in 0..m
        .get("track-list/count")
        .parse::<usize>()
        .unwrap_or_default()
        .min(256)
    {
        let prop = |key: &str| m.get(&format!("track-list/{i}/{key}"));
        if prop("type") != "video" || prop("albumart") == "yes" {
            continue;
        }
        let size = (
            prop("demux-w").parse().unwrap_or_default(),
            prop("demux-h").parse().unwrap_or_default(),
            prop("demux-fps").parse().unwrap_or_default(),
        );
        if prop("selected") == "yes" {
            return size;
        }
        if fallback.0 == 0 {
            fallback = size;
        }
    }
    fallback
}
fn routine_hdr_notice(msg: &str) -> bool {
    msg.contains("Tagging image output as HDR")
        || msg.contains("the source is already HDR, not used")
}
pub(crate) fn native_hdr(gamma: &str) -> bool {
    matches!(gamma, "pq" | "hlg" | "st2084")
}

fn configure(m: &Mpv, p: &Value) -> Result<()> {
    let hw = match field(p, "hw") {
        "no" => "no",
        "copy" => "d3d11va-copy",
        _ => "d3d11va,auto",
    };
    m.set("hwdec", hw)?;
    let mode = field(p, "hdr");
    m.set(
        "target-colorspace-hint",
        match mode {
            "native" => "yes",
            "sdr" => "no",
            _ => "auto",
        },
    )?;
    m.set(
        "target-colorspace-hint-mode",
        if mode == "native" { "source" } else { "target" },
    )?;
    m.set("target-trc", if mode == "sdr" { "srgb" } else { "auto" })?;
    m.set("target-prim", if mode == "sdr" { "bt.709" } else { "auto" })?;
    Ok(())
}
fn info(m: &Mpv) -> Value {
    let mut v = json!({});
    for key in [
        "path",
        "file-size",
        "file-format",
        "video-codec",
        "video-format",
        "width",
        "height",
        "container-fps",
        "display-fps",
        "hwdec-current",
        "video-params/pixelformat",
        "video-params/primaries",
        "video-params/gamma",
        "video-params/colormatrix",
        "video-params/sig-peak",
        "video-params/dolbyvision",
        "video-params/dovi-profile",
        "video-out-params/primaries",
        "video-out-params/gamma",
        "video-target-params/primaries",
        "video-target-params/gamma",
        "audio-codec-name",
        "audio-params/hr-channels",
        "audio-params/samplerate",
        "avsync",
        "video-out-params/w",
        "video-out-params/h",
        "audio-pitch-correction",
        "audio-bitrate",
        "video-bitrate",
        "decoder-frame-drop-count",
        "frame-drop-count",
        "current-vo",
        "vf",
        "aid",
        "sid",
        "mpv-version",
        "ffmpeg-version",
    ] {
        v[key] = json!(m.get(key));
    }
    let mut tracks = vec![];
    for i in 0..m
        .get("track-list/count")
        .parse::<usize>()
        .unwrap_or(0)
        .min(256)
    {
        let mut t = json!({});
        for k in ["type", "id", "lang", "title", "codec", "selected"] {
            t[k] = json!(m.get(&format!("track-list/{i}/{k}")))
        }
        tracks.push(t);
    }
    v["tracks"] = json!(tracks);
    v
}

fn handle(m: &Mpv, v: &Value) -> Result<()> {
    let arg = field(v, "value");
    let number = |min: f64, max: f64| {
        v["value"]
            .as_f64()
            .unwrap_or(min)
            .clamp(min, max)
            .to_string()
    };
    match field(v, "op") {
        "play" => {
            ensure!(
                Path::new(arg).is_absolute() && Path::new(arg).is_file(),
                "找不到本地文件"
            );
            let start = v["start"].as_f64().unwrap_or(0.).max(0.);
            m.set("pause", if v["paused"] == true { "yes" } else { "no" })?;
            m.command(&[
                "loadfile",
                arg,
                "replace",
                "0",
                &format!("start={start:.3}"),
            ])
        }
        "pause" => m.command(&["cycle", "pause"]),
        "stop" => m.command(&["stop"]),
        "volume" => m.set("volume", &number(0., 100.)),
        "mute" => m.command(&["cycle", "mute"]),
        "speed" => m.set("speed", &number(0.25, 4.)),
        "seek" => m.command(&[
            "seek",
            &number(0., 1e8),
            if v["mode"] == "fast" {
                "absolute+keyframes"
            } else {
                "absolute+exact"
            },
        ]),
        "jump" => m.command(&[
            "seek",
            &number(-600., 600.),
            if v["mode"] == "fast" {
                "relative+keyframes"
            } else {
                "relative+exact"
            },
        ]),
        "nextFrame" => m.command(&["frame-step"]),
        "prevFrame" => m.command(&["frame-back-step"]),
        "audio" => m.set("aid", arg),
        "sub" => m.set("sid", arg),
        "subfile" => {
            ensure!(Path::new(arg).is_file(), "找不到字幕文件");
            m.command(&["sub-add", arg, "select"])
        }
        "config" => configure(m, &v["value"]),
        _ => Ok(()),
    }
}

fn preroll(m: &Mpv, vf: &str, trimmed: &mut bool, target: f64) -> Result<()> {
    let t = target - 0.10;
    if t > 0.
        && vf.contains("vapoursynth")
        && m.set("vf", &format!("lavfi=[trim=start={t:.4}],{vf}"))
            .is_ok()
    {
        *trimmed = true;
    } else if *trimmed {
        m.set("vf", vf)?;
        *trimmed = false;
    }
    Ok(())
}

pub fn run(
    hwnd: isize,
    dir: PathBuf,
    rx: Receiver<Value>,
    proxy: EventLoopProxy<Msg>,
) -> Result<()> {
    let send = |v: Value| {
        let _ = proxy.send_event(Msg::Send(v));
    };
    let m = Mpv::new(&dir)?;
    for (k, v) in [
        ("wid", &*hwnd.to_string()),
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("access-references", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        ("screenshot-high-bit-depth", "no"),
        ("screenshot-tag-colorspace", "no"),
        ("input-default-bindings", "no"),
        ("drag-and-drop", "no"),
        ("input-builtin-drag-and-drop", "no"),
        ("input-vo-keyboard", "no"),
        ("vo", "gpu-next"),
        ("gpu-api", "d3d11"),
        ("gpu-context", "d3d11"),
        ("hwdec-codecs", "all"),
        ("audio-pitch-correction", "yes"),
        ("keep-open", "yes"),
        ("hr-seek-framedrop", "yes"),
        ("demuxer-seekable-cache", "yes"),
        ("demuxer-readahead-secs", "15"),
        ("demuxer-max-bytes", "96MiB"),
        ("demuxer-max-back-bytes", "64MiB"),
        ("audio-buffer", "0.10"),
        ("idle", "yes"),
        ("sub-auto", "exact"),
        ("slang", "zh,chi,zho,chs,eng"),
        ("hdr-compute-peak", "auto"),
    ] {
        m.option(k, v)?;
    }
    m.init()?;
    m.hook_preloaded()?;
    let mut base_vf = String::new();
    let mut vsr = false;
    let mut rtx = false;
    let mut pending_hdr = None;
    let mut adapt_uhd = false;
    let mut uhd = false;
    let mut source_fps = 0.;
    let mut pacing = crate::vfg::Pacing::default();
    let mut resume = 0.;
    let mut backdrop = crate::backdrop::Backdrop::default();
    let mut active = false;
    let mut load_paused = false;
    let mut due = Instant::now();
    let mut metadata = None;
    let mut seek_start = None;
    let mut vf = String::new();
    let mut trimmed = false;
    let mut ticket = Value::Null;
    let mut load_start = None;
    let testing = std::env::var_os("GLASSPLAYER_TEST").is_some();
    loop {
        match rx.recv_timeout(Duration::from_millis(
            if seek_start.is_some() || load_start.is_some() {
                4
            } else if active {
                16
            } else {
                55
            },
        )) {
            Ok(mut v) => {
                match field(&v, "op") {
                    "quit" => break,
                    "backdrop" => {
                        if v["moved"] == true {
                            backdrop.viewport_changed();
                        }
                        backdrop
                            .resize(serde_json::from_value(v["value"].clone()).unwrap_or_default());
                        continue;
                    }
                    "seek" | "jump" => {
                        pacing.reset();
                        crate::vfg::seeking(true);
                        seek_start = Some(Instant::now());
                        ticket = v["ticket"].clone();
                        // A long GOP can feed hundreds of invisible frames through VFG
                        // and RTX VPP. Trim in source time before those filters, leaving
                        // headroom for PTS rounding. Never carry the cutoff to another seek.
                        let delta = v["value"].as_f64().unwrap_or_default();
                        let base = if v["op"] == "jump" {
                            m.get("time-pos").parse::<f64>().unwrap_or(0.)
                        } else {
                            0.
                        };
                        let duration = m.get("duration").parse::<f64>().unwrap_or_default();
                        let target = (base + delta).max(0.);
                        // Updating vf while paused can trigger an implicit refresh
                        // seek. Anchor the exact destination before changing vf.
                        if v["op"] == "jump" && v["mode"] != "fast" {
                            v["op"] = json!("seek");
                            v["value"] = json!(target);
                        }
                        let precise = v["mode"] != "fast" && target < duration - 0.4;
                        preroll(&m, &vf, &mut trimmed, if precise { target } else { 0. })?;
                    }
                    "config" => {
                        match filter(&v["value"], &dir) {
                            Ok(chain) => {
                                base_vf = chain;
                                vsr = v["value"]["vsr"] == true;
                                rtx = v["value"]["rtx"] == true;
                                adapt_uhd =
                                    !base_vf.is_empty() && v["value"]["adaptiveVfg"] != false;
                            }
                            Err(e) => {
                                send(json!({"event":"error","op":"config","text":e.to_string()}));
                                continue;
                            }
                        }
                        metadata = Some(Instant::now() + Duration::from_millis(240));
                    }
                    "prevFrame" if trimmed => {
                        m.set("vf", &vf)?;
                        trimmed = false;
                    }
                    "info" | "audio" | "sub" | "subfile" => {
                        metadata = Some(Instant::now() + Duration::from_millis(240))
                    }
                    "play" | "stop" => {
                        pacing.reset();
                        backdrop.reset();
                        source_fps = 0.;
                        pending_hdr = None;
                        seek_start = None;
                        load_start = (v["op"] == "play").then(Instant::now);
                        resume = v["start"].as_f64().unwrap_or_default();
                        crate::vfg::seeking(resume > 0.);
                        load_paused = v["paused"] == true;
                        active = false;
                        metadata = None
                    }
                    "speed" => {
                        pacing.reset();
                        if uhd && adapt_uhd {
                            let speed = v["value"].as_f64().unwrap_or(1.);
                            crate::vfg::set_budget(crate::vfg::uhd_limit(source_fps, speed));
                        }
                    }
                    _ => (),
                }
                if let Err(e) = handle(&m, &v) {
                    crate::vfg::seeking(false);
                    send(json!({"event":"error","op":v["op"],"text":e.to_string()}))
                }
                due = Instant::now()
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            _ => (),
        }
        loop {
            let e = m.wait(0.);
            match e.id {
                0 => break,
                2 => unsafe {
                    let l = &*(e.data as *const Log);
                    let msg = CStr::from_ptr(l.text).to_string_lossy();
                    let prefix = CStr::from_ptr(l.prefix).to_string_lossy();
                    let detail = format!("{prefix} · {}", msg.trim());
                    if routine_hdr_notice(&msg) {
                        if testing {
                            send(json!({"event":"log","text":detail}));
                        }
                        continue;
                    }
                    if prefix.contains("vapoursynth")
                        && (msg.contains("Script evaluation failed")
                            || msg.contains("Could not get")
                            || msg.contains("Failed to initialize")
                            || msg.contains("Failed to load"))
                    {
                        send(json!({"event":"vfgFailed","text":detail}));
                    } else if prefix.contains("vpp")
                        || prefix.contains("vapoursynth")
                        || msg.contains("filter failed")
                        || prefix == "vf"
                    {
                        send(json!({"event":"warning","text":detail}))
                    }
                    if testing {
                        send(json!({"event":"log","text":detail}))
                    }
                },
                5 => {
                    if let Some(rgb) = backdrop.reply(&m, e) {
                        let _ = proxy.send_event(Msg::Backdrop(rgb));
                    }
                }
                25 => {
                    // on_preloaded runs after demux, before the first video filter graph.
                    let id = unsafe { (*(e.data as *const Hook)).id };
                    let (w, h, fps) = if vsr || rtx || !base_vf.is_empty() {
                        video_format(&m)
                    } else {
                        (0, 0, 0.)
                    };
                    uhd = w.max(h) >= 3840 || w.min(h) >= 2160;
                    source_fps = fps;
                    if !base_vf.is_empty() {
                        let speed = m.get("speed").parse().unwrap_or(1.);
                        crate::vfg::set_budget(if uhd && adapt_uhd {
                            crate::vfg::uhd_limit(fps, speed)
                        } else {
                            7000
                        });
                    }
                    // The transfer function only becomes reliable on the first
                    // decoded frame. Even an inactive D3D11 VPP incurs an extra
                    // upload/conversion after VFG. Avoid creating it for UHD HDR.
                    let probe = rtx && uhd;
                    pending_hdr = probe.then_some((w, h));
                    let next = video_filters(&base_vf, vsr, rtx && !probe, w, h);
                    if testing {
                        send(json!({"event":"filters","w":w,"h":h,"vf":next}));
                    }
                    trimmed |= next != vf;
                    vf = next;
                    let result = preroll(&m, &vf, &mut trimmed, resume);
                    m.resume_hook(id)?;
                    if let Err(e) = result {
                        send(json!({"event":"error","op":"config","text":e.to_string()}));
                    }
                }
                7 => {
                    let reason = unsafe { *(e.data as *const i32) };
                    if reason == 4 {
                        active = false;
                        send(
                            json!({"event":"error","op":"play","text":"无法播放此文件，请检查文件内容、解码器或视频增强设置。"}),
                        )
                    }
                }
                8 => {
                    active = true;
                    // keep-open can pause the old file again while loadfile is queued.
                    m.set("pause", if load_paused { "yes" } else { "no" })?;
                    send(json!({"event":"loaded","path":m.get("path")}));
                    due = Instant::now();
                    metadata = Some(due + Duration::from_millis(450))
                }
                11 => crate::vfg::release(), // MPV_EVENT_IDLE
                21 => {
                    // MPV_EVENT_PLAYBACK_RESTART
                    crate::vfg::seeking(false);
                    if let Some(t) = load_start.take()
                        && testing
                    {
                        send(json!({"event":"loadReady","ms":t.elapsed().as_millis()}));
                    }
                    if let Some(t) = seek_start.take() {
                        send(
                            json!({"event":"seekReady","ticket":ticket,"ms":t.elapsed().as_millis(),"pos":m.get("time-pos")}),
                        );
                    }
                    due = Instant::now();
                }
                17 | 18 => {
                    if e.id == 17
                        && active
                        && let Some((w, h)) = pending_hdr
                    {
                        let gamma = m.get("video-params/gamma");
                        if !gamma.is_empty() {
                            pending_hdr = None;
                            if !native_hdr(&gamma) {
                                let next = video_filters(&base_vf, vsr, true, w, h);
                                let mut reset = true;
                                let start = if trimmed { resume } else { 0. };
                                match preroll(&m, &next, &mut reset, start) {
                                    Ok(()) => {
                                        vf = next;
                                        trimmed = reset;
                                    }
                                    Err(err) => {
                                        send(json!({"event":"warning","text":err.to_string()}))
                                    }
                                }
                            }
                        }
                    }
                    metadata = Some(Instant::now() + Duration::from_millis(350))
                }
                _ => (),
            }
        }
        if metadata.is_some_and(|t| Instant::now() >= t) {
            metadata = None;
            send(json!({"event":"info","data":info(&m)}))
        }
        if active && Instant::now() >= due {
            let vfg = crate::vfg::status();
            let mut s = json!({"event":"tick","vfgActive":vfg>1,"vfgStatus":vfg});
            for key in [
                "estimated-vf-fps",
                "frame-drop-count",
                "seeking",
                "time-pos",
                "duration",
                "speed",
                "volume",
                "pause",
                "mute",
                "eof-reached",
            ] {
                s[key] = json!(m.get(key))
            }
            if uhd && adapt_uhd && vfg >= 0 {
                if source_fps == 0. {
                    source_fps = m.get("container-fps").parse().unwrap_or(0.);
                }
                let speed = field(&s, "speed").parse().unwrap_or(1.);
                let limit = crate::vfg::uhd_limit(source_fps, speed);
                let extra = if vfg > 1 {
                    let full = limit.min((vfg - 1) * 1000);
                    if s["seeking"] == "no" && s["pause"] == "no" {
                        let drops = field(&s, "frame-drop-count").parse().unwrap_or(0);
                        let lag = m.get("avsync").parse().unwrap_or(0.);
                        pacing.update(full, speed, drops, lag)
                    } else {
                        pacing.current(full)
                    }
                } else {
                    limit
                };
                crate::vfg::set_budget(extra);
                if vfg > 1 || extra == 0 {
                    s["vfgRate"] = json!(1. + f64::from(extra) / 1000.);
                    s["vfgActive"] = json!(extra > 0);
                }
            }
            if load_start.is_none()
                && seek_start.is_none()
                && s["seeking"] == "no"
                && let Some(rgb) = backdrop.request(
                    &m,
                    field(&s, "time-pos"),
                    s["pause"] == "no",
                    vfg > 1 || (vfg == 0 && !base_vf.is_empty()),
                    field(&s, "speed"),
                )
            {
                let _ = proxy.send_event(Msg::Backdrop(rgb));
            }
            send(s);
            due = Instant::now() + Duration::from_millis(120)
        }
    }
    drop(m);
    crate::vfg::release();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_filters() {
        assert_eq!(video_filters("", false, false, 1920, 1080), "");
        assert_eq!(
            video_filters("", false, true, 1920, 1080),
            "d3d11vpp=nvidia-true-hdr=yes"
        );
        assert_eq!(
            video_filters("", true, true, 1920, 1080),
            "d3d11vpp=scale=2:scaling-mode=nvidia:nvidia-true-hdr=yes"
        );
        assert_eq!(
            video_filters("vfg", true, false, 2560, 1440),
            "vfg,d3d11vpp=scale=1.5:scaling-mode=nvidia"
        );
    }
    #[test]
    fn no_unnecessary_upscale() {
        for (w, h) in [
            (3840, 2160),
            (3840, 1600),
            (2160, 3840),
            (4096, 2160),
            (7680, 4320),
            (0, 0),
        ] {
            assert_eq!(video_filters("vfg", true, false, w, h), "vfg");
            assert_eq!(
                video_filters("vfg", true, true, w, h),
                "vfg,d3d11vpp=nvidia-true-hdr=yes"
            );
        }
    }
    #[test]
    fn hdr_transfer_functions() {
        assert!(native_hdr("pq") && native_hdr("hlg"));
        assert!(!native_hdr("bt.1886"));
    }
    #[test]
    fn suppress_only_routine_hdr_messages() {
        assert!(routine_hdr_notice("Tagging image output as HDR"));
        assert!(routine_hdr_notice(
            "NVIDIA RTX Video HDR requested, but the source is already HDR, not used."
        ));
        assert!(!routine_hdr_notice("NVIDIA RTX Video HDR filter failed"));
    }
}
