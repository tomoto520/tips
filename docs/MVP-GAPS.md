# Tips MVP 缺口清单与处理记录

对照 `docs/MVP-VERIFICATION.md`（MVP 基线记录）列出的缺口项，逐项说明处理结果、
Linux 沙箱中已完成/未完成的边界，以及做不了的部分所需的环境与验证步骤。

- 分支：`feat/mvp`（本地提交，未 push）
- 环境：Xvnc `:99`（1364x1024，Xft.dpi=96）+ xfwm4；无 Wayland 合成器；
  无 xdg-desktop-portal、无 zenity/kdialog；无 fcitx/ibus，`XMODIFIERS` 未设置。
- 交叉检查：`x86_64-pc-windows-gnu` 目标默认 UI 与 `fallback-ui` 均 `cargo check` 通过（无警告）；
  无 Windows/macOS 真机，相关运行时行为标为缺条件。

## 0. 本轮落地总览

| 项目 | 状态 | 实现 / 验证 |
|------|------|-------------|
| 单实例 IPC 唤醒 | Linux 实测通过；Windows 路径已实现并交叉检查 | 保留 `<data_dir>/tips.lock` 文件锁；Unix domain socket `<data_dir>/tips-ipc.sock`，Windows per-data-dir 命名管道 `\\.\pipe\tips-<hash>`；第二实例发送 `show-window` 后退出码 3；第一实例收到后 `activate_window` + 平台层 `show_and_focus`（X11 重新断言无边框/置顶、raise、`_NET_ACTIVE_WINDOW`；Windows `ShowWindow(SW_RESTORE)` + `HWND_TOPMOST` + `SetForegroundWindow`；macOS `makeKeyAndOrderFront` + `orderFrontRegardless` + floating level）。`report.instance` 记录 `lock_path/ipc_endpoint/ipc_ready/wake_requests/last_wake_ms/wake_error`。 |
| 备份恢复（`--restore`） | 已实现并实测 | 支持从备份目录（`tips.db` + `backup.json` + `images/`）或 Markdown 导出目录（`notes/*.md` + `export.json` + `images/`）恢复。先校验 SQLite 可读、`integrity_check=ok`、`schema_migrations` 版本在 `1..=CURRENT_SCHEMA_VERSION(3)` 且必需表存在（并校验 `backup.json.schema_version` 与数据库一致），拒绝更新/损坏/缺表快照；校验通过后才自动把当前库备份到 `<data_dir>/backups/pre-restore-<ms>/`。备份恢复替换数据库与 `images/`（旧库 v1/v2 自动迁移到 v3）；导出恢复替换笔记与 `images/`、保留待办与设置。CLI `--restore <DIR>` 在应用运行时拒绝执行（单实例锁检查）；设置页新增“恢复最近备份”按钮，恢复最近有效备份（跳过 `pre-restore-*`），并重载笔记/待办、应用恢复后的语言与主题。 |
| 定时备份 | 已实现并实测 | 设置项 `backup_on_startup`、`backup_daily`、`backup_last_daily`；CLI `--backup-schedule off|startup|daily|both`；设置页“启动时备份 / 每日备份”复选框。启动时执行启用项（启动备份 + 当日首次每日备份），运行中轮询任务每约 60s 检查每日备份是否到期；每日按 UTC 日期去重，`report.backup` 记录 `startup_backup/daily_backup/last_daily/daily_skipped/error` 与 UI 恢复字段。 |
| Windows / macOS 自启动代码路径 | 代码路径 + 纯函数单测 + Windows 交叉检查通过；真机项缺条件 | Windows：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 值 `Tips` = 带引号的当前 exe 路径，启用写 `REG_SZ`、停用 `RegDeleteValueW`；macOS：`~/Library/LaunchAgents/com.tips.app.plist`（`Label`、`ProgramArguments`、`RunAtLoad=true`、`KeepAlive=false`，XML 转义，临时文件 + rename，停用删除）。Linux XDG 逻辑保持不变。 |
| 图片系统选择器（rfd）+ 回退 | 已实现；回退路径已验证 | `crates/app/src/picker.rs` 使用 `rfd 0.18 FileDialog`（后台线程）；失败/取消/无 portal 时回退内置路径输入框；`report.images` 记录尝试/回退。 |
| 删除笔记清理孤儿图片 | 已实现并验证 | `crates/app/src/images.rs` 仅删除 `images/` 下不再被任何剩余笔记引用的文件，共享引用保留。 |
| 托盘菜单动态刷新 | 已实现并验证 | 5 项中英文菜单原地 `set_text` + tooltip 刷新；`report.tray` 记录 locale/labels/refresh_count。 |

