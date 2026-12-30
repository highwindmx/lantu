use super::{IMAGE, PathBuf, Result, SUB, VIDEO};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::Com::*,
        UI::Shell::*,
    },
    core::{PWSTR, w},
};

// The native shell dialog runs in a short-lived STA outside GPUI's message loop.
pub fn select(path: &str, mode: &str) -> Result<Vec<PathBuf>> {
    if mode != "folder" {
        let picker = rfd::FileDialog::new().set_directory(path);
        let files = if mode == "sub" {
            picker.add_filter("字幕", SUB).pick_file().map(|s| vec![s])
        } else if mode == "image" {
            picker
                .add_filter("图片", IMAGE)
                .add_filter("所有文件", &["*"])
                .pick_files()
        } else {
            picker
                .add_filter("图片与视频", &[VIDEO, IMAGE].concat())
                .add_filter("视频", VIDEO)
                .add_filter("图片", IMAGE)
                .add_filter("所有文件", &["*"])
                .pick_files()
        };
        return Ok(files.unwrap_or_default());
    }
    // IFileDialog::Show can hang before creating a window on some systems.
    // The shell tree also accepts pasted paths. Multi-select lives in our panel.
    unsafe extern "system" fn initial(hwnd: HWND, msg: u32, _: LPARAM, data: LPARAM) -> i32 {
        if msg == BFFM_INITIALIZED && data.0 != 0 {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                    hwnd.0,
                    BFFM_SETSELECTIONW,
                    1,
                    data.0,
                );
            }
        }
        0
    }
    let initial_path = path.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut buf = vec![0u16; 32768];
    let mut name = [0u16; 260];
    let info = BROWSEINFOW {
        pszDisplayName: PWSTR(name.as_mut_ptr()),
        lpszTitle: w!("选择要添加的文件夹（包含子目录）"),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_EDITBOX | BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON,
        lpfn: Some(initial),
        lParam: LPARAM(if path.is_empty() {
            0
        } else {
            initial_path.as_ptr() as isize
        }),
        ..Default::default()
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let item = SHBrowseForFolderW(&info);
        let selected = if item.is_null() {
            None
        } else {
            let ok = SHGetPathFromIDListEx(item, &mut buf, GPFIDL_DEFAULT).as_bool();
            CoTaskMemFree(Some(item.cast()));
            Some(ok)
        };
        CoUninitialize();
        match selected {
            None => Ok(vec![]),
            Some(false) => anyhow::bail!("请选择本地文件夹"),
            Some(true) => {
                let end = buf.iter().position(|&v| v == 0).unwrap_or(buf.len());
                anyhow::ensure!(end > 0, "请选择本地文件夹");
                Ok(vec![PathBuf::from(String::from_utf16(&buf[..end])?)])
            }
        }
    }
}
// Shell extensions can block IFileDialog::Show before it creates any window.
// Only the helper owns that call. The player's own browser stays usable.
use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
};
pub struct Pending {
    pub id: u64,
    child: Child,
    started: Instant,
    shown: bool,
}
impl Pending {
    pub fn stalled(&mut self) -> bool {
        if self.shown || self.started.elapsed() < Duration::from_secs(6) {
            return false;
        }
        unsafe extern "system" fn check(
            hwnd: windows_sys::Win32::Foundation::HWND,
            pid: isize,
        ) -> i32 {
            let mut owner = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut owner);
                i32::from(owner != pid as u32 || IsWindowVisible(hwnd) == 0)
            }
        }
        self.shown = unsafe { EnumWindows(Some(check), self.child.id() as isize) == 0 };
        !self.shown
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
        }
    }
}
pub fn start(
    id: u64,
    path: &str,
    mode: &str,
    tx: async_channel::Sender<super::Msg>,
) -> Result<Pending> {
    let child = Command::new(std::env::current_exe()?)
        .args(["--native-picker", mode, path])
        .stdout(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()?;
    let mut job = Pending {
        id,
        child,
        started: Instant::now(),
        shown: false,
    };
    let output = job.child.stdout.take().unwrap();
    std::thread::Builder::new()
        .name("picker-output".into())
        .spawn(move || {
            let result = serde_json::from_reader::<_, Result<Vec<PathBuf>, String>>(output)
                .map_err(anyhow::Error::from)
                .and_then(|v| v.map_err(anyhow::Error::msg));
            let _ = tx.try_send(super::Msg::Chosen(id, result));
        })?;
    Ok(job)
}
