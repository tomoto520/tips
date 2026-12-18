# Tips 发布说明（Release）

- 版本：`0.1.0`（MVP）
- 分支：`feat/mvp`（本地提交，未 push）
- 许可证：Apache-2.0
- 发布工作流：`.github/workflows/release.yml`（推送 `v*` tag 触发）
- 本地打包脚本：`scripts/package-linux.sh`、`scripts/package-macos.sh`

> **重要：所有产物均未签名、未公证。** Windows 可能触发 SmartScreen 提示，macOS 可能被
> Gatekeeper 拦截；当前 Windows 产物未在真实 Windows 机器验证，macOS `.app` 由 CI 在
> `macos-latest` 构建但同样未做真机完整验证。详见下方“未验证项”。

## 1. 本地已生成的产物（Linux 沙箱）

| 文件 | 大小 | 状态 |
|------|------|------|
| `dist/tips-linux-x86_64.tar.gz` | 22M | 已构建并解包 smoke 通过 |
| `dist/tips-app_0.1.0_amd64.deb` | 13M | 已用 `cargo-deb 3.8.0` 构建；`dpkg-deb -x` 解包后二进制 `--help` 通过 |
| `dist/tips-windows-x86_64.zip` | — | **本沙箱未生成**（交叉 release 在 gpui D3D11 shader 编译步骤失败，原始报错见 §2；CI `windows-latest` 原生构建生成） |

SHA-256（Linux 本地产物）：

```text
953df0cb09ee899ae1cfebb53a1ca758006fd55513479a3f50201fe93dd08c9a  dist/tips-linux-x86_64.tar.gz
de48455dfed3192ef379a1a528b665921d984b3b1595e5bac4041b5496afafe7  dist/tips-app_0.1.0_amd64.deb
```

### 1.1 Linux tar.gz 内容与 smoke

`dist/tips-linux-x86_64.tar.gz` 解压得到 `tips-linux-x86_64/`：

```text
tips-linux-x86_64/
  tips-app        # 可执行文件（release）
  README.md
  tips.desktop    # Exec=tips-app, Icon=tips, StartupWMClass=tips
  tips.png        # 256x256 图标
  tips.svg        # 矢量图标
```

本地验证：

- `tar -xzf dist/tips-linux-x86_64.tar.gz` 后执行 `./tips-linux-x86_64/tips-app --help` → 退出码 0，列出全部 CLI 参数；
- 在 Xvnc `:99` 下最小 GUI smoke（`--no-tray --no-hotkey --no-single-instance`）：
  报告 `ui_backend = gpui-component 1.0.0 ...`、`window.raw_handle` 非空、`borderless_applied=true`、
  `always_on_top_applied=true`、`db.schema_version=3`、`errors=[]`，SQLite 文件创建成功；
- 证据：`docs/evidence/release/linux-smoke.txt`。

### 1.2 Debian 包（.deb）

使用 `cargo-deb 3.8.0` 从 `crates/app/Cargo.toml` 的 `[package.metadata.deb]` 生成：

- 包内容：`usr/bin/tips-app`（已 strip，约 48M）、`usr/share/applications/tips.desktop`、
  `usr/share/icons/hicolor/{256x256,scalable}/apps/tips.{png,svg}`、`usr/share/doc/tips/README.md`、
  `usr/share/doc/tips-app/copyright`；
- 依赖（自动生成）：`libc6 (>= 2.39), libxcb1, libxkbcommon-x11-0, libxkbcommon0`；
- 本地验证：`dpkg-deb -x dist/tips-app_0.1.0_amd64.deb /tmp/deb` 后 `/tmp/deb/usr/bin/tips-app --help` 通过；
  未在目标发行版执行 `dpkg -i` 安装测试（当前沙箱与生成环境同为 Debian trixie，仍未实际安装写系统目录）。

## 2. Windows 交叉 release 说明（本沙箱失败，保留原始报错）

执行命令：

```bash
cargo build --release --target x86_64-pc-windows-gnu
```

结果：**失败**，失败点为 `gpui_renderer_d3d11` 的构建脚本（release 构建需要 Windows 专用的
`fxc.exe` 编译 HLSL，Linux 主机没有 fxc；debug/`cargo check` 路径会写占位空 shader，但生成的
二进制无法创建 D3D11 渲染器，不能作为 release 产物）。原始报错完整保存在：

- `docs/evidence/release/windows-release-build-error.log`

核心报错摘录：

```text
error: failed to run custom build command for `gpui_renderer_d3d11 v0.3.0`
...
thread 'main' panicked at gpui_renderer_d3d11-0.3.0/build.rs:55:13:
Release builds for Windows compile shaders with fxc.exe, which only runs on Windows.
Set GPUI_SHADERS_DIR to a directory containing the .cso files from
gpui_renderer_d3d11's OUT_DIR in a Windows build.
```

