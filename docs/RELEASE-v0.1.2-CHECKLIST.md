# Tips v0.1.2 发布清单（已发布）

> 状态：**正式发布 `v0.1.2`（发布提交 + tag，由 `.github/workflows/release.yml` 构建三平台产物并上传 GitHub Release；实际资产校验见第 7 节）**。
> Windows 真机验证：**未执行**（没有 Windows 真机条件，不得宣称已验证）。
> 基于 `main` 提交 `96e267daa948a3b80a572ae8b83ce4a6c005c2cc0ea8d14399667633778f3a7f`，发布提交直接 fast-forward 推送到 `main`，未创建/合入 PR，未 force push。

## 1. 版本与 tag

- 目标版本：`0.1.2`（GitHub Release 标题 `Tips v0.1.2`）。
- 目标 tag：`v0.1.2`，必须指向合入后的 `main` 提交（建议打 annotated tag）。
- **版本 bump（发布提交已完成）**：根 `Cargo.toml`、workspace 包（`tips-app`/`tips-core` 继承）、`Cargo.lock`、README 与发布文档统一为 `0.1.2`；`scripts/package-linux.sh`、`scripts/package-macos.sh` 与 `.deb` 名称均从根 `Cargo.toml` 读取版本。打 tag 前确认 `tips-app --help`/报告/`.deb` 版本一致。
- tag 只能从干净工作树、`main` 最新提交创建；禁止用本地未提交改动或分支 tip 直接发布。
- 发布触发方式：`.github/workflows/release.yml`（push tag `v*` 或手动 `workflow_dispatch` 指定 `version=v0.1.2`），不要绕过该 workflow 手工上传产物。
- 发布前仓库状态检查（实际结果）：
  - [x] `git status` 干净，当前在 `main`，发布提交 `4f4ceddc933fd5848402e90198f223c6f864403c8ec7d5e01d61757acbdefd88` 直接 fast-forward 推送（未建 PR、未 merge、未 force push）。
  - [x] 推送前确认远端仅存在 `v0.1.0`、`v0.1.1`，`v0.1.2` 不存在；新建 annotated tag `v0.1.2` 并推送（未覆盖旧 tag）。
  - [x] `cargo fmt --check` 通过（rustfmt 1.11.0）；`cargo test --workspace` 通过（69 passed，0 failed）。
  - [x] 三套 Linux 验收脚本在发布候选版本上复跑全 PASS（见第 5 节）。

## 2. 三平台产物

| 平台 | 产物（由 workflow 生成） | 构建/打包 | 验证状态 |
| --- | --- | --- | --- |
| Linux x86_64 | `tips-linux-x86_64.tar.gz`（含 `tips-app`、README、图标、`tips.desktop`）；`tips-app_<version>_amd64.deb` | `ubuntu-latest` 上 `scripts/package-linux.sh`；workflow 会解包运行 `tips-app --help` | 本轮在 Linux Xvfb + xfwm4 上实测验收脚本；**未在真实桌面发行版（GNOME/KDE 等）完整目测** |
| Windows x86_64 | `tips-windows-x86_64.zip`（含 `tips-app.exe`、可能附带的 DLL、README、图标、`UNVERIFIED-WINDOWS.txt`） | `windows-latest` 上 `cargo build --release --target x86_64-pc-windows-msvc -p tips-app` 后打包 | **仅 CI 编译，未在 Windows 真机验证**；产物内含未验证声明 |
| macOS | `tips-macos-<arch>.tar.gz`（含 `Tips.app`） | `macos-latest` 上 `scripts/package-macos.sh` | **未签名、未公证，未做 Apple Silicon/Intel 真机全量验证** |

发布产物核对项（已通过 GitHub Release 资产下载校验）：

