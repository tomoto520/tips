# Tips

Tips 是一个基于 **Rust + GPUI 0.3.0 + gpui-component** 的轻量跨平台桌面笔记应用：无边框置顶小窗、笔记与 Markdown 预览、待办、图片插入、中英文切换、系统托盘、全局快捷键、SQLite 持久化、备份/恢复与自启动。

- 版本：0.1.0（`Cargo.toml` 当前版本；下一次发布 v0.1.2 的准备清单见 [docs/RELEASE-v0.1.2-CHECKLIST.md](docs/RELEASE-v0.1.2-CHECKLIST.md)）
- 许可证：Apache-2.0
- 支持平台：Linux (X11，Wayland 部分可用)、Windows、macOS

## 功能概览

- **笔记**：卡片列表、标题/正文编辑、防抖自动保存、删除、Markdown 预览、插入图片（系统文件选择器，失败时回退路径输入，图片复制到数据目录 `images/`）。
- **待办**：新建、勾选完成、删除、完成计数。
- **持久化**：SQLite（schema v4，WAL/FTS5），启动恢复笔记、待办、语言、主题、快捷键与备份设置。
- **外观与语言**：浅色/深色主题、简体中文/English，托盘菜单随语言动态刷新。
- **系统集成**：无边框置顶、屏幕/窗口边缘吸附、全局快捷键（Linux X11）、系统托盘菜单、单实例（重复启动唤醒已有窗口）、开机自启动（Linux XDG / Windows Run 键 / macOS LaunchAgents）。
- **数据安全**：手动/启动时/每日备份、Markdown 导出、`--restore` 校验 schema 后恢复（恢复前自动备份当前库）、删除笔记清理孤儿图片。

## 下载与运行

发行版产物见 GitHub Releases 或 `dist/`：

| 平台 | 产物 | 运行方式 |
|------|------|----------|
| Linux x86_64 | `tips-linux-x86_64.tar.gz` / `.deb` | 解压后 `./tips-app`；或 `sudo dpkg -i tips_*.deb` 后运行 `tips-app` |
| Windows x86_64 | `tips-windows-x86_64.zip` | 解压后运行 `tips-app.exe`（**未 Windows 真机验证**） |
| macOS | `tips-macos-*.tar.gz`（`.app`） | 解压后打开 `Tips.app`（需在 macOS 构建；当前未签名） |

> 所有产物目前**未签名**：Windows 可能出现 SmartScreen 提示，macOS 可能被 Gatekeeper 拦截，需手工允许；详见 [docs/RELEASE.md](docs/RELEASE.md)。

Linux 运行依赖 GTK 3、X11（或 XWayland）、xkbcommon、Vulkan/OpenGL 驱动等桌面基础库。首次运行后数据默认保存在 `~/.local/share/tips/`（Linux）。

## 命令行

```bash
tips-app --help
tips-app --data-dir ~/.local/share/tips --locale en --theme dark
tips-app --backup ./backup-dir
tips-app --export-notes ./export-dir
tips-app --restore ./backup-or-export-dir
tips-app --backup-schedule off|startup|daily|both
tips-app --install-autostart | --remove-autostart
```

## 从源码构建

```bash
cargo build -p tips-app            # 调试构建
cargo build --release -p tips-app  # 发布构建
cargo test --workspace
```

Linux 依赖（Debian/Ubuntu）：

```bash
sudo apt-get install build-essential pkg-config libgtk-3-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libxcb1-dev libvulkan-dev libasound2-dev \
  libssl-dev libx11-dev libxrandr-dev libxi-dev libxcursor-dev libxinerama-dev
```

### Windows 原生构建（MSVC）

**在普通 PowerShell/CMD 中直接执行 `cargo run` 已可用**，无需先打开 x64 Native Tools 命令行，也不依赖记忆包装脚本。

```powershell
cargo run                    # 在仓库根目录或仓库内任意子目录均可
cargo run -p tips-app
cargo build -p tips-app
cargo test --workspace
```

