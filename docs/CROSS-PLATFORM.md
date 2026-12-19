# Windows / macOS 真机验证清单与构建说明

本文档对应 M0 技术验证中无法在云端 Linux 环境执行的部分。Linux/X11 的实际运行结果见
`docs/M0-VERIFICATION.md`。

## 1. 工具链与依赖

所有平台统一要求：

- **Rust stable ≥ 1.100**（`Cargo.toml` 的 `rust-version = "1.100"`）。
  GPUI 0.3.0 使用了 Rust 1.96 尚未稳定的 `drop_guard`、`str::trim_prefix`
  等 API；在 Linux 上用 `rustc 1.100.1` 验证通过。
- SQLite 由 `rusqlite 0.44` 的 `bundled` 特性随 crate 编译，自带 FTS5，
  不依赖系统 SQLite。
- 默认 UI 后端为 `gpui-component 1.0.0`；可用
  `--no-default-features --features fallback-ui` 切换到纯 GPUI 回退路径。

### Windows（Windows 10 1903+ / Windows 11，x64 或 arm64）

- 安装 **Visual Studio 2022 Build Tools**，勾选 **“使用 C++ 的桌面开发”**
  （Desktop development with C++，含 MSVC v143 x64/x86 生成工具 `Microsoft.VisualStudio.Component.VC.Tools.x86.x64`）
  与 **Windows SDK 10.0.19041+**；在“单个组件”中确保安装 **Windows SDK for Desktop C++ x64/x86**
  （提供 `...\Windows Kits\10\bin\<版本>\x64\rc.exe`）。
  - 可用 winget 一次安装工作负载（需管理员权限，安装后重开终端）：
    `winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`
- 安装 Rust：`winget install Rustlang.Rustup` 或 <https://rustup.rs>，然后
  `rustup default stable`（Rust stable ≥ 1.100）。
- 可选：GPU 驱动需支持 Vulkan 或 Direct3D 12（GPUI/wgpu 使用）。

#### 为什么普通终端里 `cargo run` 会报 `RC.EXE` 失败

`gpui 0.3.0` 默认启用 `windows-manifest` feature。其 `build.rs` 在
`CARGO_CFG_TARGET_OS=windows` 时执行：

```rust
embed_resource::compile(rc_file, embed_resource::ParamsIncludeDirs([resource_dir]))
    .manifest_required()
    .unwrap();
```

其中 `rc_file = resources/windows/gpui.rc`，`resource_dir = resources/windows`，
`.unwrap()` 位于 `gpui-0.3.0/build.rs:46:10`。`embed-resource 3.0.12` 在 Windows MSVC 下：

- 选择资源编译器：先看 `RC_$TARGET`（`RC_x86_64-pc-windows-msvc`）、
  `RC_${TARGET//-/_}`（`RC_x86_64_pc_windows_msvc`）、`RC`；若都未设置，则按 `HOST`
  架构（`x86_64` → x64）从注册表
  `HKLM\SOFTWARE\Microsoft\Windows Kits\Installed Roots\KitsRoot10` 查找
  `<root>\bin\<版本>\x64\rc.exe`，再回退到 PATH 中的 `rc.exe`。
- 实际执行：`rc.exe /fo <OUT_DIR>\<prefix>.lib /I <OUT_DIR> /I <gpui>\resources\windows
  <gpui>\resources\windows\gpui.rc`（并通过 `cc::windows_registry` 追加 `INCLUDE` 头文件路径；
  `.lib` 资源通过 `cargo:rustc-link-arg-bins=...` 链接进二进制）。
- 如果 `rc.exe` 不在 PATH、只命中了 x86/ARM64 的 `rc.exe`，或 x64 Windows SDK 头文件/`INCLUDE`
  环境缺失，`rc.exe` 以非零码退出，`embed-resource` 返回
  `Err("RC.EXE failed to compile specified resource file")`，`gpui` 的 `build.rs`
  随即裸 panic。**这不是 tips 代码错误**。

#### 构建与运行（推荐包装脚本）

`scripts/windows-dev.ps1` 会做完整预检并执行传入的 cargo 命令：

