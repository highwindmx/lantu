//! Each window keeps its own last submitted snapshot. Only commit local edits,
//! under a profile lock, so a periodic progress update cannot undo other edits.
use crate::{field, save};
use anyhow::Result;
use serde_json::{Value, json};
use std::{collections::HashMap, fs, path::Path};

fn entries(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn key(v: &Value, name: &str) -> String {
    field(v, name)
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}
fn merge_fields(target: &mut Value, old: &Value, new: &Value) {
    if old == new {
        return;
    }
    if let Some(map) = new.as_object() {
        if !target.is_object() {
            *target = json!({});
        }
        for (k, v) in map {
            if old[k] != *v {
                merge_fields(&mut target[k], &old[k], v);
            }
        }
        if let Some(map) = old.as_object() {
            for k in map.keys().filter(|k| new.get(*k).is_none()) {
                target.as_object_mut().unwrap().remove(k);
            }
        }
    } else {
        *target = new.clone();
    }
}

fn merge_list(target: &mut Value, old: &Value, new: &Value, name: &str) {
    if old == new {
        return;
    }
    if *target == *old || target.is_null() {
        *target = new.clone();
        return;
    }
    let index = |v: &[Value]| {
        v.iter()
            .enumerate()
            .map(|(i, x)| (key(x, name), i))
            .collect::<HashMap<_, _>>()
    };
    let before = index(entries(old));
    let after = index(entries(new));
    let mut result = entries(target).to_vec();
    result.retain(|v| {
        let k = key(v, name);
        !before.contains_key(&k) || after.contains_key(&k)
    });
    let existing = index(&result);
    for v in entries(new) {
        let k = key(v, name);
        let prev = before.get(&k).map(|i| &old[*i]).unwrap_or(&Value::Null);
        if prev == v {
            continue;
        }
        if let Some(i) = existing.get(&k) {
            let row = &mut result[*i];
            if name == "path" {
                if row["opened"].as_u64() <= v["opened"].as_u64() {
                    *row = v.clone();
                }
            } else {
                // Keep simultaneous additions to the same folder tab.
                let items = if prev["items"] != v["items"] && prev["items"] != row["items"] {
                    let mut files = entries(&v["items"]).to_vec();
                    for file in entries(&row["items"]) {
                        if !entries(&prev["items"]).contains(file) && !files.contains(file) {
                            files.push(file.clone());
                        }
                    }
                    Some(files)
                } else {
                    None
                };
                merge_fields(row, prev, v);
                if let Some(files) = items {
                    row["items"] = Value::Array(files)
                }
            }
        } else if prev.is_null() || (name == "path" && prev["opened"] != v["opened"]) {
            result.push(v.clone());
        }
    }
    if name == "path" {
        result.sort_by_key(|x| std::cmp::Reverse(x["opened"].as_u64().unwrap_or(0)));
    }
    *target = Value::Array(result);
}
pub const SHARED: [&str; 2] = ["externalOpen", "startupPanel"];
fn merge(out: &mut Value, old: &Value, new: &Value, edited: &str) {
    if new.is_null() {
        return;
    }
    let selected = if new["selectedTab"] != old["selectedTab"] {
        new
    } else {
        &*out
    };
    let selected = key(
        &selected["tabs"][selected["selectedTab"].as_u64().unwrap_or(0) as usize],
        "root",
    );
    // Opening settings can pull a newer launch preference from another window.
    // A later progress tick must never write that snapshot back as a user edit.
    let shared = SHARED.map(|k| (k, out["prefs"][k].clone()));
    if edited == "reset" {
        out["prefs"] = new["prefs"].clone();
    } else {
        merge_fields(&mut out["prefs"], &old["prefs"], &new["prefs"]);
        for (k, value) in shared {
            if edited == k || value.is_null() {
                out["prefs"][k] = new["prefs"][k].clone();
            } else {
                out["prefs"][k] = value;
            }
        }
        if edited == "speed" {
            out["prefs"]["speed"] = new["prefs"]["speed"].clone();
        }
    }
    merge_list(
        &mut out["history"],
        &old["history"],
        &new["history"],
        "path",
    );
    merge_list(&mut out["tabs"], &old["tabs"], &new["tabs"], "root");
    out["selectedTab"] = json!(
        entries(&out["tabs"])
            .iter()
            .position(|tab| key(tab, "root") == selected)
            .unwrap_or(0)
    );
}

pub fn commit(
    path: &Path,
    local: &mut Value,
    session: &Value,
    primary: bool,
    edited: &str,
) -> Result<Value> {
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let mut disk: Value = match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e.into()),
    };
    if primary {
        disk["window"] = local["window"].clone();
    }
    merge(&mut disk["session"], &local["session"], session, edited);
    save(path, &disk)?;
    local["session"] = session.clone();
    Ok(disk["session"].take())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_ticks_do_not_revert_other_window() {
        let old = json!({"prefs":{"speed":1,"panelSizes":{}},"tabs":[{"root":"","items":["a"]}],"selectedTab":0,"history":[{"path":"A","pos":1,"opened":1}]});
        let mut disk = old.clone();
        disk["prefs"]["speed"] = json!(1.75);
        disk["prefs"]["panelSizes"]["queue"] = json!({"width":333});
        disk["history"] = json!([{"path":"b","opened":2},old["history"][0]]);
        disk["tabs"][0]["items"] = json!(["a", "b"]);
        let mut new = old.clone();
        new["prefs"]["panelSizes"]["info"] = json!({"height":340});
        new["history"][0]["pos"] = json!(20);
        new["tabs"][0]["items"] = json!(["a", "c"]);
        merge(&mut disk, &old, &new, "");
        assert_eq!(disk["history"][0]["path"], "b");
        assert_eq!(disk["history"][1]["pos"], 20);
        assert_eq!(disk["prefs"]["speed"], 1.75);
        assert_eq!(disk["prefs"]["panelSizes"]["queue"]["width"], 333);
        assert_eq!(disk["prefs"]["panelSizes"]["info"]["height"], 340);
        assert_eq!(disk["tabs"][0]["items"], json!(["a", "c", "b"]));
    }
    #[test]
    fn explicit_window_choice_beats_stale_preferences() {
        let stale = json!({"prefs":{"externalOpen":"current","startupPanel":"history"}});
        let mut disk = json!({"prefs":{"externalOpen":"new","startupPanel":"queue"}});
        merge(&mut disk, &stale, &stale, "");
        assert_eq!(disk["prefs"]["externalOpen"], "new");
        merge(&mut disk, &stale, &stale, "externalOpen");
        assert_eq!(disk["prefs"]["externalOpen"], "current");
        assert_eq!(disk["prefs"]["startupPanel"], "queue");
    }
    #[test]
    fn older_window_does_not_resurrect_history() {
        let old = json!({"history":[{"path":"a","pos":5,"opened":1}]});
        let mut new = old.clone();
        new["history"][0]["pos"] = json!(10);
        let mut disk = json!({"history":[]});
        merge(&mut disk, &old, &new, "");
        assert_eq!(disk["history"], json!([]));
        disk["history"] = json!([{"path":"A","pos":9,"opened":3}]);
        merge(&mut disk, &old, &new, "");
        assert_eq!(disk["history"][0]["pos"], 9);
    }
}
