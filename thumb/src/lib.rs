#![allow(non_snake_case, dead_code)]
#[path = "../../src/mpv.rs"]
mod mpv;
use anyhow::ensure;
use mpv::{Handle, Mpv};
use std::{
    ffi::c_char,
    path::PathBuf,
    ptr::null_mut,
    sync::{
        OnceLock,
        mpsc::{self, Sender},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::Com::*,
        UI::Shell::{PropertiesSystem::*, *},
    },
    core::*,
};
use windows_sys::Win32::System::LibraryLoader::*;
const CLS: GUID = GUID::from_u128(0xb6178600_33e1_43fb_a747_ed054590ad1f);

#[implement(IClassFactory)]
struct Factory;
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut Handle,
    ) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let p: IThumbnailProvider = Thumb {
            stream: OnceLock::new(),
        }
        .into();
        unsafe { p.query(iid, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut Handle,
) -> HRESULT {
    unsafe {
        if *clsid != CLS {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        factory.query(iid, out)
    }
}
#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Thumb {
    stream: OnceLock<IStream>,
}
impl IInitializeWithStream_Impl for Thumb_Impl {
    fn Initialize(&self, stream: Ref<IStream>, _: u32) -> Result<()> {
        self.stream
            .set(stream.ok()?.clone())
            .map_err(|_| E_UNEXPECTED.into())
    }
}
type Request = (usize, usize, i64, Sender<i64>);
type Frame = (i32, i32, Vec<u8>);
// Only the calling apartment touches IStream. Each mpv callback waits for the
// apartment to finish using its buffer before returning to the demuxer.
impl IThumbnailProvider_Impl for Thumb_Impl {
    fn GetThumbnail(&self, cx: u32, out: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        let stream = self.stream.get().ok_or(E_FAIL)?;
        let (tx, rx) = mpsc::channel::<Request>();
        let mut stat = STATSTG::default();
        unsafe {
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
        }
        let length = stat.cbSize as i64;
        let job = std::thread::spawn(move || decode(&tx, cx.clamp(1, 1024) as i32).ok());
        let start = Instant::now();
        while let Ok((buf, len, off, r)) = rx.recv() {
            let n = unsafe {
                if start.elapsed() > Duration::from_secs(7) {
                    -1
                } else if buf != 0 {
                    let mut count = 0;
                    if stream
                        .Read(
                            buf as Handle,
                            len.min(u32::MAX as usize) as u32,
                            Some(&mut count),
                        )
                        .is_ok()
                    {
                        count as i64
                    } else {
                        -1
                    }
                } else if off < 0 {
                    length
                } else if stream.Seek(off, STREAM_SEEK_SET, None).is_ok() {
                    off
                } else {
                    -1
                }
            };
            let _ = r.send(n);
        }
        let (w, h, bytes) = job.join().ok().flatten().ok_or(E_FAIL)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut bits = null_mut();
            *out = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), bits.cast(), bytes.len());
            *alpha = WTSAT_RGB;
        }
        Ok(())
    }
}
fn request(c: Handle, buf: usize, len: usize, off: i64) -> i64 {
    let tx = unsafe { &*c.cast::<Sender<Request>>() };
    let (s, r) = mpsc::channel();
    if tx.send((buf, len, off, s)).is_err() {
        return -1;
    }
    r.recv().unwrap_or(-1)
}
unsafe extern "C" fn read(c: Handle, buf: Handle, len: u64) -> i64 {
    request(c, buf as usize, len as usize, 0)
}
unsafe extern "C" fn seek(c: Handle, off: i64) -> i64 {
    request(c, 0, 0, off)
}
unsafe extern "C" fn size(c: Handle) -> i64 {
    request(c, 0, 0, -1)
}
unsafe extern "C" fn close(_: Handle) {}
unsafe extern "C" fn open(data: Handle, _: *mut c_char, info: *mut [Handle; 6]) -> i32 {
    unsafe {
        *info = [
            data,
            read as Handle,
            seek as Handle,
            size as Handle,
            close as Handle,
            null_mut(),
        ]
    };
    0
}
#[path = "../../src/render.rs"]
mod render;
fn decode(tx: &Sender<Request>, cx: i32) -> anyhow::Result<Frame> {
    unsafe {
        let mut module = null_mut();
        let mut path = vec![0u16; 32768];
        ensure!(
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                DllGetClassObject as _,
                &mut module
            ) != 0
        );
        let count = GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as _) as usize;
        let dll = PathBuf::from(String::from_utf16(&path[..count])?);
        let m = Mpv::new(dll.parent().unwrap())?;
        for (k, v) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("audio", "no"),
            ("sub", "no"),
            ("vo", "libmpv"),
            ("hwdec", "no"),
            ("access-references", "no"),
            ("autoload-files", "no"),
            ("ytdl", "no"),
            ("pause", "yes"),
            ("start", "12%"),
            ("vd-lavc-threads", "2"),
            ("demuxer-max-bytes", "4MiB"),
        ] {
            m.option(k, v)?;
        }
        m.init()?;
        let add: unsafe extern "C" fn(Handle, *const c_char, Handle, Handle) -> i32 =
            m.symbol(c"mpv_stream_cb_add_ro")?;
        ensure!(
            add(
                m.handle,
                c"gthumb".as_ptr(),
                tx as *const _ as Handle,
                open as Handle
            ) >= 0
        );
        render::frame(&m, "gthumb://stream", cx, || {})
    }
}