- [x] Release 四个资产都存在、非空且已通过 `gh release download v0.1.2` 成功下载：Linux tar.gz、`.deb`、Windows zip、macOS tar.gz。
- [x] `.deb` 文件名与元数据版本是 `0.1.2`（`dpkg-deb -f`：`Package: tips-app`、`Version: 0.1.2-1`、`Architecture: amd64`）。
- [x] Windows zip 内含 `UNVERIFIED-WINDOWS.txt`（462 bytes，明确写出 CI-only、未真机验证与 SmartScreen 提示）、`tips-app.exe`、`README.md`、`tips.ico`、`tips.png`。
- [x] macOS `Info.plist` 的 `CFBundleShortVersionString`/`CFBundleVersion` 均为 `0.1.2`，`Tips.app/Contents/MacOS/tips-app` 存在。
- [x] Linux tarball 解压目录结构正确（`tips-app`、`README.md`、`tips.desktop`、`tips.png`、`tips.svg`）；CI `ubuntu-latest` smoke 执行 `--help` 通过（本沙箱 Debian 13/glibc 2.41 低于 CI 产物所需 GLIBC_2.43，未在本沙箱重新运行该 CI 二进制）。
- [x] 每个产物 SHA-256 与大小已记录到 Release Notes 与本清单第 7 节。
- [x] Release Notes 已包含产物清单、SHA-256、运行方式、未签名/SmartScreen/Gatekeeper 提示、Windows 真机未验证声明与已知问题。

## 3. Windows 真机验证项（必须在发布前/发布说明中如实标注）

> 任何一项未完成都必须标注“未验证”，不能以 CI 通过代替真机验证。详细步骤见 `docs/CROSS-PLATFORM.md` W0a–W13 / P1–P7。

### 3.1 启动、窗口与系统集成

- [ ] 从 `tips-windows-x86_64.zip` 解压后直接运行 `tips-app.exe`；检查 `just doctor-windows` / RC launcher 探测输出。
- [ ] 无边框（`decorations=0`）、始终置顶、拖动标题栏移动、缩放到最小 `360x480` 不破版。
- [ ] 多显示器与不同 DPI（100%/125%/150%）下窗口/文字/图标清晰且位置正确。
- [ ] 顶栏最小化、任务栏恢复、置顶切换、Alt+Tab/任务视图行为正常。
- [ ] 屏幕四边/角吸附与双实例对等吸附（`snap.events` 计数正确）；吸附后不越界。
- [ ] 单实例：第二次启动不产生新窗口，唤醒已有窗口到前台。
- [ ] 托盘图标显示、托盘菜单中文/英文标签、动态切换语言后菜单即时刷新、托盘退出。

### 3.2 快捷键与设置

- [ ] 默认全局热键 `Ctrl+Alt+Space` 触发快速记录窗口并关闭。
- [ ] 设置 → 快捷键：点击 `Edit` 展开输入框，录入新组合（如 `Ctrl+Alt+K`）→ `Apply`；`report.hotkey.binding=Ctrl+Alt+K`、`registered=true`，重启后仍生效且可触发事件。
- [ ] 设置语言 中文/English 即时切换（顶栏、tab、动作栏、菜单、对话框），重启保持。
- [ ] 设置主题 Light/Dark/System 与系统外观联动正确，重启保持。
- [ ] 设置正文字号滑杆 13–18 px、窗口透明度滑杆 0–100%，重启保持，布局不溢出。
- [ ] 设置动作栏“…”菜单：外观、快捷键、窗口与终端、数据与备份、从备份恢复、导出备份均可点击/滚动定位。
- [ ] 调试终端开关（v3 `switch-debug` / 打开按钮）：开启后底部面板出现，输入 `help`/`locale en`/`close` 等命令可用，关闭后恢复。

### 3.3 v3 布局与数据（schema v4）