1. 用 `vswhere.exe`（`%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe`）
   定位 VS 2022 Build Tools（版本 17.x，要求 `Microsoft.VisualStudio.Component.VC.Tools.x86.x64`）；
2. 调用 VS 的 `VC\Auxiliary\Build\vcvars64.bat`，将其环境变量导入当前进程；
3. 执行 `where.exe rc.exe`，要求结果包含 `...\x64\rc.exe`，否则直接给出修复指引并退出；
4. 把校验通过的 x64 路径写入 `RC` / `RC_x86_64-pc-windows-msvc` / `RC_x86_64_pc_windows_msvc`，
   确保 `embed-resource` 使用 x64 编译器；
5. 执行传入的命令（不带参数时默认 `cargo run -p tips-app`）。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo run -p tips-app
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo build -p tips-app
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo test --workspace
```

安装 `just` 后可用仓库根目录 `justfile`：

```powershell
just check-windows   # 仅预检 VS 2022 x64 环境与 rc.exe
just run-windows     # cargo run -p tips-app
just build-windows   # cargo build -p tips-app（可追加 --release）
just test-windows    # cargo test --workspace
```

**直接运行 `cargo run` / `cargo build` 时**，必须先在能提供 x64 MSVC 环境的终端里执行：从开始菜单打开
**“x64 Native Tools Command Prompt for VS 2022”**，或先执行 `vcvars64.bat`，并确认：

```powershell
where.exe rc.exe
# 期望: C:\Program Files (x86)\Windows Kits\10\bin\<版本>\x64\rc.exe
cargo run -p tips-app
```

预检失败（找不到 `rc.exe`、只有 x86/ARM64 路径、未安装 VS 2022 或 C++ x64/x86 组件）时，脚本会直接输出
可复制指引：在 Visual Studio Installer 的 Build Tools 2022 → 修改中勾选“使用 C++ 的桌面开发”与
Windows SDK 的 Desktop C++ x64/x86 组件，或改用 x64 Native Tools 命令行。

原有脚本已自动委托 `windows-dev.ps1` 初始化环境与预检，可继续使用：

```powershell
pwsh -File scripts\build-windows.ps1            # release
pwsh -File scripts\build-windows.ps1 -DebugMode # debug
pwsh -File scripts\run-windows.ps1 -Release     # 运行并生成 m0-output\windows\report.json
```

> Release 构建还会要求 Windows SDK 的 `fxc.exe` 编译 GPUI D3D11 shader（位于 SDK
> `bin\<版本>\x64\fxc.exe`，随 `vcvars64.bat` 加入 PATH；也可用 `GPUI_FXC_PATH` 指定）。
> Windows 真机仍由用户验证。

### macOS（macOS 13+，Apple Silicon 或 Intel）

- 安装 Xcode Command Line Tools：`xcode-select --install`。
- 安装 Rust：`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`。
- 构建与运行：

```bash
scripts/build-macos.sh              # release
scripts/build-macos.sh --debug      # debug
scripts/run-macos.sh --release      # 生成 m0-output/macos/report.json
```

> 说明：M0 仅在 Linux 上实际运行过。Windows/macOS 平台代码位于
> `crates/app/src/platform/{windows,macos}.rs`，均通过 `raw-window-handle`
> 的 `HasWindowHandle` 获取原生句柄。
> 已额外完成 Windows 目标的交叉编译检查：在 Linux 上安装
> `rustup target add x86_64-pc-windows-gnu` 及 mingw `windres/gcc` 后，
> `cargo check -p tips-app --target x86_64-pc-windows-gnu` 在默认
> `gpui-component-ui` 与 `fallback-ui` 两种 feature 下均通过（不代表运行时已验证）。
> macOS 目标交叉检查因缺少 Darwin C 工具链/SDK 在 `libsqlite3-sys` 的 C 编译阶段
> 被阻塞（`cc: error: unrecognized command-line option '-arch'`），需在 Mac 真机上
> 用 Xcode CLT 构建并完成下列验证。

## 2. 应用参数（所有平台通用）

```
tips-app [options]
  --data-dir <DIR>          SQLite 数据目录（Linux: ~/.local/share/tips，
                            macOS: ~/Library/Application Support/tips，
                            Windows: %APPDATA%\tips）
  --locale <zh-CN|en>       UI 语言（默认 zh-CN）
  --report <FILE>           输出 JSON M0 验证报告
  --peer-window             打开第二个窗口作为窗口边缘吸附目标
  --snap-threshold <PX>     吸附阈值（逻辑像素，默认 12）
  --main-bounds <x,y,w,h>   主窗口初始位置/尺寸（默认 100,100,600,640）
  --peer-bounds <x,y,w,h>   peer 窗口位置/尺寸（默认 760,220,300,220）
  --no-tray                 跳过托盘初始化
  --no-hotkey               跳过全局快捷键注册
