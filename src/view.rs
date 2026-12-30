use super::*;
use base64::{Engine, prelude::BASE64_STANDARD};
pub type Rect = [f32; 4];
pub fn inside([x, y, w, h]: Rect, p: [f32; 2]) -> bool {
    p[0] >= x && p[1] >= y && p[0] < x + w && p[1] < y + h
}
#[derive(Clone, Default)]
pub struct Hit {
    pub rect: Rect,
    pub id: String,
    pub tip: String,
}
pub struct Popup {
    pub choices: Vec<(String, String)>,
    pub selected: String,
    pub rect: Rect,
    pub offset: usize,
}
#[derive(Default)]
pub struct Ui {
    pub glass_state: u8,
    pub last_move: Option<Instant>,
    pub top_since: Option<Instant>,
    pub w: f32,
    pub h: f32,
    pub dpi: f32,
    pub full: bool,
    pub max: bool,
    pub top: bool,
    pub pin: bool,
    pub wake: Option<Instant>,
    pub panel: String,
    pub info: bool,
    pub more: bool,
    pub folded: bool,
    pub side: Rect,
    pub card: Rect,
    pub scroll: f32,
    pub info_scroll: f32,
    pub limit: f32,
    pub info_limit: f32,
    pub section: usize,
    pub reveal: bool,
    pub hover: String,
    pub point: [f32; 2],
    pub hits: Vec<Hit>,
    pub drag: Option<Hit>,
    pub seek: Option<f64>,
    pub confirm: Option<(String, &'static [&'static str])>,
    pub popup: Option<Popup>,
    pub context: String,
    pub binding: String,
    pub edit: String,
    pub input: String,
    pub note: Option<(String, Instant)>,
    pub sprites: HashMap<String, Pic>,
    pub tip_since: Option<Instant>,
    pub tip_show: bool,
}
impl Ui {
    pub fn visible(&self) -> bool {
        !self.full || self.wake.is_some() || !self.panel.is_empty()
    }
    pub fn hit(&self, pt: [f32; 2]) -> Hit {
        self.hits
            .iter()
            .rev()
            .find(|h| inside(h.rect, pt))
            .cloned()
            .unwrap_or_default()
    }
}
fn image(w: u32, h: u32, b: Vec<u8>) -> Option<Pic> {
    let frame = ImageFrame::from_bgra(w, h, b, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}
pub fn preview_image(v: &Value) -> Option<Pic> {
    let mut b = BASE64_STANDARD.decode(v["pixels"].as_str()?).ok()?;
    for p in b.chunks_exact_mut(4) {
        p[3] = 255
    }
    image(num(v, "w") as u32, num(v, "h") as u32, b)
}
fn sprites() -> HashMap<String, Pic> {
    let data = miniz_oxide::inflate::decompress_to_vec_zlib(include_bytes!("../assets/sprites.z"))
        .unwrap();
    let mut bytes = data.as_slice();
    let mut out = HashMap::new();
    while let Some(n) = bytes.iter().position(|&b| b == 0) {
        let id = std::str::from_utf8(&bytes[..n]).unwrap();
        bytes = &bytes[n + 1..];
        let dim = |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]) as u32;
        let (w, h) = (dim(0), dim(2));
        let end = 4 + (w * h * 4) as usize;
        out.insert(id.to_string(), image(w, h, bytes[4..end].to_vec()).unwrap());
        bytes = &bytes[end..];
    }
    out
}
fn texture(sample: &str, p: &Value) -> Option<Pic> {
    let data = BASE64_STANDARD.decode(sample).ok()?;
    if data.len() != 3840 {
        return None;
    }
    let mut out = Vec::with_capacity(5120);
    let scale = 1. + num(p, "refraction") as f32 * 0.0018;
    let radius = (num(p, "frost") / 30.).round() as i32;
    let sat = 0.5 + num(p, "saturation") as f32 * 0.013;
    for y in 0..40 {
        for x in 0..32 {
            let sx = ((x as f32 - 15.5) / scale + 15.5).round() as i32;
            let sy = ((y as f32 - 19.5) / scale + 19.5).round() as i32;
            let mut c = [0f32; 3];
            let mut total = 0.;
            for j in (sy - radius).max(0)..=(sy + radius).min(39) {
                for i in (sx - radius).max(0)..=(sx + radius).min(31) {
                    let base = (j * 32 + i) as usize * 3;
                    for z in 0..3 {
                        c[z] += data[base + z] as f32
                    }
                    total += 1.;
                }
            }
            let gray = (c[0] * 0.21 + c[1] * 0.72 + c[2] * 0.07) / total;
            for ch in c.iter().rev() {
                out.push((gray + (ch / total - gray) * sat) as u8)
            }
            out.push(255)
        }
    }
    image(32, 40, out)
}
pub fn alpha(color: u32, a: u32) -> u32 {
    color << 8 | a.min(255)
}
pub fn div_at([x, y, w, h]: Rect) -> Div {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w.max(0.)))
        .h(px(h.max(0.)))
}
pub struct Paint<'a> {
    pub root: Div,
    pub hits: Vec<Hit>,
    pub clip: Rect,
    pub hot: &'a str,
    pub sprites: &'a HashMap<String, Pic>,
    pub dark: bool,
    pub fg: u32,
    pub soft: u32,
    pub accent: u32,
    pub base: u32,
    pub rail: u32,
    pub hover: u32,
    pub active: u32,
    pub fs: f32,
}
pub const MINT: u32 = 0x65e6ae;
impl<'a> Paint<'a> {
    fn new(a: &'a Player) -> Self {
        let s = &a.ui;
        let dark = a.lib.prefs["dark"] == true;
        Self {
            root: div().relative().size_full(),
            hits: vec![],
            clip: [0., 0., s.w, s.h],
            hot: &s.hover,
            sprites: &s.sprites,
            dark,
            fg: if dark { 0xf3f5f4 } else { 0x181f1e },
            soft: if dark { 0xbcc9c4 } else { 0x45554f },
            accent: if dark { MINT } else { 0x00895f },
            base: if dark { 0x171919 } else { 0xf5faf8 },
            rail: if dark { 0xffffff30 } else { 0x253e332e },
            hover: if dark { 0xffffff16 } else { 0x071e1713 },
            active: if dark { 0x38e8a421 } else { 0x00996722 },
            fs: (num(&a.lib.prefs, "size") as f32).clamp(12., 20.),
        }
    }
    pub fn add(&mut self, element: impl IntoElement) {
        self.root = std::mem::replace(&mut self.root, div()).child(element)
    }
    pub fn region(&mut self, r: Rect, f: impl FnOnce(&mut Self)) {
        let old = self.clip;
        let outer = std::mem::replace(
            &mut self.root,
            div_at([r[0] - old[0], r[1] - old[1], r[2], r[3]]).overflow_hidden(),
        );
        self.clip = r;
        f(self);
        self.clip = old;
        let inner = std::mem::replace(&mut self.root, outer);
        self.add(inner)
    }
    fn local(&self, [x, y, w, h]: Rect) -> Rect {
        [x - self.clip[0], y - self.clip[1], w, h]
    }
    pub fn zone(&mut self, r: Rect, id: &str, tip: &str) {
        let [x, y, w, h] = r;
        let [l, t, c, d] = self.clip;
        let a = x.max(l);
        let b = y.max(t);
        let width = (x + w).min(l + c) - a;
        let height = (y + h).min(t + d) - b;
        if width <= 0. || height <= 0. {
            return;
        }
        let rect = [a, b, width, height];
        self.hits.push(Hit {
            rect,
            id: id.into(),
            tip: tip.into(),
        });
        if id.starts_with("resize:") {
            use gpui::CursorStyle::*;
            let cursor = match id.rsplit(':').next().unwrap() {
                "x" => ResizeLeftRight,
                "y" => ResizeUpDown,
                "r" => ResizeUpLeftDownRight,
                _ => ResizeUpRightDownLeft,
            };
            self.add(div_at(self.local(rect)).cursor(cursor))
        } else if !matches!(id, "" | "block" | "video" | "move" | "cancel") {
            self.add(div_at(self.local(rect)).cursor_pointer())
        }
    }
    pub fn bg(&mut self, r: Rect, color: u32, radius: f32) {
        self.add(div_at(self.local(r)).bg(rgba(color)).rounded(px(radius)))
    }
    pub fn pic(&mut self, r: Rect, pic: &Pic, radius: f32, cover: bool) {
        self.add(
            div_at(self.local(r)).child(
                img(pic.clone())
                    .absolute()
                    .size_full()
                    .object_fit(if cover {
                        ObjectFit::Cover
                    } else {
                        ObjectFit::Fill
                    })
                    .rounded(px(radius)),
            ),
        )
    }
    pub fn icon(&mut self, r: Rect, id: &str, on: bool) {
        let suffix = if matches!(id, "brand" | "waves") {
            ""
        } else {
            match (self.dark, on) {
                (true, false) => "",
                (true, true) => "g",
                (false, false) => "d",
                _ => "l",
            }
        };
        if let Some(p) = self.sprites.get(&format!("{id}{suffix}")) {
            self.pic(r, p, 0., false)
        }
    }
    pub fn text(
        &mut self,
        r: Rect,
        s: impl Into<String>,
        size: f32,
        c: u32,
        align: i32,
        bold: bool,
    ) {
        if r[2] <= 0. {
            return;
        }
        let mut d = div_at(self.local(r))
            .flex()
            .items_center()
            .overflow_hidden()
            .text_size(px(size))
            .line_height(px(size + 5.))
            .text_color(rgb(c))
            .whitespace_nowrap();
        if align == 0 {
            d = d.justify_center()
        } else if align > 0 {
            d = d.justify_end()
        }
        if bold {
            d = d.font_weight(gpui::FontWeight::SEMIBOLD)
        }
        self.add(d.child(div().min_w(px(0.)).text_ellipsis().child(s.into())))
    }
    pub fn btn(&mut self, r: Rect, id: &str, t: impl Into<String>, on: bool) {
        self.bg(
            r,
            if on {
                self.active
            } else if self.hot == id {
                self.rail
            } else {
                self.hover
            },
            7.,
        );
        self.text(
            [r[0] + 3., r[1], r[2] - 6., r[3]],
            t,
            self.fs - 1.,
            if on { self.accent } else { self.fg },
            0,
            on,
        );
        self.zone(r, id, "")
    }
    pub fn tool(&mut self, [x, y, w, h]: Rect, id: &str, icon: &str, on: bool, tip: &str) {
        let r = [x, y, w, h];
        if on || self.hot == id {
            self.bg(
                r,
                if id == "quit" {
                    0xd93b48ff
                } else if on {
                    self.active
                } else {
                    self.hover
                },
                8.,
            )
        }
        let size = if w < 32. {
            16.
        } else if id == "prev" || id == "next" {
            23.
        } else {
            19.
        };
        self.icon(
            [x + (w - size) / 2., y + (h - size) / 2., size, size],
            icon,
            on,
        );
        self.zone(r, id, tip)
    }
    pub fn slider(&mut self, [x, y, w, h]: Rect, id: &str, value: f32) {
        let v = w * value.clamp(0., 1.);
        let cy = y + h / 2.;
        self.bg([x, cy - 1.8, w, 3.6], self.rail, 2.);
        self.bg([x, cy - 1.8, v, 3.6], alpha(self.accent, 255), 2.);
        if id != "seek" || self.hot == id {
            let radius = if self.hot == id { 6. } else { 5. };
            self.bg(
                [x + v - radius, cy - radius, radius * 2., radius * 2.],
                alpha(self.accent, 255),
                radius,
            )
        }
        self.zone([x, y, w, h], id, "")
    }
}
impl Player {
    pub fn update_images(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for i in 0..2 {
            if let Some(old) = self.images[i].take() {
                cx.drop_image(old, Some(w))
            }
            self.images[i] = self.samples[i]
                .as_deref()
                .and_then(|s| texture(s, &self.lib.prefs))
        }
    }
    fn layout(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let n = if self.ui.info && self.media.loaded {
            self.details().0.len()
        } else {
            0
        };
        let s = &mut self.ui;
        let p = &self.lib.prefs;
        if s.sprites.is_empty() {
            s.sprites = sprites();
            let weak = cx.weak_entity();
            let hwnd = self.hwnd;
            w.on_next_frame(move |_, cx| {
                rf_glass::set_opening(hwnd, false);
                rf_glass::shown(hwnd);
                look::cloak(hwnd, false);
                let _ = weak.update(cx, |a, _| {
                    a.log(json!({"event":"present","dpi":a.ui.dpi,"w":a.ui.w,"h":a.ui.h}))
                });
            });
        }
        s.w = w.viewport_size().width.into();
        s.h = w.viewport_size().height.into();
        s.dpi = w.scale_factor();
        s.max = w.is_maximized();
        if s.full != w.is_fullscreen() {
            s.full = w.is_fullscreen();
            s.last_move = Some(Instant::now());
            // Suppress the Windows 11 one-pixel border and corners only while fullscreen.
            let corner: i32 = if s.full { 1 } else { 2 };
            let border: u32 = if s.full { 0xfffffffe } else { 0xffffffff };
            unsafe {
                use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
                DwmSetWindowAttribute(self.hwnd as _, 33, (&corner as *const i32).cast(), 4);
                DwmSetWindowAttribute(self.hwnd as _, 34, (&border as *const u32).cast(), 4);
            }
        }
        let top = if p["fixedTop"] == true && !s.full {
            48.
        } else {
            0.
        };
        let bottom = if !s.full { 88. } else { 0. };
        let inset = top;
        let height = (s.h - inset - if s.visible() { 88. } else { 0. } - 26.).max(1.);
        let width = (s.w - 26.).max(1.);
        let fs = num(p, "size") as f32;
        let loaded = self.media.loaded;
        let size = |k: &str, d: &str, default: f32| {
            p["panelSizes"][k][d].as_f64().map_or(default, |v| v as f32)
        };
        let side = size(
            &s.panel,
            "width",
            if s.panel == "queue" {
                30. * fs
            } else {
                26. * fs
            },
        )
        .clamp(
            298.,
            (width * 0.76)
                .min(if s.info && loaded {
                    width - 258.
                } else {
                    width
                })
                .max(298.),
        );
        s.side = [
            s.w - 13. - side,
            inset + 13.,
            side,
            size(&s.panel, "height", height).clamp(214., height.max(214.)),
        ];
        let card = size("info", "width", 332.).clamp(
            246.,
            (width * 0.76)
                .min(if s.panel.is_empty() {
                    width
                } else {
                    width - side - 12.
                })
                .max(246.),
        );
        let auto = 136. + (fs + 12.) * (n + 2) as f32;
        let h = if s.folded {
            47.
        } else if s.more {
            size("info", "moreHeight", height)
        } else {
            size("info", "height", auto)
        };
        s.card = [13., inset + 13., card, h.min(height)];
        let dp = |a: f32| (a * s.dpi).round() as i32;
        let rect = |[x, y, w, h]: Rect| [dp(x), dp(y - top), dp(w), dp(h)];
        let region = |show: bool, r| {
            if show && loaded && p["glass"] == true {
                Some(rect(r))
            } else {
                None
            }
        };
        let regions = [region(s.info, s.card), region(!s.panel.is_empty(), s.side)];
        let playing = !self.media.path.is_empty();
        if self.mode == Mode::Image {
            let dpi = s.dpi.max(1.);
            let vh = (s.h - top - if s.full { 0. } else { 88. }).max(1.);
            self.img.viewport = (s.w.max(1.), vh);
            let (pw, ph) = (
                (s.w * dpi).round().max(1.) as i32,
                (vh * dpi).round().max(1.) as i32,
            );
            unsafe {
                SetWindowPos(
                    self.picture as _,
                    HWND_TOP,
                    0,
                    (top * dpi).round() as i32,
                    pw,
                    ph,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        let g = (
            dp(s.w),
            dp(s.h),
            dp(top),
            dp(bottom),
            playing,
            s.max,
            regions,
        );
        if g.0 > 0 && g.1 > 0 && self.geometry != Some(g) {
            self.geometry = Some(g);
            unsafe {
                if self.mode == Mode::Video {
                    SetWindowPos(
                        self.picture as _,
                        HWND_BOTTOM,
                        0,
                        0,
                        0,
                        0,
                        SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                SetWindowPos(
                    self.video as _,
                    HWND_BOTTOM,
                    0,
                    g.2,
                    g.0,
                    (g.1 - g.2 - g.3).max(1),
                    SWP_NOACTIVATE
                        | if playing {
                            SWP_SHOWWINDOW
                        } else {
                            SWP_HIDEWINDOW
                        },
                );
            }
            look::frame(self.hwnd, s.max);
            self.send(json!({"op":"backdrop","value":regions,"moved":true}));
        }
    }
    fn bars(&self, b: &mut Paint) {
        if self.mode == Mode::Image {
            return self.image_bars(b);
        }
        let s = &self.ui;
        let p = &self.lib.prefs;
        let m = &self.media;
        let (w, h) = (s.w, s.h);
        let playing = !m.path.is_empty();
        let solid = p["glass"] != true
            || matches!(rf_glass::state(self.hwnd), rf_glass::GlassState::Failed(_));
        let shade = alpha(
            b.base,
            if solid {
                255
            } else if s.max {
                158
            } else {
                133
            },
        );
        let fixed = p["fixedTop"] == true;
        if !playing {
            b.bg([0., 0., w, h], shade, 0.);
            let t = if fixed { 60. } else { 12. };
            let width = w
                - 24.
                - if s.panel.is_empty() {
                    0.
                } else {
                    s.side[2] + 12.
                };
            let height = h - t - 100.;
            let cx = 12. + width / 2.;
            let cy = t + height / 2.;
            let r = [12., t, width, height];
            b.bg(
                r,
                alpha(
                    if b.dark { 0x121615 } else { 0xf4fbf7 },
                    if b.dark { 212 } else { 187 },
                ),
                14.,
            );
            b.icon(r, "waves", false);
            let edge = (height * 0.25).clamp(70., 122.);
            b.icon([cx - edge / 2., cy - edge + 8., edge, edge], "brand", false);
            let btn = [cx - 79., cy + 30., 158., 43.];
            b.bg(
                btn,
                if s.hover == "open" {
                    0x83f2bfff
                } else {
                    0x64e5aeff
                },
                11.,
            );
            b.pic(
                [cx - 51., cy + 41., 21., 21.],
                &s.sprites["folderd"],
                0.,
                false,
            );
            b.text(
                [cx - 24., cy + 30., 87., 43.],
                "打开文件",
                b.fs + 1.,
                0x08291f,
                0,
                true,
            );
            b.zone(btn, "open", "打开图片或视频  Ctrl+O");
            b.text(
                [cx - 130., cy + 82., 260., 28.],
                "或拖入图片与视频",
                b.fs - 1.,
                b.soft,
                0,
                false,
            );
        }
        if !s.visible() {
            return;
        }
        let bar = h - 88.;
        let y = bar + 50.;
        b.bg(
            [0., bar, w, 88.],
            if s.full { alpha(b.base, 233) } else { shade },
            0.,
        );
        b.zone([0., bar, w, 88.], "block", "");
        let pos = s.seek.unwrap_or(m.pos);
        b.slider(
            [20., bar, w - 40., 24.],
            "seek",
            (pos / m.dur.max(0.01)) as f32,
        );
        b.tool(
            [17., y - 17., 34., 34.],
            "mute",
            if m.tick["mute"] == "yes" || num(p, "volume") == 0. {
                "mute"
            } else {
                "volume"
            },
            false,
            "静音  M",
        );
        let vw = if w < 880. { 52. } else { 92. };
        b.slider(
            [57., y - 14., vw, 28.],
            "sl:volume",
            num(p, "volume") as f32 / 100.,
        );
        let time = if w < 820. {
            clock(pos)
        } else {
            format!("{}  /  {}", clock(pos), clock(m.dur))
        };
        b.text(
            [vw + 72., y - 16., w / 2. - vw - 188., 32.],
            time,
            b.fs.min(15.) - 1.,
            b.soft,
            -1,
            true,
        );
        let center = w / 2.;
        let gap = if w < 810. { 37. } else { 49. };
        let mode = (num(p, "mode") as usize) % 4;
        for (i, id, icon, tip) in [
            (
                -2,
                "mode",
                ["order", "loop", "one", "shuffle"][mode],
                MODES[mode],
            ),
            (-1, "prev", "prev", "上一个  PageUp"),
            (1, "next", "next", "下一个  PageDown"),
            (2, "stop", "stop", "停止  S"),
        ] {
            let x = center + gap * i as f32;
            b.tool(
                [x - 17., y - 17., 34., 34.],
                id,
                icon,
                id == "mode" && mode != 0,
                tip,
            )
        }
        let r = if s.hover == "play" { 24. } else { 23. };
        b.bg([center - r, y - r, r * 2., r * 2.], alpha(MINT, 255), r);
        b.pic(
            [center - 12., y - 12., 24., 24.],
            &s.sprites[if m.loaded && !m.paused && !m.ended {
                "paused"
            } else {
                "playd"
            }],
            0.,
            false,
        );
        b.zone(
            [center - r, y - r, 2. * r, 2. * r],
            "play",
            "播放 / 暂停  空格",
        );
        let step = if w < 840. { 35. } else { 44. };
        for (i, id, icon, tip) in [
            (0, "full", if s.full { "exit" } else { "full" }, "全屏  F"),
            (1, "queue", "list", "播放列表  L"),
            (2, "history", "history", "播放历史  H"),
            (3, "tracks", "cc", "音轨和字幕  T"),
        ] {
            b.tool(
                [w - 52. - i as f32 * step, y - 17., 34., 34.],
                id,
                icon,
                s.panel == id,
                tip,
            )
        }
        b.btn(
            [w - 76. - 4. * step, y - 16., 57., 32.],
            "pick:speed",
            format!("{}×", num(p, "speed")),
            false,
        );
        if (s.hover == "seek" || s.seek.is_some()) && m.dur > 0. {
            let x = s.point[0].clamp(52., w - 52.);
            let at = s
                .seek
                .unwrap_or_else(|| m.dur * ((s.point[0] - 20.) / (w - 40.)) as f64);
            let r = [x - 43., bar - 30., 86., 29.];
            b.bg(r, alpha(b.base, 242), 8.);
            b.text(r, clock(at), 13., b.fg, 0, true)
        }
    }
    fn top_bar(&self, b: &mut Paint) {
        let s = &self.ui;
        let fixed = self.lib.prefs["fixedTop"] == true;
        if s.full || (!fixed && !s.top) {
            return;
        }
        // 图片模式的信息按钮已合并到底栏，顶栏不再重复
        let image = self.mode == Mode::Image;
        let bar = [0., 0., s.w, 48.];
        b.bg(
            bar,
            alpha(
                b.base,
                if self.lib.prefs["glass"] != true {
                    255
                } else if !fixed {
                    244
                } else if s.max {
                    147
                } else {
                    105
                },
            ),
            0.,
        );
        b.zone(bar, "move", "");
        b.icon([15., 11., 26., 26.], "brand", false);
        b.text([50., 0., 112., 48.], "览图", 16., b.fg, -1, true);
        b.text(
            [165., 0., s.w - 500., 48.],
            if self.mode == Mode::Image {
                self.image_title()
            } else {
                name(&self.media.path).to_string()
            },
            13.,
            b.soft,
            0,
            false,
        );
        for (i, id, icon, on, tip) in [
            (0, "quit", "close", false, "关闭"),
            (
                1,
                "max",
                if s.max { "restore" } else { "max" },
                false,
                "最大化 / 还原",
            ),
            (2, "min", "min", false, "最小化"),
            (
                3,
                "settings",
                "sliders",
                s.panel == "settings",
                "设置  Ctrl+,",
            ),
            (
                4,
                "theme",
                if b.dark { "sun" } else { "moon" },
                false,
                "切换主题",
            ),
            (5, "pin", "pin", s.pin, "窗口置顶"),
            (6, "info", "info", s.info, "视频信息  I"),
        ] {
            if image && id == "info" {
                continue;
            }
            let x = s.w - 42. - i as f32 * 42. - if i > 2 { 14. } else { 0. };
            b.tool([x, 6., 36., 36.], id, icon, on, tip);
            if id == "settings" && self.sys.newer {
                b.bg([x + 28., 9., 6., 6.], alpha(b.accent, 255), 3.)
            }
        }
    }
}
pub const MODES: [&str; 4] = ["顺序播放", "列表循环", "单个循环", "随机播放"];

impl Player {
    fn floating(&self, b: &mut Paint) {
        let s = &self.ui;
        if let Some((id, lines)) = &s.confirm {
            let w = if lines.len() > 2 { 518. } else { 410. };
            let h = 100. + lines.len() as f32 * 27.;
            let x = (s.w - w) * 0.5;
            let y = (s.h - h) * 0.5;
            b.bg([0., 0., s.w, s.h], 0x00000065, 0.);
            b.zone([0., 0., s.w, s.h], "block", "");
            b.bg(
                [x, y, w, h],
                alpha(if b.dark { 0x202725 } else { 0xfafcfb }, 255),
                15.,
            );
            for (i, line) in lines.iter().enumerate() {
                b.text(
                    [x + 20., y + 16. + 27. * i as f32, w - 40., 26.],
                    *line,
                    if i == 0 { 17. } else { 14. },
                    if i == 0 { b.fg } else { b.soft },
                    -1,
                    i == 0,
                );
            }
            b.btn(
                [x + w - 224., y + h - 51., 92., 32.],
                "confirmNo",
                "取消",
                false,
            );
            b.btn(
                [x + w - 124., y + h - 51., 106., 32.],
                "confirmYes",
                if id == "download" {
                    "同意并启用"
                } else {
                    "确定"
                },
                true,
            )
        } else if let Some(p) = &s.popup {
            let [x, y, w, h] = p.rect;
            b.zone([0., 0., s.w, s.h], "cancel", "");
            b.bg(
                p.rect,
                alpha(if b.dark { 0x27302e } else { 0xfafcfb }, 254),
                12.,
            );
            b.zone(p.rect, "block", "");
            let count = ((h - 12.) / 32.) as usize;
            for (j, (id, t)) in p.choices.iter().enumerate().skip(p.offset).take(count) {
                let r = [x + 6., y + 6. + (j - p.offset) as f32 * 32., w - 12., 31.];
                let on = *id == p.selected;
                if b.hot == id || on {
                    b.bg(r, if on { b.active } else { b.hover }, 7.)
                }
                b.text(
                    [r[0] + 10., r[1], w - 32., r[3]],
                    t,
                    b.fs.min(16.) - 1.,
                    if on { b.accent } else { b.fg },
                    -1,
                    on,
                );
                b.zone(r, id, t)
            }
            if count < p.choices.len() {
                let step = (h - 12.) / p.choices.len() as f32;
                b.bg(
                    [
                        x + w - 5.,
                        y + 6. + p.offset as f32 * step,
                        3.,
                        step * count as f32,
                    ],
                    b.rail,
                    2.,
                )
            }
        } else if let Some((note, _)) = &s.note {
            let width = (note.chars().count() as f32 * 14. + 38.).min(s.w - 44.);
            let r = [(s.w - width) / 2., s.h - 138., width, 34.];
            b.bg(r, 0x101917ef, 11.);
            b.text(r, note, 14., 0xf3faf6, 0, true)
        } else if s.tip_show && s.drag.is_none() {
            let tip = s.hit(s.point).tip;
            if !tip.is_empty() {
                let width = (tip.chars().count() as f32 * 12. + 24.).min(s.w - 28.);
                let x = (s.point[0] - width / 2.).clamp(6., s.w - width - 6.);
                let y = if s.point[1] > 60. {
                    s.point[1] - 40.
                } else {
                    s.point[1] + 24.
                };
                let r = [x, y, width, 28.];
                b.bg(r, 0x101816f5, 7.);
                b.text([x + 8., y, width - 16., 28.], tip, 12., 0xeef7f3, 0, false)
            }
        }
    }
}
impl Render for Player {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.layout(w, cx);
        // 弹簧还在动就预约下一帧；只靠渲染里的 notify 会被丢弃，导致画面停在中间尺寸、移动鼠标才继续跳。
        if self.mode == Mode::Image && self.paint_image() {
            w.request_animation_frame();
        }
        if self.ui.reveal && self.ui.panel == "queue" {
            let mut y = 0.;
            let height = (self.ui.side[3] - 144.).max(1.);
            for r in &self.lib.rows {
                let h = crate::panels::row_height(r, num(&self.lib.prefs, "size") as f32);
                if let Row::File(i, _) = r
                    && self.lib.tab().items[*i] == self.media.path
                {
                    if y < self.ui.scroll || y + h > self.ui.scroll + height {
                        self.ui.scroll = (y - height * 0.4).max(0.)
                    }
                    break;
                }
                y += h;
            }
            self.ui.reveal = false;
        }
        let mut b = Paint::new(self);
        b.zone([0., 0., self.ui.w, self.ui.h], "video", "");
        self.bars(&mut b);
        let card_limit = if self.ui.info && self.media.loaded && self.mode == Mode::Video {
            self.card(&mut b)
        } else {
            0.
        };
        let (limit, request) = if !self.ui.panel.is_empty() {
            self.side(&mut b)
        } else {
            (0., None)
        };
        self.top_bar(&mut b);
        self.floating(&mut b);
        let hits = b.hits;
        let body = b.root;
        if let Some(f) = request
            && !self.busy
            && self.media.waiting.is_none()
            && self.ui.seek.is_none()
        {
            self.busy = self
                .preview
                .send(json!({"value":f,"thumbnail":self.lib.prefs["thumbnails"]}))
                .is_ok()
        }
        let s = &mut self.ui;
        if s.scroll > limit || s.info_scroll > card_limit {
            s.scroll = s.scroll.min(limit);
            s.info_scroll = s.info_scroll.min(card_limit);
            cx.notify()
        }
        s.limit = limit;
        s.info_limit = card_limit;
        s.hits = hits;
        div()
            .id("player")
            .size_full()
            .relative()
            .font_family(field(&self.lib.prefs, "font").to_string())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::down))
            .on_mouse_move(cx.listener(Self::motion))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .on_scroll(cx.listener(Self::wheel))
            .on_drop(cx.listener(|a, paths: &ExternalPaths, w, _cx| {
                let list = paths.paths().to_vec();
                if let Some(first) = image::first_image(&list) {
                    a.open_image(first, w)
                } else {
                    a.scan(list, false)
                }
            }))
            .child(body)
    }
}
