//! 图片加载与子窗口生命周期。
use crate::image::{self, Picture, animation, metadata, zoom};
use crate::*;

fn read_photo(path: &std::path::Path, peak: f32, white: f32) -> Result<Picture> {
    let mut file = fs::File::open(path)?;
    let info = file.metadata()?;
    let size = info.len();
    let data = glass_codec::read_input(size, glass_codec::MAX_BYTES, |off, buf| {
        use std::io::{Read, Seek, SeekFrom};
        file.seek(SeekFrom::Start(off))?;
        file.read_exact(buf)
    })?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let photo = glass_codec::load_with_white(&data, &ext, peak, white)?;
    let details = metadata::read(&data, &info);
    let animation = glass_codec::animation::candidate(&data).then_some(data);
    Ok(Picture {
        photo,
        animation,
        details,
    })
}

fn siblings(path: &std::path::Path) -> Vec<PathBuf> {
    let mut files = path
        .parent()
        .and_then(|p| fs::read_dir(p).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && image::is_image(p))
        .collect::<Vec<_>>();
    files.sort_by_cached_key(|p| {
        p.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    });
    files
}

impl Player {
    pub fn open_image(&mut self, path: PathBuf, w: &mut Window) {
        if self.mode != Mode::Image {
            self.send(json!({"op":"stop"}));
            self.media = Media::default();
            unsafe {
                SetWindowPos(
                    self.video as _,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
        let (mut peak, white) = image::canvas::display(self.picture);
        if self.lib.prefs["imgHdr"] != true {
            peak = 80.;
        }
        self.img.peak = peak;
        self.img.white = white;
        self.mode = Mode::Image;
        self.img.serial += 1;
        let serial = self.img.serial;
        self.img.loading = true;
        self.img.err = None;
        self.img.photo = None;
        self.img.bitmap = None;
        self.img.anim = None;
        self.img.editor = None;
        self.img.saving = None;
        self.img.details = Default::default();
        self.img.fit = true;
        self.img.turn = 0;
        self.img.view = zoom::View::default();
        self.img.target = zoom::View::default();
        self.img.bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or_default();
        self.img.files = siblings(&path);
        self.img.idx = self
            .img
            .files
            .iter()
            .position(|p| key(&p.to_string_lossy()) == key(&path.to_string_lossy()))
            .unwrap_or(0);
        self.img.path = Some(path.clone());
        if let Some(e) = self.canvas_err.clone() {
            self.img.err = Some(format!("图片画布初始化失败 · {e}"));
            self.toast("图片画布初始化失败");
        }
        if self.log.is_some() {
            self.log(json!({"event":"image-open","path":path,"canvas":self.canvas.is_some()}));
        }
        w.set_window_title(&format!("{} · 览图 0.0.1", image::name(&path)));
        let push = self.push.clone();
        let (peak, white) = (self.img.peak, self.img.white);
        let task = std::thread::Builder::new()
            .name("image-decode".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| read_photo(&path, peak, white))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("解码器未能读取这个文件")));
                let files = Vec::new();
                let _ = push.try_send(Msg::Picture(serial, files, result));
            });
        if task.is_err() {
            self.img.loading = false;
            self.img.err = Some("无法启动解码线程".into());
        }
    }

    pub fn step_image(&mut self, delta: isize, w: &mut Window, cx: &mut Context<Self>) {
        if self.img.files.is_empty() {
            return;
        }
        let len = self.img.files.len() as isize;
        let next = (self.img.idx as isize + delta).rem_euclid(len) as usize;
        let path = self.img.files[next].clone();
        self.open_image(path, w);
        cx.notify();
    }

    pub fn receive_picture(&mut self, serial: u64, mut files: Vec<PathBuf>, result: Result<Picture>, w: &mut Window, cx: &mut Context<Self>) {
        if serial != self.img.serial {
            return;
        }
        if files.is_empty() {
            files = self.img.files.clone();
        }
        self.img.files = files;
        self.img.loading = false;
        match result {
            Ok(picture) => {
                let Picture {
                    photo,
                    animation,
                    details,
                } = picture;
                self.img.details = details;
                if let Err(e) = self.img.set_photo(photo, self.canvas.as_ref()) {
                    let message = format!("图片显示失败 · {e:#}");
                    self.img.err = Some(message.clone());
                    self.img.loading = false;
                    self.toast(message.clone());
                    if self.log.is_some() {
                        self.log(json!({"event":"image-error","error":message}));
                    }
                } else {
                    self.img.anim = animation
                        .filter(|_| self.lib.prefs["imgAnim"] == true)
                        .and_then(|data| {
                            animation::Playback::start(data, self.img.peak, self.img.white)
                        });
                    let view = self.img.fit_view(self.img.viewport, self.ui.dpi.max(1.));
                    self.img.view = view;
                    self.img.target = view;
                    if self.log.is_some() {
                        let (w0, h0) = self.img.dims();
                        self.log(json!({"event":"image-loaded","w":w0,"h":h0,"viewport":self.img.viewport,"z":view.z}));
                    }
                }
            }
            Err(e) => {
                let message = format!("无法解码这张图片 · {e:#}");
                self.img.err = Some(message.clone());
                self.toast(message.clone());
                if self.log.is_some() {
                    self.log(json!({"event":"image-error","error":message}));
                }
            }
        }
        if let Some(path) = self.img.path.clone() {
            w.set_window_title(&format!("{} · 览图 0.0.1", image::name(&path)));
        }
        cx.notify();
    }
}
