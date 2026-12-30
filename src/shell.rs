use anyhow::{Result, ensure};
use std::path::Path;
use winreg::{RegKey, enums::*};
const ID: &str = "{B6178600-33E1-43FB-A747-ED054590AD1F}";
const THUMB: &str = "{E357FCCD-A995-4576-B01F-234630154E96}";
fn class() -> String {
    format!(r"Software\Classes\CLSID\{ID}")
}
fn slot(ext: &str) -> String {
    format!(r"Software\Classes\.{ext}\shellex\{THUMB}")
}
pub fn enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(slot("mkv"))
        .and_then(|k| k.get_value::<String, _>(""))
        .is_ok_and(|s| s.eq_ignore_ascii_case(ID))
}
pub fn register(dir: &Path, on: bool) -> Result<()> {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let dll = dir.join("GlassThumb.dll");
    if on {
        ensure!(dll.is_file(), "缺少 GlassThumb.dll");
        let server = root
            .create_subkey(format!(r"{}\InprocServer32", class()))?
            .0;
        server.set_value("", &dll.to_string_lossy().as_ref())?;
        server.set_value("ThreadingModel", &"Apartment")?;
    }
    for ext in crate::VIDEO {
        let name = slot(ext);
        if on {
            let k = root.create_subkey(&name)?.0;
            if let Ok(old) = k.get_value::<String, _>("")
                && !old.eq_ignore_ascii_case(ID)
            {
                k.set_value("LantuPrevious", &old)?;
            }
            k.set_value("", &ID)?;
        } else if let Ok(k) = root.open_subkey_with_flags(&name, KEY_READ | KEY_WRITE)
            && k.get_value::<String, _>("")
                .is_ok_and(|s| s.eq_ignore_ascii_case(ID))
        {
            if let Ok(old) = k.get_value::<String, _>("LantuPrevious") {
                k.set_value("", &old)?;
                k.delete_value("LantuPrevious")?;
            } else {
                k.delete_value("")?;
            }
            let empty = k.enum_values().next().is_none() && k.enum_keys().next().is_none();
            drop(k);
            if empty {
                let _ = root.delete_subkey(&name);
            }
        }
    }
    if !on && root.open_subkey(class()).is_ok() {
        root.delete_subkey_all(class())?;
    }
    unsafe {
        windows_sys::Win32::UI::Shell::SHChangeNotify(
            0x08000000,
            0,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
    Ok(())
}

pub fn unregister_owned(dir: &Path) -> Result<()> {
    associations(&RegKey::predef(HKEY_CURRENT_USER), dir, None)?;
    notify();
    let server =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"{}\InprocServer32", class()));
    if let Ok(k) = server
        && let Ok(path) = k.get_value::<String, _>("")
        && path.eq_ignore_ascii_case(&dir.join("GlassThumb.dll").to_string_lossy())
    {
        register(dir, false)?;
    }
    Ok(())
}

