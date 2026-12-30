// Only invoked by the installer when replacing a 0.4.x player in place.
use std::{fs, os::windows::fs::MetadataExt, path::Path};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

fn plain_dir(p: &Path) -> bool {
    fs::symlink_metadata(p)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}

pub fn clean(app: &Path, profile: &Path) {
    // Avoid crossing junctions. Settings, optional components, and user files
    // are outside this list; never delete a whole installation or profile.
    if plain_dir(app) && plain_dir(&app.join("licenses")) {
        for name in ["tao.txt", "wry-MIT.txt"] {
            let _ = fs::remove_file(app.join("licenses").join(name));
        }
    }
    if plain_dir(app) {
        let _ = fs::remove_file(app.join("WebView2Loader.dll"));
    }
    let web = profile.join("WebView2");
    let cache = web.join("EBWebView");
    if plain_dir(profile)
        && plain_dir(&web)
        && plain_dir(&cache)
        && let (Ok(base), Ok(actual)) = (profile.canonicalize(), cache.canonicalize())
        && actual == base.join("WebView2").join("EBWebView")
    {
        let _ = fs::remove_dir_all(actual);
        let _ = fs::remove_dir(web);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_configuration_optional_components_and_unknown_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        for f in [
            "settings.json",
            "user.mp4",
            "WebView2/custom.txt",
            "Components/VFG-1.3.1/model.dll",
            "licenses/other.txt",
            "WebView2/EBWebView/Default/cache",
            "licenses/tao.txt",
            "licenses/wry-MIT.txt",
            "WebView2Loader.dll",
        ] {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"data").unwrap();
        }
        clean(dir, dir);
        clean(dir, dir);
        for f in [
            "settings.json",
            "user.mp4",
            "WebView2/custom.txt",
            "Components/VFG-1.3.1/model.dll",
            "licenses/other.txt",
        ] {
            assert_eq!(fs::read(dir.join(f)).unwrap(), b"data");
        }
        for f in [
            "WebView2/EBWebView",
            "licenses/tao.txt",
            "licenses/wry-MIT.txt",
            "WebView2Loader.dll",
        ] {
            assert!(!dir.join(f).exists())
        }
    }
}
