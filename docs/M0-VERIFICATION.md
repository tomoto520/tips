# Tips M0 技术验证记录（Linux 实测）

> 更新（MVP）：schema 已升级到 v3（`todos` + `settings`），主窗口默认尺寸调整为 380x680；
> `scripts/verify-linux.sh` 已同步这些期望，当前构建仍为 **18 PASS / 0 FAIL**。本文件下方保留的
> M0 原始记录（v2 / 600x640 等）为 M0 时点值；MVP 的验证与测试记录见 `docs/MVP-VERIFICATION.md`。

- 验证日期：2026-12-17（容器时间 UTC）
- 代码状态：未 commit / 未 push，全部改动保留在工作区
- 验证脚本：`scripts/verify-linux.sh`
- 证据目录：`docs/evidence/linux/`（原始报告、日志、xprop/xwininfo 输出、截图）

## 1. 结论速览

| 验证项 | 结果 | 说明 |
|--------|------|------|
| Rust workspace 骨架（app + core，按 GPUI 0.3.0 组织） | **通过** | `tips-app` 默认（gpui-component 1.0.0）与回退（纯 GPUI）两个 feature 路径均编译并实际运行通过 |
| 无边框置顶窗口（X11） | **通过** | `_MOTIF_WM_HINTS decorations=0`、`_NET_FRAME_EXTENTS=0,0,0,0`、`_NET_WM_STATE_ABOVE`（由 xfwm4 写入）；激活 peer 后主窗口仍在堆叠顺序上方 |
| 屏幕/窗口边缘吸附 | **通过** | 实测 5 个场景（屏幕左/上、右/下、阈值外不吸附、peer 右/上边缘、peer 左侧相邻）位置全部符合预期；core 单测覆盖几何逻辑 |
| 全局快捷键（Ctrl+Alt+Space） | **通过（仅 X11）** | `xdotool key ctrl+alt+space` 触发应用事件，计数 0→1；`global-hotkey 0.11` Linux 仅支持 X11，Wayland 需真机另行验证 |
| 托盘（ksni D-Bus） | **条件通过** | 提供 session D-Bus + `org.kde.StatusNotifierWatcher` 宿主后注册成功并显示；**无 session D-Bus 时失败，原始报错见第 4 节** |
| SQLite 初始化与迁移 | **通过** | 首次启动 `newly_applied=[1,2]`，重启 `[]`；`journal_mode=wal`、FTS5 命中、`integrity_check=ok`；回滚/增量升级/失败回滚有单测 |
| i18n 骨架 | **通过** | zh-CN 与 en 均实测；缺 key 回退英文/原 key；插值与目录一致性有单测 |
| gpui-component 1.0.0（Textarea / Markdown TextView / Theme / Root） | **通过** | 默认构建使用组件 UI 并成功渲染；`--no-default-features --features fallback-ui` 回退路径同样 18/18 通过 |
| Wayland + `WindowKind::LayerShell` | **未验证（需真实 Wayland 会话）** | 云端只有 Xorg + xfwm4，无 Wayland 合成器；不对此项给出通过结论 |
| Windows / macOS | **未验证（需真机）** | 已在 `docs/CROSS-PLATFORM.md` 列出逐项真机清单、构建/运行脚本与配置说明；Windows 目标已做交叉编译检查（默认与回退 feature 均通过），macOS 交叉检查被缺少 Darwin C 工具链/SDK 阻塞，原始报错见 4.5 |

验证脚本最终结果：**默认组件路径 18 PASS / 0 FAIL；回退路径 18 PASS / 0 FAIL**。

## 2. 实测环境与工程结构

```
OS:        Linux 6.18.5 x86_64 (Debian trixie container)
Display:   Xorg :99，1364x1024，WM = Xfwm4（无 compositor）
Rust:      rustc 1.100.1 / cargo 1.100.1
Session:   D-Bus 会话总线（地址取自 xfwm4 进程 environ）
Tray host: gtk-sni-tray-standalone 0.1.0.0（仅作 StatusNotifierWatcher 宿主，--no-strut）
辅助工具:  xdotool / xprop / xwininfo / wmctrl / scrot / dbus-send
```