#### 根因与仓库级自动修复

`gpui 0.3.0` 默认启用 `windows-manifest`，其 `build.rs:46` 调用 `embed-resource 3.0.12` 编译 `resources/windows/gpui.rc`，失败时 panic：

```text
error: failed to run custom build command for `gpui v0.3.0`
thread 'main' panicked at gpui-0.3.0\build.rs:46:10:
called `Result::unwrap()` on an `Err` value: Failed("RC.EXE failed to compile specified resource file")
```

这不是 tips 代码错误。`embed-resource 3.0.12` 在 Windows MSVC 下的精确行为（`src/lib.rs`、`src/windows_msvc.rs`）：

1. **rc.exe 选择优先级**：`RC_<TARGET>`（`RC_x86_64-pc-windows-msvc`）→ `RC_<TARGET 中 '-' 换 '_'>`（`RC_x86_64_pc_windows_msvc`）→ `RC` → 注册表 `KitsRoot10`（遍历 `<root>\bin\*`，**未排序**，取第一个含 `x64\rc.exe` 的版本目录）→ `KitsRoot81`/`KitsRoot` → `CurrentInstallFolder` → vswhom → 最后回退 PATH 中的 `rc.exe`。
2. 任一 `RC*` 变量存在时，其值被直接作为可执行文件传给 `Command::new`（不校验扩展名、不拆分参数），且 **embed-resource 会跳过自身的 SDK INCLUDE/`cl.exe` 收集**，所以启动器必须自己补齐环境。
3. 失败信息 `failed to compile...` 对应 `.status()` 返回非零（rc.exe 已启动但退出非零）；`Command::new` 本身失败则会报 `Are you sure you have RC.EXE...`。
4. `.status()` 继承 stdio，**rc.exe 的 stderr 没有被 embed-resource 吞掉**；Cargo 会在 `failed to run custom build command` 的 `--- stdout` / `--- stderr` 块中显示。若日志里只剩 `--- stdout` 而完全没有 `--- stderr`，通常是旧启动器只写 stderr、没有 stdout 镜像也没有落盘，粘贴或终端采集只截到了 stdout 段；现在启动器把失败诊断同时写入 stderr、stdout 与 `target\win-rc-last.log`，不再依赖 stderr 段是否被保留。
5. `gpui.rc` 只有 `#define RT_MANIFEST 24` 和 `1 RT_MANIFEST "gpui.manifest.xml"`，**没有 `#include`**，它需要的是通过 `/I resources\windows`（embed-resource 传入）找到同目录的 `gpui.manifest.xml`，并不依赖 `windows.h` 等头文件；常见根因是 PATH/`RC` 命中错误或损坏的 rc.exe、`KitsRoot10` 下版本目录被无序选中、或 x64 MSVC/SDK 环境缺失。

仓库级自动修复：

