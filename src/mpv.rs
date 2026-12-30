use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::null,
};
use windows_sys::Win32::System::LibraryLoader::*;
pub type Handle = *mut c_void;
type Str = *const c_char;
#[repr(C)]
pub struct Event {
    pub id: i32,
    pub error: i32,
    pub user: u64,
    pub data: Handle,
}
#[repr(C)]
pub struct Log {
    pub prefix: Str,
    pub level: Str,
    pub text: Str,
}
#[repr(C)]
pub struct Hook {
    pub name: Str,
    pub id: u64,
}
pub struct Mpv {
    pub handle: Handle,
    module: Handle,
}
impl Mpv {
    pub fn new(dir: &Path) -> Result<Self> {
        let path = dir.join("libmpv-2.dll");
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let module = LoadLibraryExW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            ensure!(
                !module.is_null(),
                "无法加载 {} · {}",
                path.display(),
                std::io::Error::last_os_error()
            );
            let mut p = Mpv {
                module,
                handle: std::ptr::null_mut(),
            };
            let create: unsafe extern "C" fn() -> Handle = p.symbol(c"mpv_create")?;
            p.handle = create();
            ensure!(!p.handle.is_null(), "mpv_create 失败");
            Ok(p)
        }
    }
    pub unsafe fn symbol<T: Copy>(&self, name: &CStr) -> Result<T> {
        let ptr = unsafe { GetProcAddress(self.module, name.as_ptr().cast()) }
            .context("libmpv 版本不兼容")?;
        Ok(unsafe { std::mem::transmute_copy(&ptr) })
    }
    fn check(&self, n: i32, what: &str) -> Result<()> {
        if n < 0 {
            let describe: unsafe extern "C" fn(i32) -> Str =
                unsafe { self.symbol(c"mpv_error_string")? };
            bail!(
                "{what} · {}",
                unsafe { CStr::from_ptr(describe(n)) }.to_string_lossy()
            )
        }
        Ok(())
    }
    fn write(&self, f: &CStr, k: &str, v: &str) -> Result<()> {
        let (key, value) = (CString::new(k)?, CString::new(v)?);
        unsafe {
            let fun: unsafe extern "C" fn(Handle, Str, Str) -> i32 = self.symbol(f)?;
            self.check(fun(self.handle, key.as_ptr(), value.as_ptr()), k)
        }
    }
    pub fn option(&self, k: &str, v: &str) -> Result<()> {
        self.write(c"mpv_set_option_string", k, v)
    }
    pub fn set(&self, k: &str, v: &str) -> Result<()> {
        self.write(c"mpv_set_property_string", k, v)
    }
    pub fn init(&self) -> Result<()> {
        unsafe {
            let init: unsafe extern "C" fn(Handle) -> i32 = self.symbol(c"mpv_initialize")?;
            self.check(init(self.handle), "mpv_initialize")?;
            let log: unsafe extern "C" fn(Handle, Str) -> i32 =
                self.symbol(c"mpv_request_log_messages")?;
            log(self.handle, c"warn".as_ptr());
        }
        Ok(())
    }
    pub fn hook_preloaded(&self) -> Result<()> {
        unsafe {
            let add: unsafe extern "C" fn(Handle, u64, Str, i32) -> i32 =
                self.symbol(c"mpv_hook_add")?;
            self.check(
                add(self.handle, 0, c"on_preloaded".as_ptr(), 0),
                "mpv_hook_add",
            )
        }
    }
    pub fn resume_hook(&self, id: u64) -> Result<()> {
        unsafe {
            let resume: unsafe extern "C" fn(Handle, u64) -> i32 =
                self.symbol(c"mpv_hook_continue")?;
            self.check(resume(self.handle, id), "mpv_hook_continue")
        }
    }
    pub fn command(&self, args: &[&str]) -> Result<()> {
        let args_c: Vec<_> = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<Result<_, _>>()?;
        let list: Vec<_> = args_c.iter().map(|s| s.as_ptr()).chain([null()]).collect();
        unsafe {
            let f: unsafe extern "C" fn(Handle, *const Str) -> i32 = self.symbol(c"mpv_command")?;
            self.check(f(self.handle, list.as_ptr()), args[0])
        }
    }
    pub fn get(&self, key: &str) -> String {
        unsafe {
            let f: unsafe extern "C" fn(Handle, Str) -> *mut c_char =
                self.symbol(c"mpv_get_property_string").unwrap();
            let free: unsafe extern "C" fn(Handle) = self.symbol(c"mpv_free").unwrap();
            let k = CString::new(key).unwrap();
            let s = f(self.handle, k.as_ptr());
            if s.is_null() {
                return String::new();
            }
            let r = CStr::from_ptr(s).to_string_lossy().into_owned();
            free(s.cast());
            r
        }
    }
    pub fn wait(&self, t: f64) -> &Event {
        unsafe {
            let f: unsafe extern "C" fn(Handle, f64) -> *const Event =
                self.symbol(c"mpv_wait_event").unwrap();
            &*f(self.handle, t)
        }
    }
}
impl Drop for Mpv {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_null() {
                let f: unsafe extern "C" fn(Handle) =
                    self.symbol(c"mpv_terminate_destroy").unwrap();
                f(self.handle)
            }
            windows_sys::Win32::Foundation::FreeLibrary(self.module);
        }
    }
}