### 工具链发现（必须记录）

GPUI 0.3.0 依赖的 `gpui-macros 0.3.0` 使用了 `str::trim_prefix`（unstable
`trim_prefix_suffix`），`gpui 0.3.0` 也使用了 Rust 1.96 尚不存在的 `drop_guard`。
最初使用环境自带的 **rustc 1.96.0 编译失败**，原始错误类型为：

```
error[E0658]: use of unstable library feature 'trim_prefix_suffix'
  --> gpui-macros-0.3.0/src/derive_inspector_reflection.rs:171:24
```

升级到官方发行版 **Rust 1.100.1** 后编译通过，因此仓库 `Cargo.toml` 声明
`rust-version = "1.100"`。Windows/macOS 真机需使用同等或更新 stable 工具链。

### 工程骨架

```
Cargo.toml                    workspace: crates/core + crates/app
crates/core/                  tips-core（无 UI 依赖）
  src/db.rs                   rusqlite bundled + WAL + FTS5 + 迁移/回滚
  migrations/0001_init.sql    notes + notes_fts + 触发器；对应 .down.sql
  migrations/0002_add_pinned.sql            加列 + 索引；对应 .down.sql
  src/i18n.rs                 JSON 目录、回退、插值、key 一致性检查
  locales/{zh-CN,en}.json
  src/snap.rs                 屏幕/窗口边缘吸附纯几何逻辑
crates/app/                   tips-app（GPUI 0.3.0，gpui_platform 启用 x11+wayland）
  src/main.rs                 CLI、SQLite 启动检查、托盘/快捷键、窗口创建
  src/view.rs                 无边框置顶主视图、吸附 observer、事件轮询、报告
  src/platform/linux.rs       x11rb + raw-window-handle：无边框/置顶/移动/初始定位
  src/platform/windows.rs     Win32 SetWindowLongPtr/SetWindowPos（待真机）
  src/platform/macos.rs       AppKit styleMask/level/框架原点（待真机）
  src/hotkey.rs               global-hotkey 0.11
  src/tray.rs                 tray-icon 0.28 ksni 后端 + 菜单/图标
  src/report.rs               JSON 验证报告
scripts/                      Linux 运行/验证脚本、Windows/macOS 构建运行脚本
docs/                         M0-VERIFICATION.md / CROSS-PLATFORM.md / evidence/
```

关键实现说明：

- GPUI 0.3.0 的 `Window` 有固有方法 `window_handle()`（返回 GPUI `AnyWindowHandle`），
  会遮蔽 `raw_window_handle::HasWindowHandle::window_handle()`；平台层用 UFCS
  `HasWindowHandle::window_handle(window)` 取得原生 XID/HWND/NSView。
- 无边框在 X11 上通过 `_MOTIF_WM_HINTS`（decorations=0）实现，因为当前桌面无
  compositor，GPUI 的 `WindowDecorations::Client` 会回退为 Server 装饰。
- 置顶通过向 root 发送 EWMH `_NET_WM_STATE` ClientMessage（ADD `_NET_WM_STATE_ABOVE`）
  实现，不直接改写该属性，因此 `xprop` 读到的是 WM 接受后的真实状态。
- xfwm4 默认窗口放置会忽略创建时的坐标；应用在窗口 map 后显式 `ConfigureWindow`
  到配置坐标（主窗口 100,100 600x640；peer 760,220 300x220），吸附观测在 1.2s
  稳定期后启用，避免启动阶段误触发。
- 吸附逻辑按轴选择最近候选（阈值 12 逻辑像素，包含屏幕边和其他窗口的边对齐/相邻）。
  注意：GPUI 0.3.0 Linux 的 `PlatformDisplay` 未覆写 `visible_bounds()`，吸附使用完整
  `bounds()`；有 panel strut 时 WM 会把窗口限制在工作区（实测 xfwm4 会把 y=0 夹到
  panel 底部 y=10），后续应将 Linux 工作区计入吸附。