- [ ] 首次启动 `report.db`：`schema_version=4`、`newly_applied=[1,2,3,4]`、`journal_mode=wal`、`fts5_compiled=true`；第二次启动 `newly_applied=[]`。
- [ ] 笔记：新建、编辑标题/正文自动保存、预览切换、列表选卡与返回按钮、搜索过滤、关闭窗口立即 flush。
- [ ] 编辑图片：路径/替代文本输入、确认/取消、Esc/点击遮罩关闭并恢复编辑器焦点、删除笔记后清理无主图片。
- [ ] 格式动作栏：加粗/斜体/标题/列表/任务/引用/代码/链接/插入图片；固定动作到“…”溢出顺序正确。
- [ ] 待办：快速添加（回车与添加按钮保持焦点）、勾选完成/恢复、复制文本到剪贴板、删除、分组与排序。
- [ ] 动作栏：360/380 宽度下容量为 2（2 个固定动作 + “…”，菜单可变行高、点击菜单外/Esc 关闭、pin 切换并持久化）；700 宽度容量为 3。
- [ ] 快速记录：笔记/待办 tab、Enter 保存、Shift+Enter 换行、Esc 关闭保留草稿、重开草稿仍在。
- [ ] 备份/恢复：`--backup`、`--restore` CLI 生成/校验 manifest 与恢复前自动备份；UI 从备份恢复确认框；损坏/缺失备份在 UI 与 report 中呈现错误。
- [ ] 数据目录 `%APPDATA%\tips`（含 `tips.db`、`backups/`、`images/`）权限/路径含空格/中文用户名正常。
- [ ] 升级路径：保留旧版数据目录启动 v0.1.2，确认 schema 迁移到 v4 且旧笔记/待办/设置/图片不丢失。

### 3.4 历史已知项（Linux 已修复，Windows 仍需真机确认）

- [x] v3 待办行标题点击是否应切换完成：对照 v3 原型确认 `.todo-text` 非交互、仅 `.todo-check` 按钮与待办动作菜单切换完成；Linux 审计 `s2 todo title click stays non-interactive in v3` 与 `s2 todo checkbox click toggles completion` 均通过。
- [x] v3 键盘 Tab 聚焦并操作 tab/笔记卡片：已补 Tab 焦点顺序、Enter/Space 激活、笔记卡片方向键/Enter 选择与可见焦点环；Linux 审计 s5 三项均通过。
- [ ] Windows 真机复核 Tab 顺序、Enter/Space/方向键与焦点环在 Windows 输入栈下的表现（未验证）。
- [ ] 真实 Windows 合成器下透明/圆角/阴影/磨砂表现与 Linux llvmpipe 的差异。

## 4. 代码签名与 SmartScreen 提示

当前所有产物均**未签名、未公证**，发布说明与下载页必须显式提示：

- Windows：
  - SmartScreen 可能显示“Windows 已保护你的电脑 / Windows protected your PC”；
  - 说明文字：点击“更多信息”→“仍要运行”；或右键 zip/exe → 属性 → 勾选“解除锁定”；无法验证发布者属预期；
  - **在获得代码签名证书并接入 CI 前，不得宣称 Windows 安装包可信或已消除 SmartScreen 警告**。
- macOS：
  - 未 `codesign`、未 notarize；可能被 Gatekeeper 拦截；
  - 说明文字：右键 `Tips.app` → 打开，或 `xattr -dr com.apple.quarantine Tips.app`。
- Linux：
  - `.deb` 未签名、未进发行版仓库；tar.gz 可直接解压运行，需自行校验 SHA-256。
- 后续若接入签名：需准备 OV/EV 代码签名证书、CI 安全存储密钥、`signtool` 签名+时间戳、macOS Developer ID + notarization、发布前在真机复核 SmartScreen/Gatekeeper 与签名校验结果，并在 Release Notes 写明“已签名”及指纹。

## 5. 本轮 Linux 验收结果（2026-12-20，Xvfb `:99` + xfwm4）

环境：Xvfb `:99`（1364x1024）、xfwm4、xdotool、wmctrl、scrot、xclip、python3、tesseract、gtk-sni-tray-standalone；无缺显示条件项。