```

`--report` 字段：`window`（raw handle、borderless/topmost 结果）、`db`
（schema 版本、迁移、WAL、FTS5）、`i18n`、`hotkey`、`tray`、`snap.events`
（每次吸附的 from/to/hits）、`hotkey_events`、`errors`。

## 3. Windows 真机验证项

| # | 验证项 | 操作步骤 | 通过标准 |
|---|--------|----------|----------|
| W0 | VS 环境预检 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only` | 输出 `Preflight OK`，`where.exe rc.exe` 为 `...\x64\rc.exe` |
| W1 | 构建与启动 | 运行 `scripts\run-windows.ps1 -Release` | 进程启动，`report.json` 中 `window.platform="windows"`、`raw_handle` 为 `hwnd:0x...`，窗口可见 |
| W2 | 无边框窗口 | 观察窗口并截图；用 Spy++/WinSpy 查看窗口样式 | 无标题栏/系统边框；`platform/windows.rs` 通过 `SetWindowLongPtrW(GWL_STYLE)` 去掉 `WS_CAPTION/WS_THICKFRAME/WS_BORDER` 并加 `WS_POPUP`，需确认 GPUI 首帧后样式生效且窗口仍可正常渲染/接收输入 |
| W3 | 置顶 | 打开资源管理器/记事本并激活；按 Alt+Tab 切换 | 主窗口始终位于其他普通窗口之上；`SetWindowPos(HWND_TOPMOST)` 生效，切换后仍保持 topmost |
| W4 | DPI 缩放（100%/150%/200%） | 在系统显示设置切换缩放并重启应用 | 窗口无模糊/尺寸错乱；`platform::move_window` 中 `logical * scale_factor` 换算后吸附位置准确 |
| W5 | 多显示器与负坐标 | 双屏（不同分辨率/缩放、主屏左侧副屏）重复吸附测试 | 窗口吸附到所在显示器（`window.display(cx)`）的左/右/上/下边缘正确；负坐标显示器不跑偏 |
| W6 | 屏幕边缘吸附 | 拖动或使用工具把主窗口移到距屏幕边缘 ≤12px 处 | 记录 `snap.events` 并贴边；距边缘 >12px 不吸附 |
| W7 | 窗口边缘吸附 | 启用 `--peer-window`，把主窗口拖到 peer 窗口上下左右相邻/对齐位置 | 主窗口贴到 peer 边缘（`target_window=0`）；peer 窗口本身不吸附 |
| W8 | 全局快捷键 | 让主窗口失焦，按 `Ctrl+Alt+Space` | `report.hotkey_events` 计数增加、日志出现 `global hotkey pressed`；重复注册冲突时 `hotkey.error` 保留原始系统错误 |
| W9 | 托盘（Shell_NotifyIcon） | 查看通知区域图标、tooltip、右键菜单，点击 Show/Quit | 图标与 tooltip 正常显示；菜单项显示当前语言；Show 激活窗口，Quit 退出进程且无残留 |
| W10 | SQLite | 检查 `report.db`，再次启动应用 | 首次 `newly_applied=[1,2,3]`，重启后为空；`journal_mode=wal`、`fts5_compiled=true`；数据库位于 `%APPDATA%\tips\tips.db` |
| W11 | i18n | 分别以 `--locale zh-CN` / `--locale en` 启动 | 界面与托盘菜单文本切换；`missing_keys=[]` |
| W12 | gpui-component 与回退 | 分别用默认 feature 与 `--no-default-features --features fallback-ui` 构建运行 | 两条路径均可显示窗口；默认路径下 `Textarea` 输入、Markdown 预览与主题正常 |
| W13 | 中文输入法（IME） | 在 Textarea 中切换微软拼音输入中文 | 候选框正常、提交文本正确（GPUI Windows IME 需实测） |

