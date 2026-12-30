use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
const VIDEO: &[&str] = &[
    "mp4", "mvp", "webm", "mkv", "avi", "mov", "m4v", "flv", "f4v", "wmv", "asf", "mpeg", "mpg",
    "mpe", "ts", "mts", "m2ts", "m2t", "vob", "ogv", "mxf", "rm", "rmvb", "3gp", "3g2", "divx",
    "hevc", "h264", "h265", "av1", "ivf", "y4m", "dv", "mka", "mpv", "m2v", "m4s",
];
const SUB: &[&str] = &["srt", "ass", "ssa", "sub", "vtt", "sup", "idx"];
const IMAGE: &[&str] = glass_codec::EXT;
fn matches_ext(p: &Path, extensions: &[&str]) -> bool {
    p.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| extensions.contains(&s.to_ascii_lowercase().as_str()))
}

#[derive(Default)]
struct Progress {
    stopped: AtomicBool,
    visited: AtomicUsize,
    videos: AtomicUsize,
}
struct ScanJob {
    progress: Arc<Progress>,
    last_count: usize,
    changed: Instant,
}
impl Drop for ScanJob {
    fn drop(&mut self) {
        self.progress.stopped.store(true, Relaxed);
    }
}
impl ScanJob {
    fn expired(&mut self, now: Instant) -> bool {
        let count = self.progress.visited.load(Relaxed);
        if count != self.last_count {
            self.last_count = count;
            self.changed = now;
        }
        now.duration_since(self.changed) > Duration::from_secs(20)
    }
}
#[derive(Default)]
struct Import {
    groups: Vec<(String, Vec<String>)>,
    subs: Vec<String>,
    skipped: usize,
    append: bool,
}
fn read_tree(root: &Path, progress: &Progress, skipped: &mut usize) -> Result<Vec<String>> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let mut dirs = vec![root.to_owned()];
    let mut out = Vec::new();
    while let Some(dir) = dirs.pop() {
        anyhow::ensure!(!progress.stopped.load(Relaxed), "已取消");
        let mut children = Vec::new();
        let mut clips = Vec::new();
        for entry in match fs::read_dir(&dir) {
            Ok(it) => it,
            Err(_) => {
                *skipped += 1;
                continue;
            }
        } {
            anyhow::ensure!(!progress.stopped.load(Relaxed), "已取消");
            progress.visited.fetch_add(1, Relaxed);
            let Ok(entry) = entry else {
                *skipped += 1;
                continue;
            };
            // Windows DirEntry metadata comes from the directory enumeration.
            let Ok(m) = entry.metadata() else {
                *skipped += 1;
                continue;
            };
            if m.is_dir() {
                if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                    children.push(entry.path());
                }
            } else if m.is_file() && matches_ext(&entry.path(), VIDEO) {
                clips.push(entry.path());
                progress.videos.fetch_add(1, Relaxed);
            }
        }
        // Sort siblings once. Files precede child branches, just like Tab::rows.
        sort_names(&mut clips);
        sort_names(&mut children);
        dirs.extend(children.into_iter().rev());
        for file in clips {
            match file.into_os_string().into_string() {
                Ok(p) => out.push(p),
                Err(_) => *skipped += 1,
            }
        }
    }
    Ok(out)
}
fn sort_names(paths: &mut [PathBuf]) {
    paths.sort_by_cached_key(|p| library::LogicalName::new(p.file_name().unwrap_or_default()));
}
fn collect_paths(paths: Vec<PathBuf>, append: bool, progress: &Progress) -> Result<Import> {
    let mut result = Import {
        append,
        ..Default::default()
    };
    let mut loose = vec![];
    let mut roots = std::collections::HashSet::new();
    for p in paths {
        anyhow::ensure!(!progress.stopped.load(Relaxed), "已取消");
        let path = std::path::absolute(p)?;
        let Some(s) = path.to_str() else {
            result.skipped += 1;
            continue;
        };
        match fs::metadata(&path) {
            Ok(m) if m.is_dir() => {
                if roots.insert(key(s)) {
                    let clips = read_tree(&path, progress, &mut result.skipped)?;
                    result.groups.push((s.to_owned(), clips));
                }
            }
            Err(_) => result.skipped += 1,
            _ if matches_ext(&path, SUB) => result.subs.push(s.to_owned()),
            _ if matches_ext(&path, VIDEO) => loose.push(s.to_owned()),
            _ => result.skipped += 1,
        }
    }
    if !loose.is_empty() {
        result.groups.insert(0, (String::new(), loose))
    }
    Ok(result)
}
impl Player {
    fn scan(&mut self, paths: Vec<PathBuf>, append: bool) {
        if paths.is_empty() {
            return;
        }
        let progress = Arc::new(Progress::default());
        let tx = self.push.clone();
        self.browser.serial += 1;
        let id = self.browser.serial;
        self.browser.jobs.insert(
            id,
            ScanJob {
                progress: progress.clone(),
                last_count: 0,
                changed: Instant::now(),
            },
        );
        let task = thread::Builder::new()
            .name("playlist-scan".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| collect_paths(paths, append, &progress))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("无法处理目录中的文件名")));
                let _ = tx.try_send(Msg::Scanned(id, result));
            });
        if task.is_err() {
            self.browser.jobs.remove(&id);
            self.toast("无法启动扫描，请重试");
        }
    }
    fn poll_files(&mut self) -> bool {
        let f = &mut self.browser;
        let mut changed = !f.jobs.is_empty();
        let n = f.jobs.len();
        let now = Instant::now();
        f.jobs.retain(|_, j| !j.expired(now));
        if f.picker.as_mut().is_some_and(picker::Pending::stalled) {
            f.picker = None;
            self.toast("系统选择框未响应，请重试");
            return true;
        }
        if n != f.jobs.len() {
            self.toast("目录长时间无响应，已停止本次扫描")
        }
        changed
    }
}
fn save(path: &Path, data: &Value) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    tmp.write_all(&serde_json::to_vec_pretty(data)?)?;
    tmp.persist(path)?;
    Ok(())
}
#[cfg(test)]
mod folder_tests {
    use super::*;
    #[test]
    fn nested_scan_orders_deduplicates_and_handles_missing_roots() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        for file in [
            "第10季/2.mkv",
            "第2季/10.WEBM",
            "第2季/1.mp4",
            "第2季/预览.jpg",
            "预告.MP4",
            "独立字幕.srt",
        ] {
            let p = dir.join(file);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, []).unwrap();
        }
        let job = Progress::default();
        let import = collect_paths(
            vec![
                dir.to_owned(),
                dir.to_owned(),
                dir.join("gone"),
                dir.join("独立字幕.srt"),
            ],
            true,
            &job,
        )
        .unwrap();
        assert_eq!(import.groups.len(), 1);
        assert_eq!(import.subs.len(), 1);
        assert_eq!(import.skipped, 1);
        assert_eq!(job.videos.load(Relaxed), 4);
        assert_eq!(
            import.groups[0]
                .1
                .iter()
                .map(|p| name(p))
                .collect::<Vec<_>>(),
            ["预告.MP4", "1.mp4", "10.WEBM", "2.mkv"]
        );
    }
    #[test]
    fn cancellation_and_inactivity_deadline() {
        let progress = Arc::new(Progress::default());
        let t = Instant::now();
        let mut job = ScanJob {
            progress: progress.clone(),
            last_count: 0,
            changed: t,
        };
        progress.visited.fetch_add(1, Relaxed);
        assert!(!job.expired(t + Duration::from_secs(18)));
        assert!(!job.expired(t + Duration::from_secs(24)));
        assert!(job.expired(t + Duration::from_secs(39)));
        drop(job);
        assert!(collect_paths(vec![".".into()], true, &progress).is_err());
    }
}