## 1. 自动启动（Autostart）

**状态：Linux 已实现并验证；Windows / macOS 已写代码路径与单测并通过 Windows 交叉检查，真机运行时未验证。**

- Linux：`crates/app/src/autostart.rs` 写 `$XDG_CONFIG_HOME/autostart/tips.desktop`（未设置时 `$HOME/.config/autostart/tips.desktop`），`Exec=` 按 freedesktop 规则转义，临时文件 + rename；UI 复选框、CLI `--install-autostart` / `--remove-autostart`；`verify-mvp-linux.sh` 使用临时 `XDG_CONFIG_HOME` 实测创建与删除。
- Windows：`autostart.rs::windows_impl` 通过 windows-sys 调用 `RegOpenKeyExW` / `RegSetValueExW` / `RegDeleteValueW` / `RegQueryValueExW`，键 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，值名 `Tips`，数据由 `windows_run_command` 生成（`"C:\...\tips-app.exe"`）；`is_enabled`/`current_path`/`set_enabled` 在 Windows 目标下编译通过。
- macOS：`autostart.rs::macos_impl` 定位 `~/Library/LaunchAgents/com.tips.app.plist`，`launch_agent_plist` 生成 plist（路径与标签 XML 转义），`set_plist_at` 原子写入/删除。
- 单测：Linux desktop 3 项、`windows_run_command` 引号、LaunchAgent plist 内容/转义/路径、plist 启停幂等，共 6 项通过。
- 缺条件（真机项）：
  1. **Windows**：任务管理器“启动”页应出现 Tips；注销/重登后进程拉起且受单实例锁保护；`--remove-autostart` 后该值消失；路径含空格/中文的 exe。
  2. **macOS**：`plutil -lint` 校验 plist；`launchctl bootstrap gui/$UID ~/Library/LaunchAgents/com.tips.app.plist` 后重登生效、`launchctl bootout` 卸载（当前代码仅写/删文件，未自动调用 launchctl，后续可在 `set_enabled` 中补 `bootstrap`/`bootout`）；需真机验证 App Translocation/签名路径场景。
  3. **Linux 真实桌面**：GNOME/KDE/XFCE 注销重登确认 autostart 生效且不会出现第二实例。

## 2. 单实例（Single instance + IPC 唤醒）

**状态：Linux 实测通过；Windows 命名管道路径已实现并通过交叉检查，真机未验证。**

- 文件锁：`crates/app/src/single_instance.rs` 对 `<data_dir>/tips.lock` 使用 `std::fs::File::try_lock`（Unix flock / Windows LockFileEx），进程退出 OS 自动释放；`--no-single-instance` 可同时关闭锁与 IPC。
- IPC 服务：`crates/app/src/instance_ipc.rs`
  - Unix：`InstanceServer` 绑定 `<data_dir>/tips-ipc.sock`（非阻塞 accept 线程）；单实例锁已持有，启动时清理崩溃遗留的 socket 文件；连接读取一行命令，识别 `show-window` 后回 `ok` 并通过通道交给 GPUI 主线程轮询任务；Drop 时停止线程并删除 socket 文件。
  - Windows：`windows_impl` 使用命名管道 `\\.\pipe\tips-<FNV-1a(data_dir)>`（`CreateNamedPipeW` + `ConnectNamedPipe` + `ReadFile`/`WriteFile` + `DisconnectNamedPipe`），客户端 `CreateFileW` + 重试 `WaitNamedPipeW` + `WriteFile`。命名管道名对 data dir 做归一化哈希（大小写/斜杠归一），避免不同数据目录互相唤醒。
