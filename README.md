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

`gpui 0.3.0` 默认启用 `windows-manifest`，其 `build.rs` 会调用 `rc.exe` 编译 `resources/windows/gpui.rc`。在普通 PowerShell 中直接运行 `cargo run` 时，若未初始化 Visual Studio x64 环境，会报：

```text
error: failed to run custom build command for `gpui v0.3.0`
thread 'main' panicked at gpui-0.3.0\build.rs:46:10:
called `Result::unwrap()` on an `Err` value: Failed("RC.EXE failed to compile specified resource file")
```

这不是 tips 代码错误，而是 `rc.exe` 不在 PATH，或只安装了 x86/ARM64 SDK、缺少 x64 资源编译器/头文件环境。

前置条件：

- 安装 **Visual Studio 2022 Build Tools**，勾选 **“使用 C++ 的桌面开发”**（`Microsoft.VisualStudio.Component.VC.Tools.x86.x64`）与 Windows SDK 10.0.19041+，并确保包含 **Windows SDK for Desktop C++ x64/x86** 组件（提供 `...\Windows Kits\10\bin\<版本>\x64\rc.exe`）。
- 安装 Rust stable ≥ 1.100：`rustup default stable`。

推荐使用项目包装脚本（自动 `vswhere.exe` 定位 VS 2022 Build Tools → 调用 `vcvars64.bat` → 校验 `where.exe rc.exe` 为 x64 → 执行 cargo；预检失败会直接输出可复制的修复指引）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo run -p tips-app
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo build -p tips-app
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo test --workspace
```

安装 [just](https://github.com/casey/just) 后也可直接使用仓库根目录的 `justfile`：

```powershell
just check-windows
just run-windows
just build-windows
just test-windows
```

也可以不使用脚本：从开始菜单打开 **“x64 Native Tools Command Prompt for VS 2022”**，确认 `where.exe rc.exe` 输出 `...\x64\rc.exe` 后执行 `cargo run -p tips-app`。`scripts\build-windows.ps1` / `scripts\run-windows.ps1` 已自动委托给 `scripts\windows-dev.ps1`。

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