| 脚本 | 更新前（main `6de16ba` 旧脚本） | 更新后 | 仍失败/缺条件 |
| --- | --- | --- | --- |
| `scripts/verify-linux.sh` | 16 PASS / 4 FAIL（缺 tray watcher 导致托盘 2 项失败、schema v3 断言、动态语言旧坐标） | **21 PASS / 0 FAIL / 0 缺条件** | 无 |
| `scripts/verify-mvp-linux.sh` | 24 PASS / 17 FAIL（旧 v2 坐标/选择器、hotkey 旧流程、schema v3、settings 旧开关/字号/透明度） | **41 PASS / 0 FAIL / 0 缺条件** | 无 |
| `scripts/verify-ui-audit-linux.sh` | 32 PASS / 61 FAIL（旧 v2 布局/菜单/对话框坐标与 schema v3） | **95 PASS / 0 FAIL / 0 缺条件** | 无 |

`cargo test --workspace`：**69 passed / 0 failed**（`tips-app` 38 + `tips-core` 31）。

v3 交互口径与验证说明（未弱化断言）：

1. `s2 todo title click`：v3 原型 `tips-prototype.html` 中只有 `.todo-check` 按钮带 `data-act="toggle-todo"`，`.todo-text` 无点击处理；因此标题区域保持非交互，脚本改为断言“标题点击不切换”（`0`）并由勾选框断言完成切换（`1`），原完成切换断言保留。
2. `s5 keyboard activates Todos tab`：Tab 焦点顺序补齐后按 Tab ×2 聚焦 Todos tab，Return 激活为 `todos`；再 Shift+Tab + Space 激活 Notes tab 为 `notes`，两次均断言通过；焦点环截图见审计输出 `11-keyboard-focus-todos-tab.png`。
3. `s5 keyboard selects second note card`：Tab 聚焦笔记卡片、Down 移动焦点/选中到第二张卡片、Return 打开编辑器、Tab 回到标题输入并写入 `KEYB`，断言第二张 `Welcome to Tips` 标题包含 `KEYB` 通过；焦点环截图见 `13-keyboard-focus-note-card.png`。

说明：v3 替换了旧交互控件（如设置中的调试终端由复选标签改为 `switch-debug` 开关、正文字号由 XL 按钮改为 13–18 px 滑杆），脚本只更新了选择器/坐标/流程文案；断言条件未放宽。所有 Linux 结果均不构成 Windows 真机验证结论。

发布版本复跑补充（2026-12-20，版本 `0.1.2` / commit `4f4cedd`）：

- `cargo fmt --check` 通过（此前仓库未完全 rustfmt，已单独提交 `style: apply cargo fmt`）。
- `cargo test --workspace`：69 passed / 0 failed（`tips-app` 38 + `tips-core` 31）。
- `scripts/verify-linux.sh`：21 PASS / 0 FAIL；`scripts/verify-ui-audit-linux.sh`：95 PASS / 0 FAIL。
- `scripts/verify-mvp-linux.sh`：首次复跑因 HiDPI 2x 启动吸附观察时序抖动出现 1 FAIL（窗口移到 5,5 后未吸附到 0,0，40/1）；将 HiDPI 启动观察等待从 2.2s 调整为 3.5s（断言不变）后重跑 41 PASS / 0 FAIL。

## 6. 回滚方案

发布前/发布后发现严重问题按以下顺序回滚，**禁止 force push 到 `main`**：

### 6.1 代码回滚

1. 在 `main` 上新建回滚分支，使用 `git revert -m 1 <merge-commit-sha>` 生成还原提交，走 PR + merge commit 合入（或在紧急且允许时 `git revert` 后直接合入；保持线性/merge 记录，不改写历史）。
2. 或从上一个稳定 tag（当前仓库已发布的最新稳定版本为 `v0.1.1`）创建热修分支，只 cherry-pick 修复提交。
3. 回滚提交合入后重新跑 `cargo test --workspace` 与三套 Linux 验收脚本；Windows 恢复验证另需真机确认（未验证前不得宣称恢复）。

### 6.2 发布产物与 tag 回滚

