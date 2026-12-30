//! Image viewing: decoded pixels, view transform and the FP16 canvas window.
pub mod animation;
pub mod canvas;
pub mod edit;
pub mod metadata;
pub mod save;
pub mod session;
pub mod view;
pub mod zoom;

use anyhow::Result;
use glass_codec::Photo;
use std::path::PathBuf;

pub struct Picture {
    pub photo: Photo,
    /// 动图原始字节，交给动画解码线程
    pub animation: Option<Vec<u8>>,
    pub details: metadata::Details,
}

pub fn is_image(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| glass_codec::EXT.contains(&e.to_ascii_lowercase().as_str()))
}

/// 从拖入或命令行的路径中选出第一张可查看的图片；文件夹只看顶层。
pub fn first_image(paths: &[PathBuf]) -> Option<PathBuf> {
    if let Some(file) = paths.iter().find(|p| is_image(p)) {
        return Some(file.clone());
    }
    for dir in paths.iter().filter(|p| p.is_dir()) {
        let mut files = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_image(p))
            .collect::<Vec<_>>();
        files.sort_by_cached_key(|p| name(p).to_lowercase());
        if let Some(file) = files.into_iter().next() {
            return Some(file);
        }
    }
    None
}

pub fn name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub struct State {
    pub path: Option<PathBuf>,
    pub files: Vec<PathBuf>,
    pub idx: usize,
    pub photo: Option<Photo>,
    pub bitmap: Option<canvas::Bitmap>,
    pub view: zoom::View,
    pub target: zoom::View,
    pub spring: zoom::Spring,
    pub fit: bool,
    pub turn: i32,
    pub bytes: u64,
    pub loading: bool,
    pub err: Option<String>,
    pub serial: u64,
    pub peak: f32,
    pub white: f32,
    pub viewport: (f32, f32),
    /// 拖动开始时的鼠标位置与视图偏移
    pub pan: Option<([f32; 2], [f32; 2])>,
    pub last: Option<std::time::Instant>,
    pub anim: Option<animation::Playback>,
    pub editor: Option<edit::Editor>,
    pub saving: Option<save::Pending>,
    pub details: metadata::Details,
}

impl Default for State {
    fn default() -> Self {
        Self {
            path: None,
            files: Vec::new(),
            idx: 0,
            photo: None,
            bitmap: None,
            view: zoom::View::default(),
            target: zoom::View::default(),
            spring: zoom::Spring::default(),
            fit: true,
            turn: 0,
            bytes: 0,
            loading: false,
            err: None,
            serial: 0,
            peak: 80.,
            white: 1.,
            viewport: (1., 1.),
            pan: None,
            last: None,
            anim: None,
            editor: None,
            saving: None,
            details: metadata::Details::default(),
        }
    }
}

impl State {
    pub fn dims(&self) -> (f32, f32) {
        self.photo
            .as_ref()
            .map_or((0., 0.), |p| (p.w as f32, p.h as f32))
    }

    pub fn set_photo(&mut self, photo: Photo, canvas: Option<&canvas::Canvas>) -> Result<()> {
        let c = canvas.ok_or_else(|| anyhow::anyhow!("图片画布不可用"))?;
        self.bitmap = Some(c.upload(&photo)?);
        self.photo = Some(photo);
        self.loading = false;
        self.err = None;
        Ok(())
    }

    // Logical pixels per source pixel that fit the image in the viewport.
    pub fn fit_view(&self, viewport: (f32, f32), dpi: f32) -> zoom::View {
        let (w, h) = self.dims();
        let (w, h) = if self.turn % 2 == 1 { (h, w) } else { (w, h) };
        if w <= 0. || h <= 0. {
            return zoom::View {
                x: 0.,
                y: 0.,
                z: 1. / dpi.max(1.),
            };
        }
        zoom::View {
            x: 0.,
            y: 0.,
            z: zoom::fit_scale((w, h), viewport, dpi, self.fit),
        }
    }
}
