use super::*;
pub fn choices(k: &str) -> Vec<(Value, String)> {
    let items: &[(&str, &str)] = match k {
        "startupPanel" => &[("queue", "播放列表"), ("history", "播放历史"), ("", "不显示")],
        "fixedTop" => &[("false", "悬浮隐藏"), ("true", "固定显示")],
        "externalOpen" => &[("new", "新窗口"), ("current", "当前窗口")],
        "hw" => &[
            ("auto", "自动 · D3D11 优先"),
            ("copy", "D3D11 回读"),
            ("no", "软件解码"),
        ],
        "hdr" => &[
            ("auto", "适配显示器"),
            ("native", "原生 HDR 输出"),
            ("sdr", "映射到 SDR"),
        ],
        "seekMode" => &[
            ("auto", "进度条快 · 按键精确"),
            ("fast", "快速 · 关键帧"),
            ("exact", "精确 · 指定时间"),
        ],
        "fpsLimit" => &[
            ("-1", "≤ 屏幕刷新率的一半"),
            ("24", "≤ 24 fps"),
            ("30", "≤ 30 fps"),
            ("60", "≤ 60 fps"),
            ("0", "不限"),
        ],
        "resLimit" => &[
            ("720", "≤ 720p"),
            ("1080", "≤ 1080p"),
            ("1440", "≤ 1440p"),
            ("2160", "≤ 4K"),
            ("0", "不限"),
        ],
        "multiple" => &[
            ("0", "自动 · 屏幕刷新率"),
            ("-1", "自动 · 半刷新率"),
            ("2", "2×"),
            ("3", "3×"),
            ("4", "4×"),
            ("5", "5×"),
            ("6", "6×"),
            ("7", "7×"),
            ("8", "8×"),
        ],
        _ => &[],
    };
    items
        .iter()
        .map(|(v, t)| (serde_json::from_str(v).unwrap_or(json!(v)), t.to_string()))
        .collect()
}
impl Player {
    pub fn rates(&self) -> Vec<f64> {
        let p = &self.lib.prefs;
        let mut v = vec![
            0.25,
            0.5,
            0.75,
            1.,
            1.1,
            1.25,
            1.5,
            1.75,
            2.,
            2.5,
            3.,
            4.,
            num(p, "fast"),
            num(p, "speed"),
        ];
        for r in p["presets"].as_array().into_iter().flatten() {
            v.push(num(r, "speed"))
        }
        v.retain(|s| (0.25..=4.).contains(s));
        v.sort_by(f64::total_cmp);
        v.dedup();
        v
    }
    pub fn settings(&self, b: &mut Paint, x: f32, mut y: f32, w: f32) -> f32 {
        let p = &self.lib.prefs;
        let s = &self.ui;
        let sys = &self.sys;
        let fs = b.fs;
        let row = fs + 25.;
        let mut draw = |kind: &str, label: &str, k: &str| {
            let size = if kind == "title" { 40. } else { row };
            let ctrl = (w * 0.54).min(213.);
            let dx = x + w - ctrl;
            if kind == "note" {
                let max = (w / (fs - 1.)) as usize;
                for line in label.chars().collect::<Vec<_>>().chunks(max.max(1)) {
                    b.text(
                        [x, y, w, fs + 7.],
                        line.iter().collect::<String>(),
                        fs - 1.,
                        b.soft,
                        -1,
                        false,
                    );
                    y += fs + 7.;
                }
                y += 6.;
                return;
            }
            if !matches!(kind, "button" | "preset" | "title") {
                let width = if kind == "toggle" {
                    w - 45.
                } else {
                    w - ctrl - 3.
                };
                b.text([x, y, width, size], label, fs, b.fg, -1, false)
            }
            match kind {
                "title" => b.text([x, y, w, size], label, fs, b.accent, -1, true),
                "toggle" => {
                    let enabled = match k {
                        "thumb" => sys.thumb,
                        "menu" => sys.menu,
                        _ => p[k] == true,
                    };
                    b.bg(
                        [x + w - 38., y + size / 2. - 10., 38., 20.],
                        if enabled {
                            alpha(b.accent, 255)
                        } else {
                            b.rail
                        },
                        10.,
                    );
                    b.bg(
                        [
                            x + w - if enabled { 18. } else { 36. },
                            y + size / 2. - 8.,
                            16.,
                            16.,
                        ],
                        if b.dark && enabled {
                            0x102b22ff
                        } else {
                            0xffffffff
                        },
                        8.,
                    );
                    b.zone([x, y, w, size], &format!("toggle:{k}"), label);
                }
                "slider" => {
                    let value = num(p, k) as f32;
                    b.slider(
                        [dx, y, ctrl - 40., size],
                        &format!("sl:{k}"),
                        if k == "size" {
                            (value - 12.) / 8.
                        } else {
                            value / 100.
                        },
                    );
                    b.text(
                        [x + w - 35., y, 35., size],
                        value.to_string(),
                        fs - 1.,
                        b.soft,
                        1,
                        true,
                    );
                }
                "button" => b.btn([x, y + 4., w, size - 8.], k, label, false),
                "bind" | "edit" | "choice" => {
                    let id = if kind == "choice" { "pick" } else { kind };
                    let active = s.binding == k || s.edit == k;
                    let t = if s.binding == k {
                        "请按快捷键…".into()
                    } else if s.edit == k {
                        format!("{}│", s.input)
                    } else if k == "fast" {
                        format!("{}×", num(p, k))
                    } else {
                        choices(k)
                            .into_iter()
                            .find(|(v, _)| *v == p[k])
                            .map(|(_, label)| label)
                            .unwrap_or_else(|| {
                                p[k].as_str()
                                    .map(str::to_string)
                                    .unwrap_or_else(|| p[k].to_string())
                            })
                    };
                    b.btn(
                        [dx, y + 4., ctrl, size - 8.],
                        &format!("{id}:{k}"),
                        if kind == "choice" {
                            format!("{t}   ▾")
                        } else {
                            t
                        },
                        active,
                    );
                }
                "preset" => {
                    let entry = &p["presets"][k.parse::<usize>().unwrap()];
                    let key = format!("preset{k}");
                    let edit = s.edit == key;
                    let bind = s.binding == key;
                    let shortcut = field(entry, "key");
                    b.btn(
                        [x, y + 4., 76., size - 8.],
                        &format!("edit:{key}"),
                        if edit {
                            format!("{}│", s.input)
                        } else {
                            format!("{} ×", num(entry, "speed"))
                        },
                        edit,
                    );
                    b.btn(
                        [x + 86., y + 4., w - 126., size - 8.],
                        &format!("bind:{key}"),
                        if bind {
                            "按下快捷键…"
                        } else if shortcut.is_empty() {
                            "设置按键"
                        } else {
                            shortcut
                        },
                        bind,
                    );
                    b.tool(
                        [x + w - 30., y + 5., 30., 30.],
                        &format!("delete:{k}"),
                        "close",
                        false,
                        "移除倍速",
                    );
                }
                _ => {}
            }
            y += size;
        };
        macro_rules! rows{($(($a:expr,$b:expr,$c:expr)),*$(,)?)=>{$(draw($a,$b,$c);)*}}
        match s.section {
            0 => {
                rows!(
                    ("title", "外观", ""),
                    ("choice", "启动时显示", "startupPanel"),
                    ("choice", "顶部工具栏", "fixedTop"),
                    ("toggle", "深色模式", "dark"),
                    ("choice", "界面字体", "font"),
                    ("slider", "文字大小", "size"),
                    ("title", "玻璃效果", ""),
                    ("toggle", "rf-glass", "glass"),
                    ("slider", "磨砂度", "frost"),
                    ("slider", "折射度", "refraction"),
                    ("slider", "饱和度", "saturation"),
                    ("slider", "色调浓度", "tint"),
                    ("slider", "信息卡浓度", "cardTint")
                );
                draw(
                    "note",
                    match field(&look::status(self.hwnd), "state") {
                        "running" => "rf-glass · 正在渲染",
                        "starting" => "正在启动玻璃渲染",
                        "off" => "已关闭玻璃渲染",
                        _ => "初始化失败，已切换为纯色",
                    },
                    "",
                );
            }
            1 => {
                rows!(
                    ("title", "播放与输出", ""),
                    ("toggle", "记住播放进度", "resume"),
                    ("choice", "硬件解码", "hw"),
                    ("choice", "HDR", "hdr"),
                    ("title", "跳转", ""),
                    ("choice", "定位方式", "seekMode"),
                    ("edit", "← 后退（秒）", "backward"),
                    ("edit", "→ 前进（秒）", "forward"),
                    (
                        "note",
                        "点击秒数输入 1 到 600，回车确认。按住 Shift 可临时切换关键帧和精确定位。",
                        ""
                    )
                );
            }
            2 => {
                rows!(
                    ("title", "图片与动图", ""),
                    ("toggle", "HDR 输出", "imgHdr"),
                    ("toggle", "播放动图", "imgAnim"),
                    (
                        "note",
                        "HDR 关闭时按 SDR 白点输出；动图支持 GIF、APNG、WebP、AVIF 与 JXL 序列。",
                        ""
                    ),
                    ("title", "查看与编辑", ""),
                    (
                        "note",
                        "滚轮缩放，拖动平移，R 旋转，E 进入编辑，I 显示相机与 EXIF 信息。",
                        ""
                    )
                );
            }
            3 => {
                rows!(
                    ("title", "NVIDIA RTX 视频增强", ""),
                    ("toggle", "视频超分辨率 · VSR", "vsr"),
                    ("toggle", "RTX 视频 HDR", "rtx"),
                    (
                        "note",
                        "RTX HDR 仅转换 SDR 片源。VSR 最高放大至 4K，已达 4K 时跳过。",
                        ""
                    ),
                    ("title", "NVIDIA VFG 插帧", ""),
                    ("toggle", "生成中间帧", "vfg"),
                    ("note", &self.vfg_state(), "")
                );
                if sys.download.is_some() {
                    draw("button", "取消下载", "cancelDownload")
                } else if !sys.installed {
                    draw("button", "下载组件", "download");
                    draw("button", "查看 NVIDIA 许可说明", "terms")
                }
                rows!(
                    ("choice", "帧率条件", "fpsLimit"),
                    ("choice", "分辨率条件", "resLimit"),
                    ("choice", "目标倍率", "multiple"),
                    ("toggle", "4K 倍速自适应插帧", "adaptiveVfg"),
                    (
                        "note",
                        "加速播放 4K 视频时，按约 75 fps 的输出目标调整补帧数量，优先保留原始帧。",
                        ""
                    )
                );
                if !sys.warning.is_empty() {
                    draw("note", &sys.warning, "")
                }
            }
            4 => {
                rows!(
                    ("title", "倍速快捷键", ""),
                    ("bind", "降低倍速", "down"),
                    ("bind", "提高倍速", "up"),
                    ("bind", "恢复原速", "normal"),
                    ("bind", "切换倍速", "toggle"),
                    ("choice", "切换目标", "fast"),
                    ("title", "固定倍速", "")
                );
                for i in 0..p["presets"].as_array().map_or(0, Vec::len) {
                    draw("preset", "", &i.to_string())
                }
                rows!(
                    ("button", "＋  添加固定倍速", "addRate"),
                    (
                        "note",
                        "输入 0.25 到 4，回车确认。点击右侧录入快捷键，按 Esc 取消，Delete 清除按键。",
                        ""
                    )
                );
            }
            _ => {
                rows!(
                    ("title", "资源管理器", ""),
                    ("choice", "外部视频打开方式", "externalOpen"),
                    ("toggle", "在览图中打开", "menu"),
                    ("button", "注册并设置默认应用", "defaults"),
                    ("toggle", "视频缩略图", "thumb"),
                    ("note", "默认播放器由你在 Windows 设置中选择。", ""),
                    ("button", "撤销系统集成", "unregister"),
                    ("title", "览图  0.0.1", ""),
                    ("toggle", "启动时自动检查更新", "autoUpdate"),
                    (
                        "note",
                        if sys.status.is_empty() {
                            "检查 GitHub 上的最新正式版"
                        } else {
                            &sys.status
                        },
                        ""
                    ),
                    (
                        "button",
                        if sys.checking {
                            "检查中…"
                        } else {
                            "检查更新"
                        },
                        "update"
                    ),
                    ("button", "项目主页", "home"),
                    ("button", "发布页", "releases"),
                    ("button", "重置播放器设置", "reset")
                );
            }
        }
        y + 8.
    }
}