## 3. Linux 实测明细（默认 gpui-component 构建）

运行命令：

```bash
DISPLAY=:99 scripts/verify-linux.sh --out m0-output/linux-component
```

原始摘要见 `docs/evidence/linux/summary-component.txt`，报告见
`docs/evidence/linux/report-component.json`。

| # | 项目 | 实测结果与证据 |
|---|------|----------------|
| 1 | 构建（默认 gpui-component 1.0.0） | PASS：`cargo build -p tips-app`（依赖解析到 gpui 0.3.0 / gpui_component 1.0.0 / gpui_platform 0.3.0） |
| 2 | core 单测 | PASS：`test result: ok. 20 passed; 0 failed`（snap 9、db 6、i18n 5） |
| 3 | 无边框窗口 | PASS：`xprop` → `_MOTIF_WM_HINTS = 0x2, 0x0, 0x0, 0x0, 0x0`；`_NET_FRAME_EXTENTS = 0, 0, 0, 0`；截图 `screenshot-component.png` 无标题栏/边框 |
| 4 | 置顶（属性） | PASS：`_NET_WM_STATE = _NET_WM_STATE_ABOVE, _NET_WM_STATE_FOCUSED` |
| 5 | 置顶（行为） | PASS：激活 peer 窗口后，主窗口仍位于 `_NET_CLIENT_LIST_STACKING` 中 peer 之上 |
| 6 | 初始定位 | PASS：main `100,100` `600x640`；peer `760,220` `300x220` |
| 7 | 吸附：屏幕左/上边缘 | PASS：`windowmove 5 7` → 实际 `0,0`，新增 1 条 snap 事件（left/left、top/top，均 target_window=null） |
| 8 | 吸附：屏幕右/下边缘 | PASS：`windowmove 763 379` → 实际 `764,384`，新增 1 条 snap 事件（left/left screen、bottom/bottom screen） |
| 9 | 阈值外不吸附 | PASS：`windowmove 300 300` → 保持 `300,300`，无新增事件 |
| 10 | 吸附：peer 右/上边缘 | PASS：`windowmove 1066 225` → 实际 `1060,220`（left→peer right、top→peer top，target_window=0） |
| 11 | 吸附：peer 左侧相邻 | PASS：`windowmove 154 120` → 实际 `160,120`（right→peer left，target_window=0） |
| 12 | 全局快捷键 | PASS：`xdotool key ctrl+alt+space` 后 `hotkey_events` 0→1，日志 `global hotkey pressed (count=1)`；`hotkey.registered=true` |
| 13 | 托盘（ksni） | PASS：`tray.initialized=true`；watcher 的 `RegisteredStatusNotifierItems` 返回 `org.kde.StatusNotifierItem-<pid>-1`；宿主托盘中可见图标（见 `docs/evidence/linux/tray-visible.png`） |
| 14 | SQLite 首次初始化 | PASS：schema v2，`newly_applied=[1,2]`，`journal_mode=wal`，`foreign_keys=true`，`fts5_compiled=true`，`integrity_check=ok`，FTS5 查询 `snap*` 命中 `Welcome to Tips`，`note_count=2` |
| 15 | SQLite 重开幂等 | PASS：第二次启动 `newly_applied=[]`，schema v2、note_count 保持 |
| 16 | i18n（zh-CN） | PASS：`locale=zh-CN`，标题 `Tips — M0 技术验证`，`missing_keys=[]` |
| 17 | i18n（en） | PASS：第二次启动 `--locale en`，标题 `Tips — M0 Tech Spike`，`missing_keys=[]` |
| 18 | 回退 UI 路径 | PASS：`TIPS_CARGO_FLAGS="--no-default-features --features fallback-ui" scripts/verify-linux.sh --out m0-output/linux-fallback` → 18 PASS / 0 FAIL，见 `docs/evidence/linux/summary-fallback.txt`、`screenshot-fallback.png` |

