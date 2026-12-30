use crate::Msg;
use anyhow::Result;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use tao::event_loop::EventLoopProxy;

// Keep one locked marker per live player. Focus timestamps let Explorer target
// the most recently used window even when the first one has already closed.
pub struct Instance {
    marker: fs::File,
    pub secondary: bool,
}
impl Instance {
    pub fn focused(&self) {
        let _ = self.marker.set_modified(std::time::SystemTime::now());
    }
}
fn open(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .write(true)
        .read(true)
        .create(true)
        .truncate(false)
        .open(path)
}
pub fn acquire(data: &Path, paths: &[PathBuf], new_window: bool) -> Result<Option<Instance>> {
    let dir = data.join("incoming");
    fs::create_dir_all(&dir)?;
    let guard = open(&data.join("player.lock"))?;
    guard.lock()?;
    let mut active = vec![];
    for entry in fs::read_dir(&dir)?.flatten() {
        let p = entry.path();
        if p.extension().is_none_or(|s| s != "live") {
            continue;
        }
        let Ok(pid) = p.file_stem().unwrap().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let file = open(&p)?;
        match file.try_lock() {
            Ok(()) => {
                drop(file);
                let _ = fs::remove_file(p);
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                active.push((file.metadata()?.modified()?, pid))
            }
            Err(e) => return Err(e.into()),
        }
    }
    if !new_window && let Some((_, pid)) = active.iter().max() {
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        tmp.write_all(&serde_json::to_vec(paths)?)?;
        tmp.persist(dir.join(format!("{pid}-{}.json", std::process::id())))?;
        return Ok(None);
    }
    let marker = open(&dir.join(format!("{}.live", std::process::id())))?;
    marker.try_lock()?;
    let instance = Instance {
        marker,
        secondary: !active.is_empty(),
    };
    instance.focused();
    Ok(Some(instance))
}
pub fn listen(data: PathBuf, proxy: EventLoopProxy<Msg>) {
    let dir = data.join("incoming");
    let prefix = format!("{}-", std::process::id());
    thread::spawn(move || {
        loop {
            for f in fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = f.path();
                if f.file_name().to_string_lossy().starts_with(&prefix)
                    && p.extension().is_some_and(|e| e == "json")
                    && let Ok(bytes) = fs::read(&p)
                    && let Ok(paths) = serde_json::from_slice::<Vec<PathBuf>>(&bytes)
                {
                    if proxy.send_event(Msg::Open(paths)).is_err() {
                        return;
                    }
                    let _ = fs::remove_file(p);
                }
            }
            thread::sleep(Duration::from_millis(90));
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn second_launch_queues_unicode_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let lock = acquire(tmp.path(), &[], false).unwrap().unwrap();
        let args = [PathBuf::from(r"C:\看片\夏天 01.webm")];
        assert!(acquire(tmp.path(), &args, false).unwrap().is_none());
        let pid = std::process::id();
        let file = tmp.path().join(format!("incoming/{pid}-{pid}.json"));
        assert_eq!(
            serde_json::from_slice::<Vec<PathBuf>>(&fs::read(file).unwrap()).unwrap(),
            args
        );
        drop(lock);
        assert!(acquire(tmp.path(), &[], false).unwrap().is_some());
    }
}