结论与替代路径：

- 本沙箱**没有生成** `dist/tips-windows-x86_64.zip`（没有可用 exe，不打包占位/损坏产物）；
- 工作流 `.github/workflows/release.yml` 的 `windows` job 在 `windows-latest` 上原生用 MSVC
  工具链编译（Windows SDK 自带 `fxc.exe`），成功后会生成 `dist/tips-windows-x86_64.zip`
  （`tips-app.exe`、同目录非系统 DLL（如有）、`README.md`、图标与 `UNVERIFIED-WINDOWS.txt`）；
- 若必须在 Linux 交叉 release，需要在 Windows 上先构建并取得 `gpui_renderer_d3d11` 的
  `OUT_DIR/*.cso`，设置 `GPUI_SHADERS_DIR=<dir>` 后重跑交叉编译（本沙箱不具备该目录）；
- **Windows 产物明确标注：未 Windows 真机验证（UNVERIFIED ON REAL WINDOWS）**，仅完成编译与打包，
  未验证 UI、托盘、全局热键、自启动注册表、命名管道单实例、恢复/备份与字体/图片渲染。

## 3. 三平台产物说明

| 平台 | 产物 | 内容 | 运行方式 |
|------|------|------|----------|
| Linux x86_64 | `tips-linux-x86_64.tar.gz` | `tips-app`、`README.md`、`tips.desktop`、`tips.png`、`tips.svg` | `tar -xzf ... && ./tips-linux-x86_64/tips-app`（或 `./tips-linux-x86_64/tips-app --help`） |
| Debian/Ubuntu | `tips-app_0.1.0_amd64.deb` | 上述资源按 FHS 安装到 `/usr/bin`、`/usr/share/{applications,icons,doc}` | `sudo apt install ./tips-app_0.1.0_amd64.deb` 或 `sudo dpkg -i ...`，然后执行 `tips-app` |
| Windows x86_64 | `tips-windows-x86_64.zip`（CI 生成） | `tips-app.exe`、非系统 DLL（如有）、`README.md`、`tips.ico`、`tips.png`、`UNVERIFIED-WINDOWS.txt` | 解压后双击/运行 `tips-app.exe` |
| macOS | `tips-macos-<arch>.tar.gz`（CI 生成） | `Tips.app/Contents/{MacOS/tips-app, Info.plist, Resources/tips.icns, Resources/README.md}` | 解压后 `open Tips.app`；首次打开按下方未签名说明处理 |

### 3.1 用户下载后的运行方式与未签名提示

**Linux**

```bash
tar -xzf tips-linux-x86_64.tar.gz
./tips-linux-x86_64/tips-app --help
./tips-linux-x86_64/tips-app
# 或安装 deb：
sudo apt install ./tips-app_0.1.0_amd64.deb
tips-app
```

- 运行依赖：GTK 3、X11（或 XWayland）、xkbcommon、图形驱动（Vulkan/OpenGL）与常见桌面库；
- `tips.desktop` 默认 `Exec=tips-app`，适用于 deb 安装；tar.gz 用户直接运行二进制即可，若要加入应用菜单，可将二进制放入 `PATH` 或修改 `Exec` 为绝对路径后复制到 `~/.local/share/applications/`；
- `.deb` 未使用发行版仓库签名，tar.gz 未做 GPG 校验；请从可信 Release 页面下载。

**Windows**

1. 解压 `tips-windows-x86_64.zip`（保持 exe 与随附 DLL 同目录）；
2. 运行 `tips-app.exe`；
3. 若出现 SmartScreen “Windows 已保护你的电脑”：点击“更多信息”→“仍要运行”；或右键 exe → 属性 → 勾选“解除锁定”；
4. **该产物未在 Windows 真机验证**，如遇问题请反馈日志（`%APPDATA%\tips` 与命令行输出）。

**macOS**

```bash
tar -xzf tips-macos-arm64.tar.gz   # 或 x86_64
open Tips.app
```

- `.app` **未签名、未公证**，Gatekeeper 可能提示“无法打开”；可右键 `Tips.app` → 打开，或：
  ```bash
  xattr -dr com.apple.quarantine Tips.app
  ```
- 未做 Apple Silicon/Intel 真机完整验证与公证。

**通用未签名提示**

- 所有产物（exe、deb、tar.gz、.app）均未签名/未公证/未做自动更新；
- Windows SmartScreen 与 macOS Gatekeeper 的警告属于预期行为；
- 需要代码签名时应在后续接入证书与公证流程，本仓库工作流明确不执行签名。

## 4. GitHub Actions 发布工作流

文件：`.github/workflows/release.yml`

