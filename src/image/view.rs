//! 图片模式的界面与交互（顶栏复用主壳，底栏与画布在这里）。
use crate::image::{self, edit, save, zoom};
use crate::*;

impl Player {
    pub fn image_title(&self) -> String {
        self.img
            .path
            .as_ref()
            .map(|p| image::name(p))
            .unwrap_or_default()
    }

    /// 每帧把当前视图画进 FP16 画布；返回弹簧是否还在移动。
    pub fn paint_image(&mut self) -> bool {
        let now = Instant::now();
        let dt = self
            .img
            .last
            .map_or(1. / 60., |t| (now - t).as_secs_f32().clamp(0.001, 0.05));
        self.img.last = Some(now);
        // 解码可能早于首次布局完成，此时视口与缩放都会是无意义的零值。
        let (vw, vh) = self.img.viewport;
        if vw <= 0.
            || vh <= 0.
            || !self.img.target.z.is_finite()
            || self.img.target.z <= 0.
            || !self.img.view.z.is_finite()
        {
            let view = self.img.fit_view((vw, vh), self.ui.dpi.max(1.));
            self.img.view = view;
            self.img.target = view;
            self.img.spring.reset();
        }
        let moving = self.img.spring.step(&mut self.img.view, self.img.target, dt);
        if let (Some(anim), Some(canvas)) = (self.img.anim.as_mut(), self.canvas.as_ref())
            && anim.tick(now, canvas).is_none()
        {
            self.img.anim = None;
        }
        let (vw, vh) = self.img.viewport;
        let dpi = self.ui.dpi.max(1.);
        let (pw, ph) = ((vw * dpi).round() as u32, (vh * dpi).round() as u32);
        if pw == 0 || ph == 0 {
            return moving;
        }
        let begun = match self.canvas.as_mut() {
            Some(canvas) => canvas.begin(pw, ph, dpi),
            None => return moving,
        };
        if let Err(e) = begun {
            let message = format!("画布绘制失败 · {e:#}");
            if self.log.is_some() {
                self.log(json!({"event":"image-begin-error","error":message}));
            }
            self.img.err = Some(message);
            return moving;
        }
        let Some(canvas) = self.canvas.as_mut() else {
            return moving;
        };
        let bitmap = self
            .img
            .anim
            .as_ref()
            .and_then(|a| a.current.as_ref())
            .or(self.img.bitmap.as_ref());
        if let Some(bitmap) = bitmap {
            canvas.photo(
                bitmap,
                (vw / 2. + self.img.view.x, vh / 2. + self.img.view.y),
                self.img.view.z,
                self.img.turn,
            );
        }
        let _ = canvas.end();
        moving || self.img.anim.is_some()
    }

    pub fn zoom_image(&mut self, steps: f32) {
        let mut target = self.img.view;
        target.zoom(steps, zoom::MIN, zoom::MAX);
        self.img.target = target;
        self.img.fit = false;
    }

    pub fn image_fit(&mut self) {
        self.img.fit = true;
        let (vw, vh) = self.img.viewport;
        self.img.target = self.img.fit_view((vw, vh), self.ui.dpi.max(1.));
    }

    pub fn image_actual(&mut self) {
        self.img.fit = false;
        // 一源像素对应一个物理像素才是真正的 1:1，逻辑坐标要除以屏幕缩放。
        self.img.target = zoom::View {
            x: 0.,
            y: 0.,
            z: 1. / self.ui.dpi.max(1.),
        };
    }

    /// 按百分比缩放到指定倍率，保持画面中心不漂移。
    pub fn image_zoom_to(&mut self, percent: f32) {
        let z = (percent.max(1.) / 100. / self.ui.dpi.max(1.)).clamp(zoom::MIN, zoom::MAX);
        let base = if self.img.view.z.is_finite() && self.img.view.z > 0. {
            self.img.view.z
        } else {
            z
        };
        let ratio = z / base;
        self.img.target = zoom::View {
            x: self.img.view.x * ratio,
            y: self.img.view.y * ratio,
            z,
        };
        self.img.fit = false;
    }