- 发布前：直接删除本地 tag（`git tag -d v0.1.2`），不 push；确认无远端 tag 与 GitHub Release。
- 已发布（需明确授权后操作）：
  1. 在 GitHub Release 将 `v0.1.2` 标记为 pre-release 或撤回/删除该 Release 与产物；
  2. 删除远端 tag `v0.1.2` 并推送删除（仅删除 tag，不 force push 分支）；本地 `git tag -d v0.1.2`；
  3. 重新以修复后的提交打新 tag（例如 `v0.1.2-rc2`/`v0.1.3`），避免复用已撤回的 `v0.1.2`；
  4. 在 Release Notes/公告中说明撤回原因、受影响平台与替代版本。

### 6.3 用户数据回滚

- v4 迁移新增了笔记/待办元数据列（`0004_add_note_meta_and_todo_meta.sql`）；回退到旧二进制前先**完整备份数据目录**（`tips.db`、`backups/`、`images/`）。
- 推荐路径：用 v0.1.2 内建备份（`--backup` 或 UI 立即备份）生成带 manifest 的备份 → 退回旧版后如数据库不兼容，恢复升级前的 DB 备份文件或使用旧版数据目录副本；不要直接删除用户 `tips.db`。
- 恢复后核对：笔记/待办数量、图片引用、设置（语言/主题/热键/字号/透明度/置顶/吸附）、备份目录完整性，并在 Linux 上重新跑三套验收脚本做冒烟。

## 7. 发布执行记录（实际结果）

- 发布提交 SHA：`4f4ceddc933fd5848402e90198f223c6f864403c8ec7d5e01d61757acbdefd88`（`release: v0.1.2`，父提交 `686295c...` 为 `style: apply cargo fmt`，基于 `96e267d...`）。
- tag：annotated tag `v0.1.2`；tag object SHA `f0321bcd0310f4fd6f9f45ada018b4475baafb1d8aa5f649403837fa306308f0`，解引用指向发布提交 `4f4ceddc933fd5848402e90198f223c6f864403c8ec7d5e01d61757acbdefd88`。
- GitHub Release：https://github.com/tomoto520/tips/releases/tag/v0.1.2 （release id `489829903`，`draft=false`、`prerelease=false`，发布时间 `2026-12-20T08:20:26Z`）。
- 三平台 workflow 运行链接：https://github.com/tomoto520/tips/actions/runs/50600383599 （Linux、Windows、macOS、Publish GitHub Release 四个 job 全部 `success`）。
- Release Notes：已写入 UI/键盘/验收脚本修复、三平台产物与 SHA-256、Windows 真机未验证、未签名/SmartScreen/Gatekeeper 提示及运行方式。

产物校验（均已通过 GitHub Release 下载，`sha256sum` 与文件大小实测）：

| 资产名 | 大小 (bytes) | SHA-256 | 校验 |
| --- | ---: | --- | --- |
| `tips-linux-x86_64.tar.gz` | 22548100 | `64b3a0746351ecdfbb06f18718f463bfe2f7f43afd6ed34ac040940e0edc46eb` | 下载成功；tar 目录结构正确；CI smoke 通过 |
| `tips-app_0.1.2_amd64.deb` | 13497316 | `1784f5c03da3d67262e3503081f4bd72eb2136133a2a399a74c1ebb2ecd4e45d` | 下载成功；`Version: 0.1.2-1`、`amd64` |
| `tips-windows-x86_64.zip` | 12274263 | `c40b1ee19496a8ebdcaa29b3cd74e49fb273eaef382f63bab7838e6f5994e5de` | 下载成功；内含 `tips-app.exe` 与 `UNVERIFIED-WINDOWS.txt` |
| `tips-macos-arm64.tar.gz` | 11956355 | `706e686193c940f4976cb6422f273cd4dfc18d7c81ecd77be2aebc2add02fbc9` | 下载成功；`Info.plist` 版本 `0.1.2`；未签名/未公证 |

- Windows 真机验证人/日期/结果：**无 / 未执行 / 未验证**（本发布不构成 Windows 真机验证结论；CI 仅编译打包）。
- macOS 真机验证结果：**未执行**；仅 CI `macos-latest` 构建，未签名、未公证。
- 回滚负责人/联系方式：待维护者填写（回滚流程见第 6 节；本清单回填提交仅更新文档，不改变 tag 与已发布资产）。
