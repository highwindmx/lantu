use crate::mpv::{Handle, Mpv};
use anyhow::ensure;
use std::{
    ptr::null_mut,
    time::{Duration, Instant},
};
#[repr(C)]
struct Param(i32, Handle);
struct Renderer(Handle, unsafe extern "C" fn(Handle));
impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
pub fn frame(
    m: &Mpv,
    file: &str,
    cx: i32,
    metadata: impl FnOnce(),
) -> anyhow::Result<(i32, i32, Vec<u8>)> {
    unsafe {
        let create: unsafe extern "C" fn(*mut Handle, Handle, *mut Param) -> i32 =
            m.symbol(c"mpv_render_context_create")?;
        let render: unsafe extern "C" fn(Handle, *mut Param) -> i32 =
            m.symbol(c"mpv_render_context_render")?;
        let mut ctx = null_mut();
        ensure!(
            create(
                &mut ctx,
                m.handle,
                [Param(1, c"sw".as_ptr() as _), Param(0, null_mut())].as_mut_ptr()
            ) >= 0
        );
        let _guard = Renderer(ctx, m.symbol(c"mpv_render_context_free")?);
        m.command(&["loadfile", file])?;
        let start = Instant::now();
        loop {
            ensure!(start.elapsed() < Duration::from_secs(6));
            match m.wait(0.05).id {
                7 => anyhow::bail!("end of stream"),
                21 => break,
                _ => (),
            }
        }
        metadata();
        let w = m.get("dwidth").parse::<i32>()?;
        let h = m.get("dheight").parse::<i32>()?;
        ensure!(w > 0 && h > 0);
        let scale = cx as f64 / w.max(h) as f64;
        let (w, h) = (
            ((w as f64 * scale).round() as i32).clamp(1, cx),
            ((h as f64 * scale).round() as i32).clamp(1, cx),
        );
        let mut stride = w as usize * 4;
        let mut bytes = vec![0u8; stride * h as usize];
        let mut dims = [w, h];
        ensure!(
            render(
                ctx,
                [
                    Param(17, dims.as_mut_ptr().cast()),
                    Param(18, c"bgr0".as_ptr() as _),
                    Param(19, (&mut stride as *mut usize).cast()),
                    Param(20, bytes.as_mut_ptr().cast()),
                    Param(0, null_mut())
                ]
                .as_mut_ptr()
            ) >= 0
        );
        Ok((w, h, bytes))
    }
}
