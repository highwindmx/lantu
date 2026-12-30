use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
pub fn key(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}
pub fn name(path: &str) -> &str {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
}
pub fn defaults() -> Value {
    json!({
     "dark":true,"glass":true,"frost":65,"tint":74,"cardTint":50,"panelSizes":{},
     "startupPanel":"queue","fixedTop":false,"externalOpen":"new","speed":1,
     "saturation":56,"refraction":67,"font":"Segoe UI","size":14,"volume":70,
     "hw":"auto","hdr":"auto","vsr":false,"rtx":false,"vfg":false,"adaptiveVfg":true,
     "fpsLimit":-1,"resLimit":2160,"multiple":2,"autoUpdate":false,
     "up":"]","down":"[","normal":"Backspace","toggle":"V","fast":2,"presets":[],
     "thumbnails":true,"seekMode":"auto","forward":5,"backward":5,"resume":true,"mode":0,
     "imgHdr":true,"imgAnim":true
    })
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub root: String,
    pub items: Vec<String>,
    pub expanded: BTreeSet<String>,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub path: String,
    pub pos: f64,
    pub duration: f64,
    pub opened: u64,
    pub finished: bool,
}
#[derive(Clone, Debug)]
pub enum Row {
    File(usize, usize),
    Folder(String, String, usize, usize),
}
fn parts<'a>(root: &str, path: &'a str) -> Vec<&'a str> {
    let base = root.trim_end_matches(['\\', '/']);
    if base.is_empty() || !key(path).starts_with(&(key(base) + "\\")) {
        return vec![];
    }
    let mut names: Vec<_> = path
        .get(base.len() + 1..)
        .unwrap_or("")
        .split(['\\', '/'])
        .collect();
    names.pop();
    names
}
pub struct LogicalName(Vec<u16>);
impl LogicalName {
    pub fn new(s: &std::ffi::OsStr) -> Self {
        use std::os::windows::ffi::OsStrExt;
        Self(s.encode_wide().chain([0]).collect())
    }
}
impl Ord for LogicalName {
    fn cmp(&self, b: &Self) -> std::cmp::Ordering {
        unsafe {
            windows_sys::Win32::UI::Shell::StrCmpLogicalW(self.0.as_ptr(), b.0.as_ptr()).cmp(&0)
        }
    }
}
impl PartialOrd for LogicalName {
    fn partial_cmp(&self, b: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(b))
    }
}
impl PartialEq for LogicalName {
    fn eq(&self, b: &Self) -> bool {
        self.cmp(b).is_eq()
    }
}
impl Eq for LogicalName {}
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    LogicalName::new(a.as_ref()).cmp(&LogicalName::new(b.as_ref()))
}
impl Tab {
    pub fn add(&mut self, paths: Vec<String>) {
        let before = self.items.len();
        let mut set: HashSet<_> = self.items.iter().map(|f| key(f)).collect();
        self.items
            .extend(paths.into_iter().filter(|p| set.insert(key(p))));
        if self.root.is_empty() || self.items.len() == before {
            return;
        }
        let root = &self.root;
        self.items.sort_by(|a, b| {
            let x = parts(root, a);
            let y = parts(root, b);
            for (a, b) in x.iter().zip(&y) {
                let cmp = natural(a, b);
                if !cmp.is_eq() {
                    return cmp;
                }
            }
            x.len()
                .cmp(&y.len())
                .then_with(|| natural(name(a), name(b)))
        });
    }
    pub fn reveal(&mut self, file: &str) {
        let mut path = String::new();
        for part in parts(&self.root, file) {
            path.push('\\');
            path += &part.to_lowercase();
            self.expanded.insert(path.clone());
        }
    }
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![];
        let mut indices = HashMap::new();
        for (i, file) in self.items.iter().enumerate() {
            let mut visible = true;
            let mut path = String::new();
            let dirs = parts(&self.root, file);
            for (depth, d) in dirs.iter().enumerate() {
                path.push('\\');
                path += &d.to_lowercase();
                let idx = *indices.entry(path.clone()).or_insert_with(|| {
                    rows.push(Row::Folder(path.clone(), d.to_string(), depth, 0));
                    rows.len() - 1
                });
                if let Row::Folder(_, _, _, count) = &mut rows[idx] {
                    *count += 1
                }
                if !self.expanded.contains(&path) {
                    visible = false;
                    break;
                }
            }
            if visible {
                rows.push(Row::File(i, dirs.len()))
            }
        }
        rows
    }
}
pub struct Library {
    pub prefs: Value,
    pub tabs: Vec<Tab>,
    pub sel: usize,
    pub playing: Option<usize>,
    pub history: Vec<Seen>,
    pub rows: Vec<Row>,
    pub state: Value,
    pub file: PathBuf,
    pub primary: bool,
}
impl Library {
    pub fn new(file: PathBuf, state: Value, primary: bool) -> Self {
        let s = &state["session"];
        let mut prefs = defaults();
        if let Some(map) = s["prefs"].as_object() {
            for (k, v) in map {
                if !v.is_null() {
                    prefs[k] = v.clone()
                }
            }
        }
        let mut tabs: Vec<Tab> = serde_json::from_value(s["tabs"].clone()).unwrap_or_default();
        if tabs.first().is_none_or(|t| !t.root.is_empty()) {
            tabs.insert(
                0,
                Tab {
                    items: serde_json::from_value(s["queue"].clone()).unwrap_or_default(),
                    ..Default::default()
                },
            )
        }
        let history: Vec<Seen> = serde_json::from_value(s["history"].clone()).unwrap_or_default();
        let mut sel = (s["selectedTab"].as_u64().unwrap_or_default() as usize).min(tabs.len() - 1);
        if tabs[sel].items.is_empty() {
            sel = tabs
                .iter()
                .position(|t| history.first().is_some_and(|h| t.items.contains(&h.path)))
                .or_else(|| tabs.iter().position(|t| !t.items.is_empty()))
                .unwrap_or(0)
        }
        let rows = tabs[sel].rows();
        Self {
            prefs,
            tabs,
            sel,
            playing: None,
            history,
            rows,
            state,
            file,
            primary,
        }
    }
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.sel]
    }
    pub fn select(&mut self, i: usize) {
        self.sel = i.min(self.tabs.len() - 1);
        self.refresh()
    }
    pub fn refresh(&mut self) {
        self.rows = self.tab().rows()
    }
    pub fn locate(&self, f: &str) -> Option<usize> {
        if self.tab().items.iter().any(|s| s == f) {
            Some(self.sel)
        } else {
            self.tabs
                .iter()
                .position(|t| t.items.iter().any(|s| s == f))
        }
    }
    pub fn list(&self) -> &[String] {
        &self.tabs[self.playing.unwrap_or(self.sel)].items
    }
    pub fn remove_tab(&mut self) {
        if self.sel == 0 {
            self.tabs[0].items.clear()
        } else {
            self.tabs.remove(self.sel);
            self.playing = self.playing.and_then(|i| {
                if i == self.sel {
                    None
                } else {
                    Some(i - usize::from(i > self.sel))
                }
            });
        }
        self.select(self.sel)
    }
    pub fn commit(&mut self, edited: &str) -> Result<()> {
        let data = json!({"prefs":self.prefs,"tabs":self.tabs,"selectedTab":self.sel,"history":self.history});
        let merged = session::commit(&self.file, &mut self.state, &data, self.primary, edited)?;
        if edited == "focus" {
            for k in session::SHARED {
                if merged["prefs"][k].is_string() {
                    self.prefs[k] = merged["prefs"][k].clone()
                }
            }
            if let Ok(h) = serde_json::from_value(merged["history"].clone()) {
                self.history = h;
                self.state["session"]["history"] = merged["history"].clone()
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_natural_order() {
        let mut t = Tab {
            root: r"D:\节目".into(),
            ..Default::default()
        };
        t.add(
            [
                "S10/10.mp4",
                "S2/10.mp4",
                "S2/02.mp4",
                "S2/extra/1.mp4",
                "S2/02.MP4",
                "0.mp4",
            ]
            .map(|s| format!("D:/节目/{s}"))
            .to_vec(),
        );
        assert_eq!(t.items.len(), 5);
        assert_eq!(t.rows().len(), 3);
        assert_eq!(name(&t.items[1]), "02.mp4");
        t.reveal("D:/节目/S2/extra/1.mp4");
        assert_eq!(t.rows().len(), 7);
    }
    #[test]
    fn separate_playing_and_selected_tab() {
        let mut l = Library::new(
            PathBuf::new(),
            json!({"session":{"tabs":[{},{"root":"d:/a"},{"root":"d:/b","items":["b"]}]}}),
            true,
        );
        l.playing = Some(2);
        l.select(1);
        l.remove_tab();
        assert_eq!(l.list(), ["b"]);
        l.remove_tab();
        assert!(l.playing.is_none());
    }
}