## 4. macOS 真机验证项

| # | 验证项 | 操作步骤 | 通过标准 |
|---|--------|----------|----------|
| M1 | 构建与启动 | 运行 `scripts/run-macos.sh --release` | 应用启动并显示窗口；`report.json` 中 `window.raw_handle` 为 `nswindow:0x...` |
| M2 | 无边框窗口 | 观察窗口并截图 | 无标题栏/红黄绿按钮；`platform/macos.rs` 清除 `NSWindowStyleMask` 的 titled/closable/miniaturizable/resizable 位，需确认窗口仍可接收键盘/鼠标事件、仍可被程序移动 |
| M3 | 置顶 | 激活 Finder/浏览器后按 Cmd+Tab | 主窗口保持悬浮（`setLevel: NSFloatingWindowLevel`）；切换桌面/全屏空间行为符合预期（必要时调整 `collectionBehavior`） |
| M4 | 坐标系与吸附位置 | 把窗口移到屏幕左上/右下/副屏，检查 `snap.events` 与实际位置 | **重点**：AppKit `setFrameOrigin` 使用屏幕左下角原点，而 GPUI 的 `Bounds` 原点在左上角；`platform/macos.rs::move_window` 目前直接传入 `x,y`，必须真机验证并改为 `screenFrame.height - (y + windowHeight)` 等坐标翻转逻辑后再签字通过 |
| M5 | 屏幕/窗口边缘吸附 | 同 W6/W7（拖动或脚本移动窗口） | 屏幕边缘、peer 窗口边缘吸附正确；菜单栏/刘海区域的可用工作区行为需确认 |
| M6 | Retina / 缩放 | 内建 Retina 屏与外接 1x 屏之间移动窗口 | 逻辑/物理像素换算正确，位置不漂移 |
| M7 | 全局快捷键 | 主窗口失焦时按 `Ctrl+Alt+Space` | `report.hotkey_events` 增加；如系统/其他应用占用或需要辅助功能权限，记录原始错误（`hotkey.error`） |
| M8 | 托盘（NSStatusItem） | 查看菜单栏图标、点击菜单，点 Show/Quit | 图标显示正常（当前为彩色 32x32 PNG，可后续改 template image）；菜单项文本正确、Quit 生效 |
| M9 | SQLite 与 i18n | 检查 `~/Library/Application Support/tips/tips.db` 及报告，切换 `--locale` | 迁移幂等、WAL、FTS5 正常；中英文文本正常渲染（含中文字体回退） |
| M10 | gpui-component 与回退 | 同 W12 | 默认组件路径与回退路径均可构建运行；Textarea / Markdown 预览 / 主题正常 |
| M11 | 中文输入法（IME） | 在 Textarea 中切换系统拼音输入中文 | 组合输入与候选显示正常 |
| M12 | 应用打包基础 | `cargo build --release` 后直接运行二进制 | 应用正常成为前台应用（ActivationPolicy/菜单栏）；签名/公证不在 M0 范围 |

## 5. Linux 待真机/真实会话补充项

云端 Linux 环境为 Xorg + xfwm4（无合成器、无真实托盘宿主），以下项需在真实桌面补验：