- 触发：推送 tag `v*`（例如 `v0.1.0`）；
- 权限：`contents: write`（供 `softprops/action-gh-release` 创建/更新 Release）；
- Job：
  1. `linux`（`ubuntu-latest`）：安装 GTK/X11/Wayland 构建依赖与 `cargo-deb`，运行
     `scripts/package-linux.sh`，解包 tar.gz 执行 `--help` smoke，上传 `tips-linux-x86_64.tar.gz`
     与 `*.deb`；
  2. `windows`（`windows-latest`）：`cargo build --release --target x86_64-pc-windows-msvc -p tips-app`，
     收集 exe、非系统 DLL、README、图标与 `UNVERIFIED-WINDOWS.txt`，用 `Compress-Archive` 生成
     `dist/tips-windows-x86_64.zip`；
  3. `macos`（`macos-latest`）：运行 `scripts/package-macos.sh`，生成 `Tips.app`（`Info.plist`、
     `sips`+`iconutil` 生成 `tips.icns`，不执行 codesign）并打包 `dist/tips-macos-<arch>.tar.gz`；
  4. `release`（`ubuntu-latest`，依赖前三个 job）：下载全部 artifact 到 `dist/`，用
     `softprops/action-gh-release@v2` 上传 `dist/*` 到 GitHub Release，Release 正文同样包含未签名、
     SmartScreen/Gatekeeper 与 Windows 未真机验证提示；
- 工作流不做签名、不做公证；macOS `.app` 为未签名包。

## 5. 把 bundle 推送到远端（main + tag）

本地基线 bundle：`/workspace/tips-mvp.bundle`（`git bundle create /workspace/tips-mvp.bundle --all`）。
远端为空仓库时，将当前发布代码合入 `main` 并打 tag 推送即可触发 Release 工作流。

> 本任务不执行任何 push；以下命令供维护者执行。仓库当前有 `origin` 指向远端，若远端地址不同请替换。

### 方式 A：从当前工作区推送

```bash
cd /workspace/tips-xlasy090

# 1) 把 feat/mvp 的发布提交合入 main（本地仓库为浅克隆/grafted 时用 merge 提交）
git checkout main
git merge --no-edit feat/mvp || git merge --allow-unrelated-histories --no-edit feat/mvp
git checkout feat/mvp

# 2) 推送 main（及可选 feat/mvp）
git remote set-url origin <REMOTE_URL>   # 或 git remote add origin <REMOTE_URL>
git push -u origin main
git push origin feat/mvp

# 3) 在发布提交上打 tag 并推送，触发 .github/workflows/release.yml
git tag -a v0.1.0 -m "Tips v0.1.0" main
git push origin v0.1.0
```

### 方式 B：从 bundle 在新机器推送

```bash
git clone /workspace/tips-mvp.bundle tips-release
cd tips-release

git checkout main
git merge --no-edit feat/mvp || git merge --allow-unrelated-histories --no-edit feat/mvp
git remote add origin <REMOTE_URL>
git push -u origin main
git push origin feat/mvp

git tag -a v0.1.0 -m "Tips v0.1.0" main
git push origin v0.1.0
```

注意：

- 先推 `main`，再推 `v0.1.0` tag，Release job 才能从对应提交构建并创建 Release；
- 若远端 `main` 已有独立提交，请先同步/合并再推，不要对 `main` 使用 force-push；
- 只推 tag 不推 main 也会触发工作流，但 Release 将基于 tag 指向的提交构建。

## 6. 未验证项 / 已知边界

- **Windows**：本地 Linux 交叉 release 因 `gpui_renderer_d3d11` 需要 Windows `fxc.exe` 失败（原始报错已保留）；
  CI 产物为 MSVC 原生编译，但**未在 Windows 真机验证**（SmartScreen、UI、托盘、热键、自启动、
  命名管道、恢复/备份、字体与图片渲染均待真机验证）。
- **macOS**：本地 Linux 无 Darwin SDK，无法交叉构建；`.app` 由 `macos-latest` 工作流构建，
  未签名/未公证，未在本任务中真机验证；`show_and_focus` 等 AppKit 行为与其他 macOS 特有待补验。
- **Linux**：已在 Xvnc `:99` + xfwm4 验证 tar.gz 解包 `--help` 与最小 GUI smoke；`.deb` 未实际
  `dpkg -i` 安装验证；真实桌面（GNOME/KDE/Wayland）托盘宿主、`xdg-desktop-portal` 文件选择器、
  Wayland 全局热键、IME 输入法、混合 DPI/分数缩放仍未验证（详见 `docs/MVP-GAPS.md`）。
- **签名/更新**：全部产物未签名、未公证、无自动更新；工作流不执行签名。
- **打包版本**：`cargo-deb` 生成 `0.1.0-1`；tar/zip 文件名不含版本号，GitHub Release 按 tag 区分版本。