- [`.cargo/config.toml`](.cargo/config.toml) 的 `[env]` 将 `RC_x86_64-pc-windows-msvc` 与 `RC_x86_64_pc_windows_msvc` 设为 `{ value = "scripts/win-rc-launcher.cmd", relative = true, force = true }`。Cargo 将 `relative` 路径解析为**仓库根绝对路径**，因此在仓库任意工作目录运行 `cargo run` 都会注入给 `gpui` 的 build script；`force = true` 防止外部同名变量绕过仓库启动器；只覆盖 MSVC 目标且不设置通用 `RC`，因此用户已有的 `RC`（例如 `A:\Apps\WinSDK\bin\10.0.26100.0\x64\rc.exe`）会原样传给启动器作为首选候选，也不影响 Linux/MinGW（`x86_64-pc-windows-gnu` 的 windres）交叉检查。
- `RC` 指向 `.cmd` 是允许的：Rust 标准库在 Windows 上识别 `.bat`/`.cmd` 扩展名并通过 `cmd.exe` 执行（参数转义已含 BatBadBut 修复，Rust ≥1.77.2；本项目要求 ≥1.100）。[`scripts/win-rc-launcher.cmd`](scripts/win-rc-launcher.cmd) 用 `%~dp0` 定位同目录脚本（build script 的工作目录是 cargo registry 里的 `gpui-0.3.0`，相对路径会指错），设置防递归标记/深度，转交 [`scripts/win-rc.ps1`](scripts/win-rc.ps1) 并原样透传退出码；脚本缺失或 PowerShell 异常时也会向 stderr + stdout + 日志输出 `TIPS-RC-ERROR:`。
- [`scripts/win-rc.ps1`](scripts/win-rc.ps1)（共享探测库 [`scripts/windows-env.ps1`](scripts/windows-env.ps1)）优先使用用户已有环境：
  - 候选顺序：`TIPS_RC_PATH` → `$env:RC`（必须是真实文件，且不是启动器脚本自身，带防递归保护）→ `TIPS_WIN_SDK_ROOT` → 自定义 `<Apps>` 约定根（如 `A:\Apps\WinSDK`、`A:\Apps\WindowsKits\10` 等，扫描各固定盘 `<盘>:\Apps`）→ 从 `INCLUDE` 反推的 SDK 根 → `WindowsSdkDir` → 注册表 `KitsRoot10`/`KitsRoot81`/`KitsRoot` → `CurrentInstallFolder` → PATH `where.exe rc.exe`；
  - SDK 版本目录 `<SDK>\bin\<版本>\<arch>\rc.exe` 按版本从高到低排序，x64 优先、x86 仅最后回退；逐个真实执行，失败会记录证据并回退下一个候选；
  - VS Build Tools：`vswhere.exe` 优先 → 注册表 `VS7` / `Setup\Instances` / `Uninstall` → `VSINSTALLDIR`/`VCINSTALLDIR`/`VCToolsInstallDir` → PATH 中 `cl.exe` → `<Apps>` 下自定义 VS 根；
  - `INCLUDE` 若进程中已有则原样保留，缺失部分由可用的 SDK 根拼 `um`/`shared`/`ucrt`/`winrt`/`cppwinrt`，并从 VS 或 PATH 中的 MSVC 目录补 MSVC include；
  - 任一异常都会向 stderr + stdout 输出 `TIPS-RC-ERROR:`，附带 `$env:RC` 检查、被拒绝候选、选中路径/版本、完整命令行、INCLUDE、每次尝试的原始 stdout/stderr 与退出码，并写入 `target\win-rc-last.log`；成功时也写简要日志与回退警告。

前置条件（仍需本机安装，但安装位置任意，已有自定义 MSVC/SDK 时无需重装）：

- **Visual Studio 2022 Build Tools**（或更新版本），勾选 **“使用 C++ 的桌面开发”**（`Microsoft.VisualStudio.Component.VC.Tools.x86.x64`）与 Windows SDK 10.0.19041+，并包含 **Windows SDK for Desktop C++ x64/x86** 组件（提供 `...\Windows Kits\10\bin\<版本>\x64\rc.exe`）；如果机器上已有自定义安装的 MSVC + Windows SDK（例如 `A:\Apps\MSVC` + `A:\Apps\WinSDK`，且环境里已有 `RC`/`INCLUDE`/`PATH`），启动器会直接复用。
- Rust stable ≥ 1.100：`rustup default stable`。

如果直接 `cargo run` 仍失败，请运行诊断入口并回传完整输出（会打印 `$env:RC` 的 `Test-Path` 与版本、被拒绝的候选、最终选中的 rc.exe 路径/来源、INCLUDE、PATH、模拟 embed-resource 的完整 rc.exe 命令及其 stdout/stderr/退出码、最近日志，并在 Windows 上再经 `.cmd` 启动器复测一遍）：

```powershell
just doctor-windows
# 或
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-doctor.ps1
```