- 流程：`main.rs` 获取锁失败（`AlreadyRunning`）时调用 `send_show_window(&data_dir)`，无论 IPC 成功与否都打印 `Tips is already running ...` 并以退出码 3 退出；第一实例收到后在 GPUI 轮询任务中 `window.activate_window()` 并调用 `platform::show_and_focus`：X11 重新设置 `_MOTIF_WM_HINTS`/`_NET_WM_STATE_ABOVE`、`ConfigureWindow(StackMode::ABOVE)`、发送 `_NET_ACTIVE_WINDOW`（可取消最小化）；Windows `ShowWindow(SW_RESTORE)` + `SetWindowPos(HWND_TOPMOST)` + `SetForegroundWindow`；macOS `makeKeyAndOrderFront` + `orderFrontRegardless` + floating level。`report.instance` 记录 `wake_requests`、`last_wake_ms`、`wake_error`。
- 测试：
  - 单测：`instance_ipc` 4 项（命令解析、命名管道名稳定/区分目录、Unix 服务收发 + Drop 清理、过期 socket 替换）；`single_instance` 1 项；`platform` 由脚本实测。
  - 脚本：`verify-mvp-linux.sh` 重启实例运行中先最小化主窗口，再启动第二实例断言退出码 3、`wake_requests` 增加、`xdotool getactivewindow` 为主窗口、窗口 `IsViewable` 且含 `_NET_WM_STATE_ABOVE`；`verify-linux.sh` 验证第二实例触发后主窗口 active 且堆叠在 peer 之上。
- 缺条件 / 未做：
  1. **Windows 命名管道运行时**：需真机验证双实例（同数据目录）第二次启动退出码 3、首实例窗口恢复/置前；不同数据目录可同时运行。
  2. **macOS**：`show_and_focus` 中 `makeKeyAndOrderFront`/AppKit 激活需真机验证；如需跨 Space 激活需 `NSApp activateIgnoringOtherApps` 真机调整。
  3. 唤醒命令目前仅 `show-window`；如需 `new-note`/`open-settings` 可在现有 `IpcCommand` 枚举与菜单事件复用。

## 3. 导出 / 备份 / 恢复（Export / Backup / Restore）

**状态：备份、导出、恢复（CLI + 设置页）、启动时/每日定时备份已实现并验证；恢复导入 UI 仅限最近备份、无独立定时守护进程。**

- 备份：
  - `crates/core/src/db.rs`：`Database::backup_to(dest)` 使用 `VACUUM INTO` 生成一致性快照（覆盖已有目标）；`validate_database_file` 只读校验 schema 版本/完整性/必需表；`Database::restore_from_file` 使用 SQLite 在线 Backup API 将校验过的快照写入已打开连接并自动迁移旧 schema；`Database::replace_notes` 事务替换笔记并保持 FTS 同步。
  - `crates/app/src/backup.rs`：`backup_data` 写 `tips.db` + `images/` + `backup.json`；`export_notes` 每篇笔记导出 `<id>_<标题>.md` 且仅复制被引用图片 + `export.json`。
- 恢复：
  - `restore_into_db`（设置页入口）：校验源 → 自动备份当前库到 `backups/pre-restore-<ms>` → 备份格式恢复 DB + 替换 `images/`；导出格式替换笔记 + 替换 `images/`（保留待办/设置）。恢复后重载 UI 并应用恢复后的语言/主题。
  - `restore_data`（CLI `--restore <DIR>`）：与上相同的校验/预备份/替换；当前库损坏无法打开时先把 `tips.db`/`-wal`/`-shm` 原样复制到 `pre-restore-*` 再重建；有实例锁时拒绝覆盖运行中的实例。
  - `latest_restore_source` 只扫描 `<data_dir>/backups/`，跳过 `pre-restore-*` 并先校验，选取最新有效备份。
- 定时备份：
  - 设置项 `backup_on_startup` / `backup_daily` / `backup_last_daily`；UI 复选框与 `--backup-schedule off|startup|daily|both`；
  - 启动时 `run_scheduled_backups`；运行中轮询每约 60s 调用 `run_daily_backup_if_due`；每日日期按 UTC `YYYY-MM-DD` 去重；
  - `report.backup` 记录运行结果与 UI 恢复状态。
