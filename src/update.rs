//! Only query GitHub's stable release redirect. Never launch a remote-supplied URL.
use crate::Msg;
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde_json::json;
use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
use tao::event_loop::EventLoopProxy;

const HOME: &str = "https://github.com/highwindmx/lantu";
const LATEST: &str = "https://github.com/highwindmx/lantu/releases/latest";

pub fn browse(releases: bool) -> Result<()> {
    let url: Vec<u16> = if releases { LATEST } else { HOME }
        .encode_utf16()
        .chain([0])
        .collect();
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    ensure!(result as isize > 32, "无法打开浏览器");
    Ok(())
}
fn parse(url: &str) -> Result<Option<Version>> {
    let path = url.strip_prefix("https://github.com").unwrap_or(url);
    if path.eq_ignore_ascii_case("/highwindmx/lantu/releases") {
        return Ok(None);
    }
    let tag = path
        .strip_prefix("/highwindmx/lantu/releases/tag/")
        .context("无法识别发布地址")?;
    let v = Version::parse(tag.strip_prefix(['v', 'V']).unwrap_or(tag))?;
    ensure!(v.pre.is_empty(), "非正式版");
    Ok(Some(v))
}
fn latest() -> Result<Option<Version>> {
    let curl =
        PathBuf::from(std::env::var_os("SystemRoot").context("Windows")?).join("System32/curl.exe");
    let out = Command::new(curl)
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--head",
            "--max-time",
            "12",
            "--output",
            "NUL",
            "--write-out",
            "%{redirect_url}",
            LATEST,
        ])
        .creation_flags(0x08000000)
        .output()?;
    ensure!(out.status.success(), "无法连接 GitHub");
    parse(std::str::from_utf8(&out.stdout)?.trim())
}
pub fn check(proxy: EventLoopProxy<Msg>) {
    std::thread::spawn(move || {
        let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        let (text, newer) = match latest() {
            Ok(Some(v)) if v.cmp_precedence(&current).is_gt() => (format!("发现新版本 {v}"), true),
            Ok(Some(_)) => ("已是最新版本".to_owned(), false),
            Ok(None) => ("GitHub 暂无正式发布版".to_owned(), false),
            Err(_) => ("检查失败，请稍后重试".to_owned(), false),
        };
        let _ = proxy.send_event(Msg::Send(
            json!({"event":"update","text":text,"newer":newer}),
        ));
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stable_versions() {
        assert!(parse(&format!("{HOME}/releases")).unwrap().is_none());
        assert!(
            parse(&format!("{HOME}/releases/tag/v0.10.0"))
                .unwrap()
                .unwrap()
                > Version::new(0, 3, 0)
        );
        assert!(parse("/highwindmx/lantu/releases/tag/0.3.1-beta").is_err());
        assert!(parse("https://example.org/highwindmx/lantu/releases/tag/v2.0.0").is_err());
    }
}