自定义且未注册的路径可显式指定后重试（多数情况下已有的 `$env:RC` 会被自动采用）：

```powershell
$env:TIPS_VS_PATH = "A:\Apps\VSBuildTools"      # 可选，VS Build Tools 根目录
$env:TIPS_WIN_SDK_ROOT = "A:\Apps\WinSDK"       # 可选，Windows SDK 根目录
$env:TIPS_RC_PATH = "...\x64\rc.exe"            # 可选，直接指定 rc.exe
$env:TIPS_APPS_ROOT = "A:\Apps"                 # 可选，自定义 <Apps> 根（默认扫描 A:\Apps 等固定盘）
```

包装脚本与预检能力保留：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo run -p tips-app
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo build -p tips-app
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo test --workspace
just check-windows
just run-windows
just build-windows
just test-windows
just doctor-windows
```

`scripts\build-windows.ps1` / `scripts\run-windows.ps1` 继续委托 `scripts\windows-dev.ps1`。

> **验证状态（如实说明）**：自动启动器、诊断脚本与 `.cargo/config.toml` 改动已在 Linux 沙箱完成 PowerShell 语法解析、按真机 `A:\Apps` 布局重建的 mock 测试（仅 `$env:RC`、仅自定义 SDK 根、SDK 版本降序、`RC` 失效回退 SDK、`RC` 路径不存在/指向启动器自身的防递归保护、INCLUDE 保留与补全、无 rc 时的 `TIPS-RC-ERROR` 三通道输出与退出码、带空格路径、vcvars64 保留 INCLUDE/PATH）、Cargo `[env]` 注入与 `force=true` 覆盖验证；**Windows 真机（真实 rc.exe/CMD 启动器）尚未验证，需要用户在 Windows 上确认**。请先在普通 PowerShell 执行 `cargo run`；若失败，执行上面的 `just doctor-windows`（或 `scripts\windows-doctor.ps1`）并回传完整输出。

交叉编译 Windows（MinGW，仅用于 `cargo check`，不产出可用的 release D3D11 包）：

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt-get install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

## Linux 验收脚本（schema v4 / v3 布局）

需要 X display（1364x1024、xfwm4）、`xdotool`、`wmctrl`、`scrot`、`xclip`、`python3` 等环境：

```bash
DISPLAY=:99 scripts/verify-linux.sh            # M0 回归：窗口/吸附/热键/单实例/托盘/SQLite schema v4/i18n
DISPLAY=:99 scripts/verify-mvp-linux.sh        # MVP：笔记/待办/设置/图片/热键/恢复/备份/HiDPI
DISPLAY=:99 scripts/verify-ui-audit-linux.sh   # UI 交互审计：v3 布局、动作栏/菜单/搜索/格式/恢复/最小化
```

三套脚本均已按当前 schema v4 与 v3 布局（笔记/待办 tab + 顶栏设置入口、子页与动作栏菜单/开关/滑杆）校准；
[docs/RELEASE-v0.1.2-CHECKLIST.md](docs/RELEASE-v0.1.2-CHECKLIST.md) 记录当前 Linux 实测结果与仍未通过的交互项。

## 文档

- [docs/RELEASE-v0.1.2-CHECKLIST.md](docs/RELEASE-v0.1.2-CHECKLIST.md)：v0.1.2 发布准备清单（未打 tag / 未发布）
- [docs/RELEASE.md](docs/RELEASE.md)：发布流程、三平台产物说明、未签名与未验证项
- [docs/MVP-VERIFICATION.md](docs/MVP-VERIFICATION.md)：MVP 实现与 Linux 实测结果
- [docs/MVP-GAPS.md](docs/MVP-GAPS.md)：缺口清单、缺失环境与验证步骤
- [docs/CROSS-PLATFORM.md](docs/CROSS-PLATFORM.md)：Windows/macOS 构建与真机验证清单
- [docs/M0-VERIFICATION.md](docs/M0-VERIFICATION.md)：M0 技术验证记录