- 测试：
  - core：`backup_to_vacuum_into_roundtrip`、`validate_database_file_checks_schema_and_integrity`、`restore_from_file_replaces_live_database_and_upgrades_old_schema`、`replace_notes_swaps_notes_and_keeps_settings_and_fts` 等（28 passed）。
  - app：`backup::tests` 7 项（备份一致性、导出、备份恢复 + 自动预备份、拒绝更新 schema 且不改动当前数据、导出恢复保留待办/设置 + 全新目录恢复、定时备份启动/每日去重、最近有效备份跳过 pre-restore）；共 27 passed。
  - 脚本：`verify-mvp-linux.sh` 实测 `--backup`、`--export-notes`、`--restore`（备份格式含图片与预备份校验、拒绝 schema v99、导出 Markdown 恢复）、`--backup-schedule both` 启动/同日重启每日去重、设置页“恢复最近备份”按钮点击（`restore_runs>=1`、预备份生成、截图 `13-settings-data.png`）。
- 剩余缺口：
  - 没有独立后台守护进程：每日检查只在应用启动/运行期间触发；应用长期关闭时不会补跑（下次启动会执行当日首次每日备份）。
  - UI 仅支持“恢复最近备份”，不支持在设置页选择任意备份/导出目录或恢复导出文件；CLI 支持任意目录。
  - 未实现压缩归档、加密备份、云同步、自动清理旧备份、导入导出冲突合并。
  - 每日去重按 UTC 日期而非本地时区，跨时区用户可能在北京时间 08:00 切换日期。
- 后续验证步骤（真机/补验）：
  1. 设置页切换“启动时备份/每日备份”，重启确认 `settings` 表与 `report.backup` 对应，备份目录生成；
  2. 退出应用后把备份目录的 `tips.db` 与 `images/` 复制到新数据目录并启动，确认笔记/待办/设置/图片恢复；
  3. 篡改备份 `schema_migrations` 或 `backup.json.schema_version`，确认 `--restore`/UI 恢复均拒绝且不生成预备份；
  4. 运行中执行 `--restore` 应被拒绝并提示关闭应用。

## 4. Wayland 热键（Wayland global hotkey）

**状态：未实现 / 无法在本沙箱验证（本轮未动，仍缺条件）。**

- 原因与缺失环境：
  - 当前仅有 Xorg `:99`（Xvnc + xfwm4），未安装/运行 Wayland 合成器；
  - `global-hotkey 0.11` 在 Linux 仅支持 X11；Wayland 下没有全局键盘抓取，需要通过
    `org.freedesktop.portal.GlobalShortcuts`（xdg-desktop-portal + 桌面后端）实现，需要合成器与 portal 服务；
  - 现有代码在 Wayland 下会保留 registration 的原始错误到 `report.hotkey.error` / `report.errors`，不会崩溃。
- 后续实现与验证步骤：
  1. 环境：安装 `weston`/`sway`/GNOME/KDE Wayland 会话，启动 `xdg-desktop-portal` 及对应后端（`xdg-desktop-portal-gtk`/`-kde`/`-gnome`），确认 `org.freedesktop.portal.Desktop` 在线；
  2. 代码：为 Wayland 会话接入 GlobalShortcuts portal（`ashpd` 或 `zbus` 调用 `CreateSession`/`BindShortcuts`/`ListShortcuts`，持久化 shortcut id 到 `settings.hotkey`），在设置页呈现 portal 授予的绑定；
  3. 验证：绑定后真实按键触发；拒绝/冲突时保留旧值；重启恢复；`report.hotkey.registered/error` 反映 portal 结果；
  4. 同时补验 M0 遗留的 Wayland 窗口项：`WindowKind::LayerShell`、无边框/置顶/边缘吸附（X11 逻辑不可直接套用）。

## 5. IME / HiDPI

### 5.1 IME（输入法）

**状态：未验证；缺失输入法环境（本轮未动，仍缺条件）。**

