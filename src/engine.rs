use super::*;
impl Player {
    pub fn send(&self, v: Value) {
        let _ = self.tx.send(v);
    }
    pub fn log(&mut self, v: Value) {
        if let Some(f) = &mut self.log {
            let _ = writeln!(
                f,
                "{}",
                json!({"ms":self.start.elapsed().as_millis(),"data":v})
            );
        }
    }
    pub fn toast(&mut self, text: impl Into<String>) {
        self.ui.note = Some((text.into(), Instant::now()))
    }
    pub fn config(&self) {
        let mut p = self.lib.prefs.clone();
        p["displayHz"] = json!(placement::hz(self.hwnd));
        self.send(json!({"op":"config","value":p}))
    }
    pub fn check_updates(&mut self) {
        if !self.sys.checking {
            self.sys.checking = true;
            update::check(Proxy(self.push.clone()))
        }
    }
    pub fn close(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.browser.picker = None;
        self.browser.jobs.clear();
        look::cloak(self.hwnd, true);
        if let Some(d) = &self.sys.download {
            d.cancel()
        }
        self.save("");
        self.log(json!({"event":"finish","glass":look::status(self.hwnd),"sequence":rf_glass::present_seq(self.hwnd)}));
        self.send(json!({"op":"quit"}));
    }
    fn remember(&mut self) {
        let m = &self.media;
        if m.loaded
            && let Some(h) = self
                .lib
                .history
                .iter_mut()
                .find(|h| h.path == m.path && h.opened == m.opened)
        {
            h.pos = if m.ended { 0. } else { m.pos };
            h.duration = m.dur;
            h.finished = m.ended;
        }
    }
    pub fn save(&mut self, edited: &str) {
        self.remember();
        if !self.ui.full && self.lib.primary {
            placement::capture(self.hwnd, &mut self.lib.state["window"])
        }
        if let Err(e) = self.lib.commit(edited) {
            self.toast(format!("保存设置失败 · {e}"))
        }
        self.saved = Instant::now();
        self.dirty = false
    }
    pub fn play(&mut self, file: String, start: Option<f64>, paused: bool, w: &mut Window) {
        if file.is_empty() {
            return;
        }
        if image::is_image(Path::new(&file)) {
            self.open_image(PathBuf::from(&file), w);
            return;
        }
        self.remember();
        self.ui.seek = None;
        self.ui.drag = None;
        if self.mode != Mode::Video {
            self.mode = Mode::Video;
            self.img.pan = None;
            unsafe {
                SetWindowPos(
                    self.picture as _,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
        let old = self.lib.history.iter().find(|h| key(&h.path) == key(&file));
        let dur = old.map_or(0., |h| h.duration);
        let pos = start.unwrap_or_else(|| {
            old.filter(|h| {
                self.lib.prefs["resume"] == true && h.pos >= 2. && h.pos < h.duration - 2.
            })
            .map_or(0., |h| h.pos)
        });
        self.lib.playing = self.lib.locate(&file);
        if let Some(i) = self.lib.playing {
            self.lib.tabs[i].reveal(&file);
            if i == self.lib.sel {
                self.lib.refresh();
                self.ui.reveal = true
            }
        }
        self.media = Media {
            path: file.clone(),
            pos,
            dur,
            paused,
            ..Default::default()
        };
        self.samples = Default::default();
        self.ui.info_scroll = 0.;
        self.ui.note = None;
        w.set_window_title(&format!("{} · 览图 0.0.1", name(&file)));
        self.send(json!({"op":"play","value":file,"start":pos,"paused":paused}));
        if start.is_none() && pos > 0. {
            self.toast(format!("从 {} 继续播放", clock(pos)))
        }
    }
    pub fn stop(&mut self, w: &mut Window) {
        self.remember();
        self.send(json!({"op":"stop"}));
        self.media = Media::default();
        self.ui.info = false;
        self.samples = Default::default();
        if self.ui.full {
            w.toggle_fullscreen()
        }
        w.set_window_title("览图 0.0.1");
        self.save("")
    }
    pub fn skip(&mut self, d: isize, auto: bool, w: &mut Window) {
        let list = self.lib.list();
        let n = list.len();
        if n == 0 {
            return;
        }
        let mode = self.lib.prefs["mode"].as_u64().unwrap_or_default();
        let i = list.iter().position(|p| *p == self.media.path);
        let next = if let Some(i) = i {
            if auto && mode == 0 && i + 1 == n {
                return;
            }
            if auto && mode == 2 {
                i
            } else if mode == 3 && n > 1 {
                (i + 1 + now() as usize % (n - 1)) % n
            } else {
                (i as isize + d).rem_euclid(n as isize) as usize
            }
        } else if auto {
            return;
        } else if d < 0 {
            n - 1
        } else {
            0
        };
        self.play(list[next].clone(), auto.then_some(0.), false, w)
    }
    pub fn seek(&mut self, t: f64, fast: bool, delta: f64) {
        let auto = self.lib.prefs["seekMode"] == "auto";
        let m = &mut self.media;
        if !m.loaded || m.dur <= 0. {
            return;
        }
        let end = (m.dur - 0.05).max(0.);
        m.pos = t.clamp(0., end);
        m.ended = false;
        if m.waiting.is_some() {
            m.queued = Some((m.pos, fast));
            return;
        }
        m.refine = fast && auto && delta == 0.;
        let rel = delta != 0. && m.pos > 0. && m.pos < end;
        self.ticket += 1;
        m.waiting = Some((self.ticket, Instant::now()));
        let value = if rel { delta } else { m.pos };
        self.send(json!({"op":if rel{"jump"}else{"seek"},"value":value,"ticket":self.ticket,"mode":if fast{"fast"}else{"exact"}}))
    }
    fn seek_done(&mut self) {
        self.media.waiting = None;
        if let Some((t, fast)) = self.media.queued.take() {
            self.seek(t, fast, 0.)
        }
    }
    fn import(&mut self, result: Import, w: &mut Window) {
        self.ui.confirm = None;
        let Import {
            groups,
            subs,
            append,
            skipped,
        } = result;
        self.ui.popup = None;
        let mut first = None;
        let mut count = 0;
        let mut group = false;
        for (root, paths) in groups {
            if paths.is_empty() {
                continue;
            }
            let idx = if !root.is_empty() {
                group = true;
                self.lib
                    .tabs
                    .iter()
                    .position(|t| key(&t.root) == key(&root))
                    .unwrap_or_else(|| {
                        self.lib.tabs.push(Tab {
                            root: root.clone(),
                            ..Default::default()
                        });
                        self.lib.tabs.len() - 1
                    })
            } else if append {
                self.lib.sel
            } else {
                let idx = self
                    .lib
                    .tabs
                    .iter()
                    .position(|t| {
                        (!self.lib.primary || !t.root.is_empty())
                            && paths.iter().all(|s| t.items.contains(s))
                    })
                    .unwrap_or(0);
                if idx == 0 && self.lib.primary {
                    self.lib.tabs[0].items.clear()
                }
                idx
            };
            let tab = &mut self.lib.tabs[idx];
            let before = tab.items.len();
            let target = paths[0].clone();
            if !root.is_empty() && before == 0 {
                tab.items = paths;
            } else if !root.is_empty() {
                // Reimported folders normally contain every previous entry.
                // Adopt the worker's sorted sequence without a second UI-thread sort.
                let keys = paths
                    .iter()
                    .map(|s| key(s))
                    .collect::<std::collections::HashSet<_>>();
                if tab.items.iter().all(|s| keys.contains(&key(s))) {
                    tab.items = paths;
                } else {
                    tab.add(paths);
                }
            } else {
                tab.add(paths);
            }
            count += tab.items.len().saturating_sub(before);
            let file = if root.is_empty() {
                tab.items
                    .iter()
                    .find(|s| key(s) == key(&target))
                    .cloned()
                    .unwrap_or(target)
            } else {
                tab.items[0].clone()
            };
            if before == 0 {
                tab.reveal(&file)
            }
            if first.is_none() {
                first = Some((idx, file))
            }
        }
        if let Some((i, file)) = first {
            self.lib.select(i);
            self.ui.scroll = 0.;
            if group || append {
                self.panel("queue")
            } else if self.ui.panel == "history" {
                self.panel("")
            }
            if !append || self.media.path.is_empty() {
                self.play(file, None, false, w)
            } else {
                self.toast(format!("已添加 {count} 个视频"))
            }
            self.save("")
        } else if subs.is_empty() {
            self.toast("没有找到可播放的视频")
        }
        if skipped > 0 {
            self.toast(format!(
                "新增 {count} 个视频，跳过 {skipped} 个无法读取的项目"
            ));
        }
        for s in subs {
            if self.media.path.is_empty() {
                self.toast("请先打开视频");
                continue;
            }
            if !self.media.subtitles.contains(&s) {
                if self.media.loaded {
                    self.send(json!({"op":"subfile","value":s}))
                }
                self.media.subtitles.push(s)
            }
        }
    }
    fn tick(&mut self, v: Value, w: &mut Window) -> bool {
        if !self.media.loaded {
            return false;
        }
        if (self.ui.info || self.log.is_some()) && self.last_info.elapsed().as_secs_f32() > 1.5 {
            self.send(json!({"op":"info"}));
            self.last_info = Instant::now()
        }
        let m = &mut self.media;
        if m.waiting.is_some() {
            return false;
        }
        if m.tick == v && m.paused {
            return false;
        }
        if !field(&v, "time-pos").is_empty() {
            m.pos = num(&v, "time-pos")
        }
        if num(&v, "duration") > 0. {
            m.dur = num(&v, "duration")
        }
        m.paused = v["pause"] == "yes";
        let end = v["eof-reached"] == "yes";
        let advance = end && !m.ended;
        m.ended = end;
        m.tick = v;
        self.dirty = true;
        self.remember();
        if advance {
            self.save("");
            self.skip(1, true, w)
        }
        !self.ui.full || self.ui.visible() || self.ui.info
    }
    fn clock_event(&mut self) -> bool {
        let mut redraw = self.poll_files();
        if self.ui.full
            && !self.ui.visible()
            && self
                .ui
                .last_move
                .is_some_and(|t| t.elapsed().as_millis() > 1200)
        {
            unsafe {
                if GetForegroundWindow() == self.hwnd as _ {
                    SetCursor(std::ptr::null_mut());
                }
            }
            self.ui.last_move = None;
        }
        let state = match rf_glass::state(self.hwnd) {
            rf_glass::GlassState::Starting => 1,
            rf_glass::GlassState::Running => 2,
            rf_glass::GlassState::Off => 0,
            _ => 3,
        };
        if self.ui.glass_state != state {
            self.ui.glass_state = state;
            redraw = true
        }
        if self.dirty && self.saved.elapsed().as_secs_f32() > 2.5 && self.ui.drag.is_none() {
            self.save("")
        }
        if self
            .media
            .waiting
            .is_some_and(|(_, t)| t.elapsed().as_secs_f32() > 2.5)
        {
            self.seek_done();
            redraw = true
        }
        if self
            .ui
            .note
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed().as_secs_f32() > 2.6)
        {
            self.ui.note = None;
            redraw = true
        }
        if self.ui.wake.is_some_and(|t| t.elapsed().as_secs_f32() > 2.)
            && self.ui.panel.is_empty()
            && self.ui.popup.is_none()
            && self.ui.drag.is_none()
        {
            self.ui.wake = None;
            redraw = true
        }
        if !self.ui.tip_show
            && self
                .ui
                .tip_since
                .is_some_and(|t| t.elapsed().as_millis() > 560)
        {
            self.ui.tip_show = true;
            redraw = true
        }
        if self.ui.top
            && self
                .ui
                .top_since
                .is_some_and(|t| t.elapsed().as_secs_f32() > 1.2)
        {
            unsafe {
                let mut pt = Default::default();
                GetCursorPos(&mut pt);
                windows_sys::Win32::Graphics::Gdi::ScreenToClient(self.hwnd as _, &mut pt);
                if pt.y < 0
                    || pt.y as f32 > self.ui.dpi * 52.
                    || pt.x < 0
                    || pt.x as f32 > self.ui.w * self.ui.dpi
                {
                    self.ui.top = false;
                    redraw = true
                }
            }
        }
        redraw
    }
    pub fn receive(&mut self, msg: Msg, w: &mut Window, cx: &mut Context<Self>) {
        match msg {
            Msg::Closed => {
                if !self.closing && !self.sys.warning.is_empty() {
                    rfd::MessageDialog::new()
                        .set_title("览图")
                        .set_description(&self.sys.warning)
                        .set_level(rfd::MessageLevel::Error)
                        .show();
                }
                rf_glass::detach(self.hwnd);
                w.remove_window();
                cx.quit();
                return;
            }
            _ if self.closing => return,
            Msg::Clock => {
                if !self.clock_event() {
                    return;
                }
                self.poll_saving(w, cx);
            }
            Msg::Open(paths) => {
                unsafe {
                    if IsIconic(self.hwnd as _) != 0 {
                        ShowWindow(self.hwnd as _, SW_RESTORE);
                    }
                }
                w.activate_window();
                if let Some(first) = image::first_image(&paths) {
                    self.open_image(first, w)
                } else if !paths.is_empty() {
                    self.scan(paths, false)
                }
            }
            Msg::Scanned(id, result) => {
                if self.browser.jobs.remove(&id).is_none() {
                    return;
                }
                match result {
                    Ok(import) => {
                        if self.log.is_some() {
                            self.log(json!({"event":"import","count":import.groups.iter().map(|g|g.1.len()).sum::<usize>(),"skipped":import.skipped}))
                        }
                        self.import(import, w)
                    }
                    Err(e) => self.toast(format!("导入失败 · {e}")),
                }
            }
            Msg::Chosen(id, files) => {
                if self.browser.picker.as_ref().map(|p| p.id) != Some(id) {
                    return;
                }
                self.browser.picker = None;
                if self.log.is_some() {
                    self.log(json!({"event":"picker","error":files.as_ref().err().map(|e|format!("{e:#}"))}))
                }
                match files {
                    Ok(files) => self.picked(files, w, cx),
                    Err(e) => self.toast(format!("系统选择失败 · {e}")),
                }
            }
            Msg::Backdrop(samples) => {
                self.samples = samples;
                self.update_images(w, cx)
            }
            Msg::Picture(serial, files, result) => {
                self.receive_picture(serial, files, result, w, cx)
            }
            Msg::Send(v) => {
                if self.log.is_some() && v["event"] != "preview" {
                    self.log(v.clone())
                }
                match field(&v, "event") {
                    "preview" => {
                        self.busy = false;
                        let path = field(&v, "path").to_string();
                        let mut meta = v;
                        let pic = preview_image(&meta);
                        meta["pixels"] = Value::Null;
                        self.lru.retain(|p| p != &path);
                        self.lru.push_back(path.clone());
                        if let Some((_, Some(old))) = self.cache.insert(path, (meta, pic)) {
                            cx.drop_image(old, Some(w))
                        }
                        if self.lru.len() > 150
                            && let Some(old) = self.lru.pop_front()
                            && let Some((_, Some(pic))) = self.cache.remove(&old)
                        {
                            cx.drop_image(pic, Some(w))
                        }
                    }
                    "loaded" => {
                        let m = &mut self.media;
                        if key(field(&v, "path")) != key(&m.path) {
                            return;
                        }
                        m.loaded = true;
                        m.opened = now();
                        self.lib.history.retain(|h| key(&h.path) != key(&m.path));
                        self.lib.history.insert(
                            0,
                            Seen {
                                path: m.path.clone(),
                                opened: m.opened,
                                pos: m.pos,
                                duration: m.dur,
                                finished: false,
                            },
                        );
                        let tracks = std::mem::take(&mut m.restore_tracks);
                        for s in &self.media.subtitles {
                            self.send(json!({"op":"subfile","value":s}))
                        }
                        for (op, value) in tracks {
                            self.send(json!({"op":op,"value":value}))
                        }
                        self.save("");
                    }
                    "seekReady" => {
                        if v["ticket"] == self.ticket && self.media.waiting.is_some() {
                            // A keyframe may be many seconds away on long-GOP streams. Refine only
                            // the last seek, only in auto mode, and never recurse on exact completion.
                            if self.media.refine
                                && self.media.queued.is_none()
                                && let Ok(actual) = field(&v, "pos").parse::<f64>()
                                && (self.media.pos - actual).abs() > 1.5
                            {
                                self.media.queued = Some((self.media.pos, false))
                            }
                            self.seek_done()
                        }
                    }
                    "tick" => {
                        if !self.tick(v, w) {
                            return;
                        }
                    }
                    "info" => {
                        if self.media.loaded
                            && key(field(&v["data"], "path")) == key(&self.media.path)
                        {
                            self.media.info = v["data"].clone()
                        }
                    }
                    "update" => {
                        self.sys.checking = false;
                        self.sys.status = field(&v, "text").into();
                        self.sys.newer = v["newer"] == true;
                        if self.sys.newer {
                            self.toast(self.sys.status.clone())
                        }
                    }
                    "vfgProgress" => {
                        self.sys.percent =
                            (100. * num(&v, "done") / num(&v, "total").max(1.)) as u64
                    }
                    "vfgDone" => {
                        self.sys.download = None;
                        self.sys.installed = v["ok"] == true;
                        if self.sys.installed {
                            self.change("vfg", json!(true), w);
                            self.toast("VFG 已安装并开启")
                        } else {
                            self.toast(field(&v, "text"))
                        }
                    }
                    "warning" | "fatal" | "error" | "vfgFailed" => {
                        let text = field(&v, "text").to_owned();
                        if v["op"] == "play" {
                            self.stop(w)
                        }
                        if matches!(field(&v, "op"), "jump" | "seek") {
                            self.seek_done()
                        }
                        if (v["op"] == "config" || v["event"] == "vfgFailed")
                            && self.lib.prefs["vfg"] == true
                        {
                            self.change("vfg", json!(false), w);
                            self.toast("VFG 启动失败，已恢复普通播放")
                        } else if self.sys.warning != text {
                            self.toast(&text)
                        }
                        self.sys.warning = text;
                    }
                    _ => {}
                }
            }
        }
        cx.notify()
    }
}