    pub fn image_zoom_percent(&self) -> f32 {
        let z = if self.img.view.z.is_finite() && self.img.view.z > 0. {
            self.img.view.z
        } else {
            1. / self.ui.dpi.max(1.)
        };
        z * self.ui.dpi.max(1.) * 100.
    }

    /// 缩放滑条的归一化位置，与滚轮共用 0.02 – 64 的缩放区间。
    pub fn image_zoom_slider(&self) -> f32 {
        let z = if self.img.view.z.is_finite() && self.img.view.z > 0. {
            self.img.view.z
        } else {
            1. / self.ui.dpi.max(1.)
        };
        ((z / zoom::MIN).ln() / (zoom::MAX / zoom::MIN).ln()).clamp(0., 1.)
    }

    /// 由滑条位置还原为缩放比例（逻辑像素 / 源像素）。
    pub fn image_zoom_scale(&self, t: f32) -> f32 {
        (zoom::MIN * (zoom::MAX / zoom::MIN).powf(t)).clamp(zoom::MIN, zoom::MAX)
    }

    pub fn image_bars(&self, b: &mut Paint) {
        let s = &self.ui;
        let (w, h) = (s.w, s.h);
        let solid = self.lib.prefs["glass"] != true;
        let loaded = self.img.photo.is_some() && self.img.err.is_none() && !self.img.loading;
        // 画布是独立窗口，已加载时不要再铺不透明底色，否则玻璃关闭会把图片整块盖住。
        let shade = alpha(
            b.base,
            if loaded {
                0
            } else if solid {
                255
            } else if s.max {
                158
            } else {
                133
            },
        );
        b.bg([0., 0., w, h], shade, 0.);
        if loaded {
            // 画布占满内容区：底部留出控制栏，其余地方让图片透出玻璃
            b.zone([0., 0., w, h - 88.], "video", "");
        }
        if let Some(editor) = &self.img.editor {
            self.edit_overlay(b, editor);
            self.edit_bar(b, editor);
            return;
        }
        if let Some(text) = self
            .img
            .err
            .as_ref()
            .map(|e| format!("无法显示这张图片 · {e}"))
            .or_else(|| self.img.loading.then(|| "正在解码…".into()))
        {
            self.image_status(b, &text);
        }
        if !s.visible() {
            return;
        }
        let bar = h - 88.;
        b.bg(
            [0., bar, w, 88.],
            if s.full { alpha(b.base, 233) } else { shade },
            0.,
        );
        b.zone([0., bar, w, 88.], "block", "");
        let y = bar + 50.;
        for (i, id, icon, tip) in [
            (0, "iprev", "prev", "上一张  ←"),
            (1, "inext", "next", "下一张  →"),
        ] {
            b.tool([17. + i as f32 * 40., y - 17., 34., 34.], id, icon, false, tip);
        }
        let percent = self.image_zoom_percent();
        b.btn(
            [112., y - 17., 68., 32.],
            "ifit",
            format!("{percent:.0}% ▾"),
            self.img.fit,
        );
        b.btn([190., y - 17., 34., 34.], "izoomout", "−", false);
        b.slider(
            [232., y - 14., (w - 700.).max(80.), 28.],
            "sl:zoom",
            self.image_zoom_slider(),
        );
        b.btn([238. + (w - 700.).max(80.), y - 17., 34., 34.], "izoomin", "+", false);
        let right = w - 24.;
        b.btn(
            [right - 268., y - 17., 62., 32.],
            "iactual",
            "1:1",
            !self.img.fit,
        );
        b.btn([right - 202., y - 17., 62., 32.], "ifitb", "适应", self.img.fit);
        b.tool([right - 96., y - 17., 34., 34.], "irotate", "rotate", false, "顺时针旋转  R");
        b.tool([right - 58., y - 17., 34., 34.], "iedit", "grid", false, "编辑  E");
        b.tool([right - 20., y - 17., 34., 34.], "info", "info", s.info, "图片信息  I");
        if s.info || self.img.err.is_some() {
            self.image_card(b);
        }
    }