- 现状与缺失环境：
  - 沙箱未安装 `fcitx5`/`ibus` 等输入法框架及中文引擎，`XMODIFIERS` 未设置、无 `XIM` 服务；
  - GPUI 0.3 Linux X11 后端内置 XIM 客户端（`gpui_platform_linux` 依赖 `xim`/`zed-xim`），无输入法服务时应用正常启动、无报错，但无法验证候选窗/预编辑/提交；
  - 应用自身文本输入框（标题、正文多行、待办、快捷键、图片路径）使用 gpui-component `Input/Textarea`，需要真实 IME 组合输入验证。
- 验证步骤：
  1. 环境：安装并启动 `fcitx5` + `fcitx5-chinese-addons`（或 `ibus` + `ibus-libpinyin`），设置 `XMODIFIERS=@im=fcitx`（ibus 为 `@im=ibus`）后启动应用；
  2. 在标题/正文/待办/设置输入框输入拼音，检查预编辑文本、候选窗定位、空格/数字选词提交、退格取消、Enter 提交是否符合预期；
  3. 验证多行 Textarea 中 IME 与自动保存/快捷键（回车添加待办不应被 IME 中态误触发）不冲突；
  4. Wayland 会话需另验 `text-input-v3` / `zwp_input_method` 路径（当前环境缺失）。

### 5.2 HiDPI / 缩放

**状态：X11 2x 缩放冒烟已实测通过；混合 DPI/分数缩放未验证。**

- 已做：
  - `GPUI_X11_SCALE_FACTOR=2` 启动（`--main-bounds 60,40,380,480`）：X11 物理窗口 760x960、逻辑 bounds 保持 380x480，布局/中文/卡片/预览清晰无裁切；
  - 吸附仍按逻辑坐标工作：`xdotool windowmove 5 5`（物理）→ 逻辑 (2.5,2.5) → 吸附到 (0,0)；
  - 默认 1x 从 `Xft.dpi: 1` 计算（日志 `Using scale factor from Xft.dpi: 1`）。
- 测试：`verify-mvp-linux.sh` 2 项 HiDPI 断言（物理 760x960 + 逻辑 bounds；2x 下吸附到原点），均 PASS。
- 剩余缺口与验证步骤：
  1. 真实高 DPI 屏或 `xrandr` 多显示器混合 DPI：确认每个显示器 scale 正确、跨屏拖动后窗口尺寸/吸附不跳变；
  2. 分数缩放（1.25/1.5）文字与图标清晰度、图片预览尺寸、滚动条命中区域；
  3. Windows（PerMonitorV2）与 macOS Retina 真机缩放/字体渲染未验证；
  4. 命令示例：`GPUI_X11_SCALE_FACTOR=1.5 scripts/run-linux.sh` 或在系统设置切换 125%/150%/200% 后重复 `verify-mvp-linux.sh` 的关键步骤并截图对比。

## 6. 关联验证边界（非缺口项但需真机/真实桌面补验）

- **rfd 系统选择器成功路径**：沙箱无 `xdg-desktop-portal`/`zenity`/`kdialog`，仅验证了 rfd 调用失败 → 内置路径输入回退。在有 portal/zenity 的桌面需验证：点击“插入图片”弹出系统对话框、选择图片后直接插入并复制到 `images/`；选中非图片/取消时的行为（当前取消会回退到内置路径对话框，可按产品偏好调整）。
- **真实托盘宿主菜单交互**：已验证 SNI 注册与菜单标签原地刷新（`tray-icon` ksni + `gtk-sni-tray` 宿主），但未通过宿主菜单点击触发“新建笔记 / 打开待办 / 设置”动作；需在真实 KDE/GNOME/XFCE 面板点击菜单逐项验证。
- **Windows/macOS**：本轮完成 Windows 目标 `cargo check`（默认 + fallback，均无警告）与跨平台纯函数单测；真机运行（UI、托盘、全局热键、本地图片路径与字体渲染、自启动、单实例命名管道、恢复/备份）仍需按 `docs/CROSS-PLATFORM.md` 第 7 节验证。macOS 无 Darwin SDK，未做交叉编译。
- **回退 UI（fallback-ui）**：仅只读列表与语言/主题切换，不含笔记/待办编辑、设置页按钮与恢复入口交互，属于降级路径。
- **打包与签名**：未做安装包、代码签名、公证、自动更新。