const CAP: &str = r"Software\Lantu\Capabilities";
const APPS: &str = r"Software\RegisteredApplications";
const PROG: &str = r"Software\Classes\Lantu.Video";
const IMAGE: &str = r"Software\Classes\Lantu.Image";
const APP: &str = r"Software\Classes\Applications\lantu.exe";
fn verb(ext: &str) -> String {
    format!(r"Software\Classes\SystemFileAssociations\.{ext}\shell\Lantu")
}
fn open_command(dir: &Path) -> String {
    format!(r#""{}" "%1""#, dir.join("lantu.exe").display())
}
fn owns(root: &RegKey, key: &str, dir: &Path) -> bool {
    root.open_subkey(key)
        .and_then(|k| k.get_value::<String, _>(""))
        .is_ok_and(|v| v.eq_ignore_ascii_case(&open_command(dir)))
}
pub fn has_menu(dir: &Path) -> bool {
    owns(
        &RegKey::predef(HKEY_CURRENT_USER),
        &format!(r"{}\command", verb("mp4")),
        dir,
    )
}
pub fn default_apps() -> Result<()> {
    let rc = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            windows_sys::w!("ms-settings:defaultapps?registeredAppUser=Lantu"),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    ensure!(rc as isize > 32, "请打开 Windows 设置 → 应用 → 默认应用");
    Ok(())
}
pub fn install(dir: &Path) -> Result<()> {
    let menu = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(CAP)
        .and_then(|k| k.get_value::<u32, _>("LantuMenu"))
        .unwrap_or(1)
        != 0;
    player(dir, menu)
}
pub fn player(dir: &Path, menu: bool) -> Result<()> {
    associations(&RegKey::predef(HKEY_CURRENT_USER), dir, Some(menu))?;
    notify();
    Ok(())
}
fn notify() {
    unsafe {
        windows_sys::Win32::UI::Shell::SHChangeNotify(
            0x08000000,
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    }
}
// Only publish a candidate handler. Windows retains the user's chosen default.
fn associations(root: &RegKey, dir: &Path, menu: Option<bool>) -> Result<()> {
    let cmd = open_command(dir);
    let icon = format!(r#""{}",0"#, dir.join("lantu.exe").display());
    let set =
        |path: &str, name: &str, value: &str| root.create_subkey(path)?.0.set_value(name, &value);
    let ours = owns(root, &format!(r"{PROG}\shell\open\command"), dir)
        || owns(root, &format!(r"{IMAGE}\shell\open\command"), dir);
    if let Some(show) = menu {
        root.create_subkey(CAP)?
            .0
            .set_value("LantuMenu", &u32::from(show))?;
        set(PROG, "", "览图视频")?;
        set(&format!(r"{PROG}\DefaultIcon"), "", &icon)?;
        set(IMAGE, "", "览图图片")?;
        set(&format!(r"{IMAGE}\DefaultIcon"), "", &icon)?;
        for k in [PROG, IMAGE, APP] {
            set(&format!(r"{k}\shell\open\command"), "", &cmd)?;
        }
        set(APP, "FriendlyAppName", "览图")?;
        set(CAP, "ApplicationName", "览图")?;
        set(CAP, "ApplicationDescription", "本地图片与视频查看器")?;
        set(CAP, "ApplicationIcon", &icon)?;
        set(APPS, "Lantu", CAP)?;
    }
    for (exts, prog, label) in [
        (crate::VIDEO, "Lantu.Video", "览图视频"),
        (glass_codec::EXT, "Lantu.Image", "览图图片"),
    ] {
        if menu == Some(true) {
            let key = format!(r"Software\Classes\{prog}");
            set(&key, "", label)?;
            set(&format!(r"{key}\DefaultIcon"), "", &icon)?;
            set(&format!(r"{key}\shell\open\command"), "", &cmd)?;
        }
        for ext in exts {
            let key = verb(ext);
            if menu == Some(true) {
                set(&key, "", "在览图中打开")?;
                set(&key, "Icon", &icon)?;
                set(&format!(r"{key}\command"), "", &cmd)?;
            } else if owns(root, &format!(r"{key}\command"), dir) {
                root.delete_subkey_all(&key)?;
            }
            let list = format!(r"Software\Classes\.{ext}\OpenWithProgids");
            if menu.is_some() {
                set(
                    &format!(r"{CAP}\FileAssociations"),
                    &format!(".{ext}"),
                    prog,
                )?;
                set(&format!(r"{APP}\SupportedTypes"), &format!(".{ext}"), "")?;
                set(&list, prog, "")?;
            } else if ours && let Ok(k) = root.open_subkey_with_flags(list, KEY_WRITE) {
                let _ = k.delete_value(prog);
            }
        }
    }
    if menu.is_none() && ours {
        if let Ok(k) = root.open_subkey_with_flags(APPS, KEY_READ | KEY_WRITE)
            && k.get_value::<String, _>("Lantu")
                .is_ok_and(|v| v == CAP)
        {
            k.delete_value("Lantu")?;
        }
        if owns(root, &format!(r"{APP}\shell\open\command"), dir) {
            root.delete_subkey_all(APP)?;
        }
        if root.open_subkey(CAP).is_ok() {
            root.delete_subkey_all(CAP)?;
        }
        root.delete_subkey_all(PROG)?;
        root.delete_subkey_all(IMAGE)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respects_other_associations_and_installations() {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let name = format!(r"Software\LantuTest-{}", std::process::id());
        let root = user.create_subkey(&name).unwrap().0;
        let ext = root.create_subkey(r"Software\Classes\.webm").unwrap().0;
        ext.set_value("", &"existing").unwrap();
        let dir = Path::new(r"D:\Player 测试");
        let k = format!(r"{}\command", verb("webm"));
        associations(&root, dir, Some(true)).unwrap();
        assert!(owns(&root, &k, dir));
        associations(&root, Path::new(r"D:\Other"), None).unwrap();
        assert!(owns(&root, &k, dir));
        associations(&root, dir, Some(false)).unwrap();
        assert!(!owns(&root, &k, dir));
        assert!(root.open_subkey(CAP).is_ok());
        associations(&root, dir, None).unwrap();
        assert!(root.open_subkey(PROG).is_err());
        assert_eq!(ext.get_value::<String, _>("").unwrap(), "existing");
        user.delete_subkey_all(&name).unwrap();
    }
}