    fn canvas_top(&self) -> f32 {
        if self.lib.prefs["fixedTop"] == true && !self.ui.full {
            48.
        } else {
            0.
        }
    }

    /// 源图左上角在窗口逻辑坐标中的位置与尺寸（含顶栏偏移）。
    fn edit_frame(&self) -> edit::Rect {
        let (vw, vh) = self.img.viewport;
        let (w, h) = self.img.dims();
        let (w, h) = if self.img.turn % 2 == 1 { (h, w) } else { (w, h) };
        let z = self.img.view.z;
        edit::Rect(
            vw / 2. + self.img.view.x - w * z / 2.,
            vh / 2. + self.img.view.y - h * z / 2. + self.canvas_top(),
            w * z,
            h * z,
        )
    }

    fn image_status(&self, b: &mut Paint, text: &str) {
        let (w, h) = (self.ui.w, self.ui.h);
        let width = (w - 120.).clamp(200., 520.);
        let r = [(w - width) / 2., (h - 88.) / 2. - 22., width, 44.];
        b.bg(r, alpha(0x101816, 232), 12.);
        b.text(
            [r[0] + 12., r[1], width - 24., 44.],
            text.to_owned(),
            b.fs,
            0xeef7f3,
            0,
            false,
        );
    }

    fn edit_overlay(&self, b: &mut Paint, e: &edit::Editor) {
        let f = self.edit_frame();
        // 选区是源图像素，必须按当前缩放比映射到界面，否则选框会整体偏大偏右。
        let r = e.selection.rect(f, self.img.view.z);
        let (fx, fy) = (f.0, f.1);
        let (x, y, rw, rh) = (r.0, r.1, r.2, r.3);
        for [mx, my, mw, mh] in [
            [fx, fy, f.2, y - fy],
            [fx, y + rh, f.2, (fy + f.3 - y - rh).max(0.)],
            [fx, y, x - fx, rh],
            [x + rw, y, (fx + f.2 - x - rw).max(0.), rh],
        ] {
            if mw > 0. && mh > 0. {
                b.bg([mx, my, mw, mh], alpha(0x000000, 118), 0.);
            }
        }
        let line = alpha(b.accent, 235);
        for [lx, ly, lw, lh] in [
            [x, y, rw, 1.],
            [x, y + rh - 1., rw, 1.],
            [x, y, 1., rh],
            [x + rw - 1., y, 1., rh],
        ] {
            b.bg([lx, ly, lw, lh], line, 0.);
        }
        for (cx, cy) in [(x, y), (x + rw, y), (x, y + rh), (x + rw, y + rh)] {
            b.bg([cx - 4., cy - 4., 8., 8.], line, 2.);
        }
        let (cw, ch) = e.selection.size();
        let label = format!("{cw} × {ch}");
        let tw = 14. + label.chars().count() as f32 * (b.fs - 2.);
        let ly = (y - 28.).max(self.canvas_top() + 6.);
        b.bg([x, ly, tw, 22.], alpha(0x101816, 228), 6.);
        b.text([x + 7., ly, tw - 14., 22.], label, b.fs - 2., 0xeef7f3, 0, false);
    }

