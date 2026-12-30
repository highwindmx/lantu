# Lantu · 览图

A local image and video viewer for Windows. Lantu merges [GlassImage](https://github.com/Evelynn226/GlassImage) and [GlassPlayer](https://github.com/Evelynn226/GlassPlayer) into one executable: open an image and it enters image mode, open a video and it enters video mode.

- **Images** are decoded to linear light and drawn into a dedicated `R16G16B16A16_FLOAT` DirectComposition child window, so HDR images are shown at the display's real peak brightness. Zoom, pan, fit/1:1, rotate, animated GIF/APNG/WebP/AVIF/JXL, EXIF card, crop/rotate export to PNG/JPEG/WebP/GIF/BMP/TIFF/ICO.
- **Video** keeps the whole GlassPlayer pipeline: playlists, history and resume, tracks and subtitles, hardware decoding, HDR/Dolby Vision mapping, and optional NVIDIA VSR, RTX Video HDR and VFG frame generation.
- **UI** is [rf-gpui](https://github.com/gelenmedya/rf-gpui) plus [rf-glass](https://github.com/gelenmedya/rustyfiles) live desktop capture, shared by both modes.

## Build

Windows x64, Rust stable ≥ 1.98, Visual Studio C++ build tools and Windows SDK.

```powershell
cargo build --release
.\target\release\lantu.exe
```

`libmpv-2.dll` must sit next to the executable. `tools\build.ps1` fetches pinned libmpv / VapourSynth / thumbnail binaries, verifies their SHA-256, and collects the portable distribution in `target\portable`.

## License

GPL-3.0. Lantu is derived from GlassPlayer and GlassImage by Evelynn226, both GPL-3.0. See [README.md](README.md) (Chinese) and [THIRD-PARTY.md](THIRD-PARTY.md) for details.