| # | 验证项 | 原因/备注 |
|---|--------|-----------|
| L1 | Wayland + `WindowKind::LayerShell` | GPUI 0.3.0 内置 LayerShell（Linux + Wayland）；本环境无 Wayland 合成器。需在 sway/wlroots 或 GNOME/KDE Wayland 会话验证无边框置顶/层壳行为，并保留 X11 回退 |
| L2 | 全局快捷键（Linux） | `global-hotkey 0.11` 在 Linux **仅支持 X11**；Wayland 下注册会失败，需确认报告保留原始错误并规划替代方案（如桌面 portal/用户配置） |
| L3 | 托盘真实宿主 | 本次使用 session D-Bus + `gtk-sni-tray-standalone --watcher` 宿主验证 ksni 注册与显示；真实环境中需在 KDE Plasma / GNOME（AppIndicator 扩展）/ Waybar 等 SNI 宿主验证图标、菜单点击与 tooltip |
| L4 | 有合成器的 X11 桌面 | 当前无 compositor，GPUI 回退到 server-side margins + 我们通过 `_MOTIF_WM_HINTS` 强制无边框；需在带合成器的桌面验证圆角/阴影与 `WindowDecorations::Client` 行为 |
| L5 | HiDPI / 多显示器 X11 | 本次为 1364x1024 @1x 单屏；多屏/缩放需复测 |
| L6 | 中文输入法 | 需在 fcitx5/ibus 环境验证 Textarea 输入 |

## 6. 已知限制与回退路径

- **gpui-component 1.0.0** 精确依赖 `gpui 0.3.0`。若组件后端在某个平台构建/运行失败，使用
  `cargo build -p tips-app --no-default-features --features fallback-ui`
  即可走纯 GPUI 渲染路径；业务核心（core）不依赖 UI。
- **tray-icon 0.28** 在 Linux 使用 `default-features = false, features = ["ksni"]`，
  避免 `libappindicator` 的 GTK 主循环与 GPUI 冲突；Windows/macOS 仍走各自原生后端。
  ksni 依赖 D-Bus 会话总线与 `org.kde.StatusNotifierWatcher`。
- **global-hotkey 0.11** 在 Linux 仅 X11；Windows/macOS 使用系统原生全局热键实现。
- **GPUI 0.3.0 为 pre-1.0**：`Window::window_handle()` 固有方法会遮蔽
  `raw_window_handle::HasWindowHandle::window_handle()`，代码中使用 UFCS 显式调用 trait 方法。
- 我们不在 M0 中实现完整业务功能/打包签名；以上脚本只覆盖构建、运行与验证报告生成。

## 7. MVP 新增功能的真机验证项（Windows / macOS）

MVP 在 Linux/X11 上已实测通过（见 `docs/MVP-VERIFICATION.md`）。Windows/macOS 真机除上述
清单外，还需补验以下 MVP 功能（Windows 目标的 `cargo check` 已通过默认与 fallback 两条路径）：

| # | 验证项 | 操作步骤 | 通过标准 |
|---|--------|----------|----------|
| P1 | 窄窗主界面（380x680） | 启动应用，观察笔记/待办/设置三个页签 | 卡片式列表、圆角、阴影、深浅主题正常；窗口可缩放且最小 320x480；置顶与吸附不回退 |
| P2 | 笔记 CRUD + 自动保存 | 新建、输入标题/正文、切换笔记、删除 | 输入停顿约 450ms 后写入 SQLite；切换/失焦立即保存；删除后选中下一条或空状态 |
| P3 | 待办 CRUD | 添加（回车或按钮）、勾选完成、删除 | 完成项置底并带删除线；重启后勾选状态恢复 |
| P4 | 中英文切换 | 顶部语言按钮与设置页切换 | 界面与占位符即时切换；`settings.language` 持久化；重启恢复 |
| P5 | Markdown 预览 + 图片插入 | 预览模式渲染标题/列表/粗体；插入本地 PNG/JPG/GIF/WebP | 图片复制到 `<数据目录>/images/` 并以 `![alt](images/...)` 插入；非图片/缺失路径给出错误提示且不关闭弹窗；Windows 路径分隔符与盘符需实测 |
| P6 | 设置页（主题/快捷键） | 切换浅色/深色；修改全局快捷键并应用；输入非法组合 | 主题即时切换且重启恢复；快捷键先解绑旧值再注册新值，冲突/非法时保留旧值并显示原始错误；`settings.hotkey` 持久化 |
| P7 | 本地图片路径解析 | 在 Windows/macOS 上用绝对路径插入图片并在预览中显示 | 相对路径 `images/...` 基于应用数据目录正确解析（macOS 需确认 `~/Library/Application Support/tips/images`） |