### 截图证据

- 组件 UI：`docs/evidence/linux/screenshot-component.png`
  （无边框主窗口 + 状态区 + 主题 + Textarea + Markdown TextView 预览 + peer 窗口）
- 回退 UI：`docs/evidence/linux/screenshot-fallback.png`
  （纯 GPUI 深色面板，同样的功能状态）
- 托盘宿主显示图标：`docs/evidence/linux/tray-visible.png`

## 4. 原始失败/报错记录（未跳过、未改判）

### 4.1 无 session D-Bus 时的托盘初始化失败（保留原始报错）

在未设置 `DBUS_SESSION_BUS_ADDRESS` / `XDG_RUNTIME_DIR` 的非桌面会话 shell 中启动
`--no-hotkey` 应用，`report.json` 中记录（原始文件：
`docs/evidence/linux/report-tray-no-dbus.json`、日志 `app-tray-no-dbus.log`）：

```json
{
  "tray": {
    "backend": "tray-icon 0.28 ksni",
    "initialized": false,
    "error": "D-Bus connection error: Failed to connect to address `unix:path=/run/user/1000/bus`: No such file or directory (os error 2)"
  }
}
```

结论：托盘代码路径在该环境无法初始化，属于环境缺少 D-Bus 会话总线；
在设置会话总线并运行 StatusNotifierWatcher 宿主后通过（见第 3 节 #13）。
真实桌面（KDE/GNOME 扩展/Waybar 等）需真机确认宿主行为。

### 4.2 无 StatusNotifierWatcher 的桌面（如纯 Xfce 面板）

本环境 xfce4-panel 未运行且只有 XEmbed systray 插件，没有
`org.kde.StatusNotifierWatcher`。ksni 服务可以注册到 D-Bus 并导出
`org.kde.StatusNotifierItem-<pid>-1`，但**没有 SNI 宿主时托盘图标不会被显示**。
M0 验收使用了 `gtk-sni-tray-standalone --watcher` 作为宿主来验证完整显示链路；
该前置条件已在 `docs/CROSS-PLATFORM.md` 中说明。

### 4.3 工作区 strut 对贴顶吸附的影响（测试环境发现）

首次使用带 strut 的托盘宿主栏（顶部 10px）运行验证时，应用请求吸附到
`y=0`，但 xfwm4 将窗口限制到工作区顶部，实际位置为 `y=10`，该场景按实际结果
判为 FAIL。将测试宿主改为 `--no-strut` 后，吸附结果为 `0,0` 通过。根本原因是
GPUI 0.3.0 Linux 未实现 `visible_bounds()`，应用使用完整屏幕 bounds 计算吸附；
后续应在 Linux 平台层读取 `_NET_WORKAREA` 或用 `visible_bounds()`。

### 4.4 交叉编译检查的失败与修复记录

额外对非本机目标执行了 `cargo check`（仅编译检查，不运行）：

```bash
rustup target add x86_64-pc-windows-gnu aarch64-apple-darwin
cargo check -p tips-app --no-default-features --features fallback-ui --target x86_64-pc-windows-gnu
cargo check -p tips-app --target x86_64-pc-windows-gnu
cargo check -p tips-app --no-default-features --features fallback-ui --target aarch64-apple-darwin
```

