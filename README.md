<p align="center">
  <img src="assets/app.png" width="88" alt="览图">
</p>
<h1 align="center">览图 · Lantu</h1>
<p align="center">
  Windows 上同时看图和看片的本地查看器<br>
  图片走 <strong>FP16 DirectComposition 画布</strong>，视频走 <strong>libmpv</strong>，界面由 <strong>GPUI + rf-glass</strong> 实时玻璃渲染
</p>

同一个窗口里打开图片就进图片模式，打开视频就进视频模式，不需要切换应用。

## 功能

- **图片**：JPEG、PNG / APNG、WebP、GIF、AVIF、HEIC、JXL、BMP、ICO、TIFF、PSD、HDR / EXR、SVG / EPS / AI、ICNS 与常见相机 RAW。
- **HDR**：画布为 `R16G16B16A16_FLOAT` 交换链，按显示器峰值亮度输出，可在设置里退回 SDR 白点。
- **查看**：滚轮以指针为中心缩放（也可点百分比直接选 25%–300%）、拖动平移、适应窗口 / 1:1、旋转、EXIF 信息卡、GIF / APNG / WebP / AVIF 动图播放。
- **编辑**：`E` 进入编辑，框选裁切、按比例约束、旋转与重置；`Ctrl+S` 覆盖保存，`Ctrl+Shift+S` 另存为 PNG / JPEG / WebP / GIF / BMP / TIFF / ICO，导出为全分辨率。
- **视频**：播放列表与文件夹标签、播放历史与断点续播、音轨字幕、逐帧、倍速、硬件解码、HDR / Dolby Vision，以及可选的 NVIDIA VSR、RTX HDR 与 VFG 插帧。

## 快捷键

| 操作 | 图片模式 | 视频模式 |
| --- | --- | --- |
| 打开文件 | `Ctrl + O` | `Ctrl + O` |
| 设置 | `S` | `Ctrl + ,` |
| 上一张 / 下一张 | `←` `→` | `Page Up` / `Page Down` |
| 适应窗口 / 1:1 | `0` / `1` | — |
| 旋转 / 编辑 / 信息 | `R` / `E` / `I` | `I` 查看视频信息 |
| 播放 / 停止 / 静音 | — | `空格` / `S` / `M` |
| 播放列表 / 历史 / 字幕轨 | — | `L` / `H` / `T` |
| 全屏 | `双击画面` | `双击画面` 或 `F` |

## 从源码构建

需要 Windows x64、Rust stable、Visual Studio C++ 生成工具与 Windows SDK，首次构建需联网。

```powershell
cargo build --release
.\target\release\lantu.exe
```

`tools\build.ps1` 会下载固定版本的 libmpv、VapourSynth 与缩略图组件（校验 SHA-256），并把便携版汇总到 `target\portable`。推送 `v*` 标签或手动触发 GitHub Actions 即可自动构建并发布同样的便携包。

## 许可与致谢

以 **GPL-3.0** 发布。

感谢 [GlassPlayer](https://github.com/Evelynn226/GlassPlayer) 与 [GlassImage](https://github.com/Evelynn226/GlassImage)：本项目的玻璃界面、视频管线、图片解码与 FP16 画布均来自这两个项目，览图只是把它们合成一个可执行文件。感谢 [rf-gpui](https://github.com/gelenmedya/rf-gpui) 与 [rf-glass](https://github.com/gelenmedya/rustyfiles) 提供的 GPUI 与实时玻璃渲染。

第三方组件版本与许可见 [THIRD-PARTY.md](THIRD-PARTY.md)，许可证正文位于 `licenses/`。
