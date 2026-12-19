# Tips

Tips 是一个基于 **Rust + GPUI 0.3.0 + gpui-component** 的轻量跨平台桌面笔记应用：无边框置顶小窗、笔记与 Markdown 预览、待办、图片插入、中英文切换、系统托盘、全局快捷键、SQLite 持久化、备份/恢复与自启动。

- 版本：0.1.0（MVP）
- 许可证：Apache-2.0
- 支持平台：Linux (X11，Wayland 部分可用)、Windows、macOS

## 功能概览

- **笔记**：卡片列表、标题/正文编辑、防抖自动保存、删除、Markdown 预览、插入图片（系统文件选择器，失败时回退路径输入，图片复制到数据目录 `images/`）。
- **待办**：新建、勾选完成、删除、完成计数。
- **持久化**：SQLite（schema v3，WAL/FTS5），启动恢复笔记、待办、语言、主题、快捷键与备份设置。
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
4. `.status()` 继承 stdio，**rc.exe 的 stderr 没有被 embed-resource 吞掉**；Cargo 会在 `failed to run custom build command` 的 `--- stdout` / `--- stderr` 块中显示。若只看到 panic 行，可能是 rc.exe 未输出诊断或粘贴时截断；本仓库启动器会在失败时主动打印并保留 rc 的 stdout/stderr。
5. `gpui.rc` 只有 `#define RT_MANIFEST 24` 和 `1 RT_MANIFEST "gpui.manifest.xml"`，**没有 `#include`**，它需要的是通过 `/I resources\windows`（embed-resource 传入）找到同目录的 `gpui.manifest.xml`，并不依赖 `windows.h` 等头文件；常见根因是 PATH/`RC` 命中错误或损坏的 rc.exe、`KitsRoot10` 下版本目录被无序选中、或 x64 MSVC/SDK 环境缺失。

仓库级自动修复：

- [`.cargo/config.toml`](.cargo/config.toml) 的 `[env]` 将 `RC_x86_64-pc-windows-msvc` 与 `RC_x86_64_pc_windows_msvc` 设为 `{ value = "scripts/win-rc-launcher.cmd", relative = true }`。Cargo 将 `relative` 路径解析为**仓库根绝对路径**，因此在仓库任意工作目录运行 `cargo run` 都会注入给 `gpui` 的 build script；只覆盖 MSVC 目标且不设置通用 `RC`，不影响 Linux/MinGW（`x86_64-pc-windows-gnu` 的 windres）交叉检查。需要显式覆盖时可在环境中直接设置同名 `RC_x86_64-pc-windows-msvc`。
- `RC` 指向 `.cmd` 是允许的：Rust 标准库在 Windows 上识别 `.bat`/`.cmd` 扩展名并通过 `cmd.exe` 执行（参数转义已含 BatBadBut 修复，Rust ≥1.77.2；本项目要求 ≥1.100）。[`scripts/win-rc-launcher.cmd`](scripts/win-rc-launcher.cmd) 只负责转交 [`scripts/win-rc.ps1`](scripts/win-rc.ps1) 并返回原始退出码。
- [`scripts/win-rc.ps1`](scripts/win-rc.ps1)（共享探测库 [`scripts/windows-env.ps1`](scripts/windows-env.ps1)）不硬编码单机绝对路径：
  - VS Build Tools：`vswhere.exe` 优先（兼容 `A:\Apps\VSBuildTools` 等自定义路径）→ 注册表 `VS7` / `Setup\Instances` / `Uninstall` → `VSINSTALLDIR`/`VCINSTALLDIR`/`VCToolsInstallDir` → PATH 中 `cl.exe`；
  - Windows SDK：注册表 `KitsRoot10`/`KitsRoot81`/`KitsRoot` → `CurrentInstallFolder` → PATH `where.exe rc.exe`；版本按从高到低排序选 x64 `rc.exe`（避免无序 readdir 选中旧/坏版本），x86 仅在无 x64 时回退；
  - 调 `VC\Auxiliary\Build\vcvars64.bat` 导入 x64 环境（INCLUDE/PATH/LIB）；失败时自行拼接 MSVC include 与 SDK Include 目录；
  - 以精确引用参数调用选中 rc.exe，原样转发 stdout/stderr/退出码；失败时在 stderr 额外打印选中的 rc 路径、来源、INCLUDE 与完整命令。

前置条件（仍需本机安装，但安装位置任意）：

- **Visual Studio 2022 Build Tools**（或更新版本），勾选 **“使用 C++ 的桌面开发”**（`Microsoft.VisualStudio.Component.VC.Tools.x86.x64`）与 Windows SDK 10.0.19041+，并包含 **Windows SDK for Desktop C++ x64/x86** 组件（提供 `...\Windows Kits\10\bin\<版本>\x64\rc.exe`）。
- Rust stable ≥ 1.100：`rustup default stable`。

如果直接 `cargo run` 仍失败，请运行诊断入口并回传完整输出（会打印最终选中的 rc.exe 路径/来源、INCLUDE、PATH、模拟 embed-resource 的完整 rc.exe 命令及其 stdout/stderr/退出码，并在 Windows 上再经 `.cmd` 启动器复测一遍）：

```powershell
just doctor-windows
# 或
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-doctor.ps1
```

自定义且未注册的路径可显式指定后重试：

```powershell
$env:TIPS_VS_PATH = "A:\Apps\VSBuildTools"      # 可选，VS Build Tools 根目录
$env:TIPS_WIN_SDK_ROOT = "A:\Apps\WindowsKits\10" # 可选，Windows SDK 根目录
$env:TIPS_RC_PATH = "...\x64\rc.exe"              # 可选，直接指定 rc.exe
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

> **验证状态（如实说明）**：自动启动器、诊断脚本与 `.cargo/config.toml` 改动已在 Linux 沙箱完成 PowerShell 语法解析、模拟 VS/SDK/vcvars/PATH/rc.exe 分支与参数引用测试、Cargo `[env]` 注入验证；**Windows 真机（rc.exe/VS Build Tools/CMD）尚未验证，需要用户在 Windows 上确认**。请先在普通 PowerShell 执行 `cargo run`；若失败，执行上面的 `just doctor-windows`（或 `scripts\windows-doctor.ps1`）并回传输出。

交叉编译 Windows（MinGW，仅用于 `cargo check`，不产出可用的 release D3D11 包）：

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt-get install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

## 文档

- [docs/RELEASE.md](docs/RELEASE.md)：发布流程、三平台产物说明、未签名与未验证项
- [docs/MVP-VERIFICATION.md](docs/MVP-VERIFICATION.md)：MVP 实现与 Linux 实测结果
- [docs/MVP-GAPS.md](docs/MVP-GAPS.md)：缺口清单、缺失环境与验证步骤
- [docs/CROSS-PLATFORM.md](docs/CROSS-PLATFORM.md)：Windows/macOS 构建与真机验证清单
- [docs/M0-VERIFICATION.md](docs/M0-VERIFICATION.md)：M0 技术验证记录