- **Windows**：第一次检查因 `gpui` 的 Windows manifest 资源编译缺少
  `x86_64-w64-mingw32-windres` / `x86_64-w64-mingw32-gcc` 失败（原始报错：
  `NotAttempted("x86_64-w64-mingw32-windres")`、`x86_64-w64-mingw32-gcc: not found`）。
  安装 `binutils-mingw-w64-x86-64` 与 `gcc-mingw-w64-x86-64` 后，编译器发现并报出我们
  Windows 平台代码的真实错误：

  ```
  error[E0425]: cannot find value `SWP_NOZORDER` in this scope
    --> crates/app/src/platform/windows.rs:81:43
  ```

  已补充导入该常量；随后 **fallback-ui 与默认 gpui-component 两种 feature 的
  `--target x86_64-pc-windows-gnu` cargo check 均通过**（exit 0，见
  `docs/evidence/linux/cross-check-targets.txt`）。这只证明 Rust 代码可编译，
  不代表 Windows 运行时/行为已验证，运行时项仍按 `docs/CROSS-PLATFORM.md` 真机验收。
- **macOS**：交叉检查在 `libsqlite3-sys` 的 bundled C 代码编译阶段被阻塞——Linux 上
  没有可用的 Darwin 交叉 C 编译器/SDK，原始报错：

  ```
  cargo:warning=cc: error: unrecognized command-line option '-arch'
  cargo:warning=cc: error: unrecognized command-line option '-mmacosx-version-min=11.0'
  error occurred in cc-rs: command did not execute successfully (status code exit status: 1):
  "cc" ... "-arch" "arm64" "-mmacosx-version-min=11.0" ... "-c" "sqlite3/sqlite3.c"
  ```

  因此 macOS 平台代码（`platform/macos.rs` 与 GPUI macOS 后端）**未完成编译检查**，
  需要真机（Xcode CLT）构建并逐项验证。

### 4.5 未验证项（不判为通过）

- Wayland + `WindowKind::LayerShell`：无 Wayland 合成器，未运行。
- 全局快捷键在 Wayland：`global-hotkey 0.11` 仅支持 X11，未验证且预期失败。
- HiDPI / 多显示器 / 中文输入法（fcitx5/ibus）：当前单屏 1x 无输入法环境，未验证。
- Windows / macOS：无法在云端运行，真机验证项与脚本见 `docs/CROSS-PLATFORM.md`。

## 5. 关键运行命令

```bash
# 1) 运行 core 单测（吸附/数据库迁移/i18n）
cargo test -p tips-core

# 2) 默认组件 UI 构建并运行（需要 X display；CI 可用 Xvfb + WM）
cargo build -p tips-app
DISPLAY=:99 ./target/debug/tips-app --data-dir m0-output/run/data \
  --report m0-output/run/report.json --peer-window

# 3) 自动验证脚本（默认 gpui-component）
DISPLAY=:99 scripts/verify-linux.sh --out m0-output/linux-component

# 4) 回退 UI 路径验证
DISPLAY=:99 TIPS_CARGO_FLAGS="--no-default-features --features fallback-ui" \
  scripts/verify-linux.sh --out m0-output/linux-fallback

# 5) 简易启动脚本（自动发现会话 D-Bus、必要时启动 SNI 宿主）
scripts/run-linux.sh --peer-window

# 6) 无 session D-Bus 复现托盘原始报错
env -u DBUS_SESSION_BUS_ADDRESS -u XDG_RUNTIME_DIR DISPLAY=:99 \
  ./target/debug/tips-app --data-dir /tmp/tips-nodbus/data \
  --report /tmp/tips-nodbus/report.json --no-hotkey
```

## 6. 交付物与后续建议

- 关键文件：`Cargo.toml`、`crates/core/src/{db,i18n,snap}.rs`、
  `crates/app/src/{main,view,report,hotkey,tray}.rs`、
  `crates/app/src/platform/{mod,linux,windows,macos}.rs`、
  `scripts/{run-linux,verify-linux,build-windows,run-windows,build-macos,run-macos}.*`、
  `docs/CROSS-PLATFORM.md`、`docs/evidence/linux/*`。
- 建议在 M1 前完成：真机验证 Windows/macOS 清单；Linux 下实现工作区
  (`visible_bounds`) 与 Wayland LayerShell/热键替代方案；确认托盘在目标发行版
  的 SNI 宿主；确定 gpui-component 作为默认 UI 还是保留回退开关的策略。