    fn edit_bar(&self, b: &mut Paint, e: &edit::Editor) {
        let s = &self.ui;
        let (w, h) = (s.w, s.h);
        let bar = h - 88.;
        b.bg([0., bar, w, 88.], if s.full { alpha(b.base, 233) } else { alpha(b.base, 246) }, 0.);
        b.zone([0., bar, w, 88.], "block", "");
        // 上排：裁剪比例按可用宽度均分，窄窗口下不会挤到操作按钮上
        let presets = [
            ("ir0", 0usize, "自由"),
            ("ir1", 1, "1:1"),
            ("ir2", 2, "4:3"),
            ("ir6", 6, "16:9"),
            ("ir7", 7, "9:16"),
            ("ir4", 4, "3:2"),
        ];
        let (pad, gap) = (17., 6.);
        let n = presets.len() as f32;
        let cw = ((w - pad * 2. - gap * (n - 1.)) / n).min(78.);
        for (i, (id, index, text)) in presets.into_iter().enumerate() {
            b.btn(
                [pad + i as f32 * (cw + gap), bar + 8., cw, 28.],
                id,
                text,
                e.ratio == index,
            );
        }
        // 下排：左侧取消 / 旋转 / 重置，右侧选区尺寸与保存
        let y = bar + 52.;
        b.btn([pad, y - 17., 74., 34.], "icancel", "取消", false);
        b.btn([pad + 80., y - 17., 76., 34.], "irot", "旋转 90°", false);
        b.btn([pad + 162., y - 17., 62., 34.], "ireset", "重置", false);
        let right = w - 20.;
        b.btn([right - 96., y - 17., 96., 34.], "isave", "保存", true);
        b.btn([right - 196., y - 17., 92., 34.], "isaveas", "另存为", false);
        let (sw, sh) = e.selection.size();
        let x = pad + 236.;
        let space = right - 204. - x;
        if space > 90. {
            b.text(
                [x, y - 17., space, 34.],
                format!("{sw} × {sh}"),
                b.fs - 1.,
                b.soft,
                2,
                false,
            );
        }
    }

    pub fn image_edit(&mut self) {
        let (w, h) = self.img.dims();
        if w <= 0. || h <= 0. {
            return;
        }
        if self.img.anim.is_some() {
            self.toast("动图暂不支持编辑");
            return;
        }
        self.img.editor = Some(edit::Editor::new(w as u32, h as u32, self.img.turn));
        self.img.pan = None;
        self.ui.info = false;
        self.img.fit = true;
        let (vw, vh) = self.img.viewport;
        self.img.target = self.img.fit_view((vw, vh), self.ui.dpi.max(1.));
    }

    pub fn editor_rotate(&mut self, step: i32) {
        if let Some(editor) = &mut self.img.editor {
            editor.rotate(step);
        }
        self.img.turn = (self.img.turn + step).rem_euclid(4);
        self.img.fit = true;
        let (vw, vh) = self.img.viewport;
        self.img.target = self.img.fit_view((vw, vh), self.ui.dpi.max(1.));
    }

    pub fn export_image(&mut self, save_as: bool) {
        let Some(editor) = self.img.editor.as_ref() else {
            return;
        };
        let Some(source) = self.img.path.clone() else {
            return;
        };
        let (crop, turn) = (editor.selection, self.img.turn);
        let target = if save_as {
            let name = source
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "图片.png".into());
            let Some(path) = rfd::FileDialog::new()
                .set_title("另存为")
                .set_file_name(&name)
                .add_filter("PNG", &["png"])
                .add_filter("JPEG", &["jpg", "jpeg"])
                .add_filter("WebP", &["webp"])
                .add_filter("GIF", &["gif"])
                .add_filter("BMP", &["bmp"])
                .add_filter("TIFF", &["tif", "tiff"])
                .add_filter("ICO 图标", &["ico"])
                .save_file()
            else {
                return;
            };
            // 没写扩展名时按 PNG 保存，避免出现不支持此输出格式
            if save::format(&path).is_some() {
                path
            } else {
                path.with_extension("png")
            }
        } else {
            source.clone()
        };
        let Ok(meta) = fs::metadata(&source) else {
            self.toast("无法读取原图信息");
            return;
        };
        let Ok(original) = save::stamp(&meta) else {
            self.toast("无法检查原图修改时间");
            return;
        };
        let job = save::Export {
            source,
            original,
            target,
            turn,
            crop,
        };
        match job.start() {
            Ok(Some(rx)) => self.img.saving = Some(rx),
            Ok(None) => {}
            Err(e) => self.toast(format!("无法开始保存 · {e:#}")),
        }
    }

    pub fn poll_saving(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(rx) = &self.img.saving else {
            return;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(anyhow::anyhow!("保存线程已停止")),
            Ok(result) => result,
        };
        self.img.saving = None;
        match result {
            Ok(path) => {
                self.toast(format!("已保存 {}", image::name(&path)));
                self.img.editor = None;
                self.open_image(path, w);
            }
            Err(e) => self.toast(format!("保存失败，原图未修改 · {e:#}")),
        }
        cx.notify();
    }

    fn image_card(&self, b: &mut Paint) {
        let (dw, dh) = self.img.dims();
        let ext = self
            .img
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().to_ascii_uppercase())
            .unwrap_or_default();
        let size = if self.img.bytes >= 1048576 {
            format!("{:.1} MB", self.img.bytes as f32 / 1048576.)
        } else {
            format!("{:.0} KB", self.img.bytes as f32 / 1024.)
        };
        let mut lines: Vec<(String, String)> = vec![
            ("尺寸".into(), format!("{dw:.0} × {dh:.0}")),
            ("格式".into(), ext),
            ("大小".into(), size),
        ];
        let d = &self.img.details;
        if !d.camera.is_empty() {
            lines.push(("相机".into(), d.camera.clone()));
        }
        if !d.exposure.is_empty() {
            lines.push(("曝光".into(), d.exposure.clone()));
        }
        for (k, v) in &d.rows {
            lines.push(((*k).to_owned(), v.clone()));
        }
        if !d.modified.is_empty() {
            lines.push(("修改时间".into(), d.modified.clone()));
        }
        if let Some(e) = &self.img.err {
            lines.push(("错误".into(), e.clone()));
        } else if self.img.loading {
            lines.push(("状态".into(), "正在解码…".into()));
        }
        let limit = ((self.ui.h - 140.) / 26.).max(3.) as usize;
        let shown = lines.len().min(limit);
        let width = 268.;
        let height = 16. + 26. * shown as f32;
        let r = [13., 13. + self.canvas_top(), width, height];
        b.bg(r, alpha(if b.dark { 0x121615 } else { 0xf4fbf7 }, 218), 12.);
        b.zone(r, "block", "");
        for (i, (k, v)) in lines.iter().take(shown).enumerate() {
            let y = r[1] + 8. + i as f32 * 26.;
            b.text([r[0] + 12., y, 62., 26.], k.clone(), b.fs - 1., b.soft, -1, false);
            b.text(
                [r[0] + 74., y, width - 86., 26.],
                v.clone(),
                b.fs - 1.,
                b.fg,
                -1,
                false,
            );
        }
    }

    pub fn image_wheel(&mut self, steps: f32) -> bool {
        if self.mode != Mode::Image {
            return false;
        }
        self.zoom_image(steps * 1.35);
        true
    }

    pub fn image_down(&mut self, pt: [f32; 2], id: &str) -> bool {
        if self.mode != Mode::Image {
            return false;
        }
        match id {
            "video" => {
                let frame = self.edit_frame();
                let z = self.img.view.z;
                if let Some(editor) = &mut self.img.editor {
                    editor.press(frame, z, (pt[0], pt[1]));
                    return true;
                }
                self.img.pan = Some((pt, [self.img.view.x, self.img.view.y]));
                true
            }
            _ => false,
        }
    }

    pub fn image_motion(&mut self, pt: [f32; 2], cx: &mut Context<Self>) -> bool {
        if self.img.editor.is_some() {
            let frame = self.edit_frame();
            let z = self.img.view.z;
            if let Some(editor) = &mut self.img.editor {
                editor.update(frame, z, (pt[0], pt[1]));
            }
            cx.notify();
            return true;
        }
        let Some((start, base)) = self.img.pan else {
            return false;
        };
        let dx = pt[0] - start[0];
        let dy = pt[1] - start[1];
        self.img.view.x = base[0] + dx;
        self.img.view.y = base[1] + dy;
        self.img.target = self.img.view;
        self.img.spring.reset();
        cx.notify();
        true
    }

    pub fn image_up(&mut self) {
        if let Some(editor) = &mut self.img.editor {
            editor.release();
        }
    }

    pub fn image_key(&mut self, k: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.mode != Mode::Image {
            return false;
        }
        if self.img.editor.is_some() {
            match k {
                "Escape" => self.img.editor = None,
                "r" | "R" => self.editor_rotate(1),
                "Enter" | "Ctrl+S" => self.export_image(false),
                "Ctrl+Shift+S" => self.export_image(true),
                "=" | "+" | "Ctrl+=" => self.zoom_image(1.),
                "-" | "Ctrl+-" => self.zoom_image(-1.),
                _ => return false,
            }
            cx.notify();
            return true;
        }
        match k {
            "ArrowLeft" | "PageUp" => self.step_image(-1, w, cx),
            "ArrowRight" | "PageDown" => self.step_image(1, w, cx),
            "0" | "Ctrl+0" => self.image_fit(),
            "1" | "Ctrl+1" => self.image_actual(),
            "=" | "+" | "Ctrl+=" => self.zoom_image(1.),
            "-" | "Ctrl+-" => self.zoom_image(-1.),
            "r" | "R" => self.editor_rotate(1),
            "e" | "E" => {
                self.image_edit();
            }
            "Ctrl+O" => {
                let dir = self
                    .img
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.choose("image", dir);
            }
            "i" | "I" => self.ui.info = !self.ui.info,
            "s" | "S" => self.ui.panel = if self.ui.panel == "settings" { String::new() } else { "settings".into() },
            "d" | "D" => self.change("dark", json!(self.lib.prefs["dark"] != true), w),
            _ => return false,
        }
        cx.notify();
        true
    }

    pub fn image_act(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.mode != Mode::Image {
            return false;
        }
        // 只有 ir0 / ir1 这类比例预设才按预设处理，irot / irotate / ireset 走下面的分支
        if let Some(i) = id.strip_prefix("ir").and_then(|i| i.parse::<usize>().ok())
            && let Some(editor) = self.img.editor.as_mut()
        {
            editor.preset(i);
            cx.notify();
            return true;
        }
        if let Some(percent) = id.strip_prefix("izoom:").and_then(|p| p.parse::<f32>().ok()) {
            self.ui.popup = None;
            self.image_zoom_to(percent);
            cx.notify();
            return true;
        }
        match id {
            "iprev" => self.step_image(-1, w, cx),
            "inext" => self.step_image(1, w, cx),
            "izoomin" => self.zoom_image(1.),
            "izoomout" => self.zoom_image(-1.),
            "ifit" => {
                // 百分比按钮：弹出常用倍率
                let list = [25., 50., 100., 150., 200., 300.]
                    .into_iter()
                    .map(|p| (format!("izoom:{p}"), format!("{p:.0}%")))
                    .collect();
                let selected = format!("izoom:{:.0}", self.image_zoom_percent());
                self.popup(list, selected, 168.);
            }
            "ifitb" => self.image_fit(),
            "iactual" => self.image_actual(),
            "irotate" => self.editor_rotate(1),
            "iedit" => self.image_edit(),
            "icancel" => self.img.editor = None,
            "irot" => self.editor_rotate(1),
            "ireset" => {
                if let Some(editor) = &mut self.img.editor {
                    editor.reset();
                }
            }
            "isave" => self.export_image(false),
            "isaveas" => self.export_image(true),
            _ => return false,
        }
        cx.notify();
        true
    }
}
