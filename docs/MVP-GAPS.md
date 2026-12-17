# Tips MVP 缺口清单与处理记录

对照 `docs/MVP-VERIFICATION.md`（MVP 基线记录）列出的缺口项，逐项说明本轮处理结果、
Linux 沙箱中已完成/未完成的边界，以及做不了的部分所需的环境与验证步骤。

- 分支：`feat/mvp`（本地提交，未 push）
- 环境：Xvnc `:99`（1364x1024，Xft.dpi=96）+ xfwm4；无 Wayland 合成器；
  无 xdg-desktop-portal、无 zenity/kdialog；无 fcitx/ibus，`XMODIFIERS` 未设置。

## 0. 本轮新增落地（非缺口清单，但影响验证）

| 项目 | 状态 | 实现 / 验证 |
|------|------|-------------|
| 图片插入系统文件选择器（rfd） | 已实现，回退路径已验证 | `crates/app/src/picker.rs` 使用 `rfd 0.18 FileDialog`（后台线程调用，避免阻塞 GPUI）；失败/不可用/取消时打开内置路径输入框；`report.images` 记录 `picker_attempts/selected/fallback`。Linux 沙箱无 portal/zenity，实测 rfd 报 `org.freedesktop.portal.Desktop` 不存在后自动回退到内置路径对话框并完成插入（`scripts/verify-mvp-linux.sh` PASS）。**rfd 成功选中文件的 UI 路径需在有 portal/zenity 的桌面补验**（见 5.1）。 |
| 删除笔记清理孤儿图片 | 已实现并测试 | `crates/app/src/images.rs` 扫描所有剩余笔记正文（Markdown `![..](images/..)`、HTML `<img src>`、`./images/..`、反斜杠路径、纯文本路径），仅删除 `images/` 下未被任何剩余笔记引用的文件；共享引用保留。5 个单测覆盖（包括 DB 删除集成）；`verify-mvp-linux.sh` 实测删除含图片笔记后 `images/` 归零并在 `report.images.removed_orphans` 记录。 |
| 托盘菜单随语言切换动态刷新 + 中英文菜单项 | 已实现并验证 | `crates/app/src/tray.rs` 保留 `MenuItem` 句柄，语言切换时原地更新 5 个菜单项与 tooltip；补齐菜单项：显示窗口 / 新建笔记 / 打开待办 / 设置 / 退出（en: Show window / New note / Open todos / Settings / Quit）。`tray.rs` 菜单事件接入新建笔记/待办/设置页切换。`verify-linux.sh` 实测 zh-CN → en → zh-CN 刷新且 `report.tray.menu_items/menu_locale/refresh_count` 正确（20 PASS / 0 FAIL）。**真实桌面托盘宿主的菜单点击交互未自动化验证**（gtk-sni-tray 宿主无交互菜单 UI）。 |
| 其他顺带补齐 | 已实现 | 设置页新增“启动/开机自动启动”复选框、“数据/立即备份/导出笔记”按钮；`report.autostart` 记录状态与路径。 |

## 1. 自动启动（Autostart）

**本轮状态：Linux 已实现并验证；Windows / macOS 未实现（缺真机环境）。**

- Linux 实现：`crates/app/src/autostart.rs`
  - 路径：`$XDG_CONFIG_HOME/autostart/tips.desktop`（未设置时 `$HOME/.config/autostart/tips.desktop`）；
  - 写入标准 Desktop Entry（`Type=Application`、`Exec=` 按 freedesktop 规则转义、`X-GNOME-Autostart-enabled=true`），采用临时文件 + rename；
  - UI：设置页“启动”卡片复选框；CLI：`--install-autostart` / `--remove-autostart`（不启动窗口，便于脚本/无头验证）。
- 测试：`autostart::tests` 3 项（Exec 引号/转义、Desktop Entry 字段、幂等启用/停用）；
  `verify-mvp-linux.sh` 使用临时 `XDG_CONFIG_HOME` 实测安装后文件存在且含 `Exec=`、`[Desktop Entry]`，移除后文件消失（PASS）。
- 缺失环境：无 Windows/macOS 真机。
- 后续验证步骤：
  1. **Windows**：实现 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的 `Tips` 值（当前 exe 路径加引号），验证任务管理器“启动”页出现并在注销/重启后拉起；`--remove-autostart` 删除该值。
  2. **macOS**：实现 `~/Library/LaunchAgents/com.tips.app.plist`（`ProgramArguments`、`RunAtLoad`），`launchctl bootstrap gui/$UID <plist>` / `bootout`；重启后验证进程拉起。
  3. 真实 Linux 桌面（GNOME/KDE/XFCE）注销重登，确认 autostart 生效且不会出现第二个实例（受单实例锁保护）。

## 2. 单实例（Single instance）

**本轮状态：已实现跨平台文件锁并验证；未实现“唤醒已有窗口”。**

- 实现：`crates/app/src/single_instance.rs` 对 `<data_dir>/tips.lock` 使用 `std::fs::File::try_lock`
  （Unix flock / Windows LockFileEx）；进程退出时 OS 自动释放，遗留锁文件不会阻塞下次启动；
  `main.rs` 在打开窗口前获取锁，第二个实例打印 `Tips is already running (data dir: ...)` 并以退出码 3 退出。
  `--no-single-instance` 可用于诊断/特殊场景。
- 测试：`single_instance::tests` 验证首个实例持锁、第二个返回 `AlreadyRunning`、释放后可重新获取；
  `verify-mvp-linux.sh` 在首个实例运行时再次启动同数据目录，断言退出码 3 且提示 already running（PASS）。
- 剩余缺口：第二个实例目前只退出，不会把“显示窗口/新建笔记”转发给已有实例（无 IPC 激活）。
- 后续步骤（可在 Linux 继续做）：
  1. 在数据目录增加 Unix domain socket（或 D-Bus 名 `com.tips.App`），第二实例发送 `show/new-note` 后退出；
  2. 第一实例监听并激活窗口；Windows 用命名管道/mutex + 消息窗口，macOS 用 `open -a`/DistributedNotification；
  3. 真机验证：双击两次图标仅一个窗口、第二实例触发首实例置前。

## 3. 导出 / 备份（Export / Backup）

**本轮状态：CLI + 设置页按钮 + 核心能力已实现并验证；定时/一键恢复未实现。**

- 实现：
  - `crates/core/src/db.rs` 新增 `Database::backup_to(dest)`：使用 SQLite `VACUUM INTO` 生成一致性快照，覆盖已有目标文件；
  - `crates/app/src/backup.rs`：
    - `backup_data(db, data_dir, dest)`：数据库快照 `tips.db` + `<data_dir>/images/*` 复制到 `dest/images/` + `backup.json` 清单；
    - `export_notes(db, data_dir, dest)`：每篇笔记导出为 `dest/notes/<id>_<标题>.md`（首行 `# 标题` + 正文），只复制仍被笔记引用的图片到 `dest/images/`，写 `export.json`；
  - CLI：`--backup <DIR>`、`--export-notes <DIR>`（在单实例锁之前执行，应用运行时也可备份/导出）；
  - UI：设置页“数据”卡片“立即备份”（写入 `<data_dir>/backups/<毫秒>`）与“导出笔记”（写入 `<data_dir>/exports/<毫秒>`），显示成功/失败信息。
- 测试：
  - core：`backup_to_vacuum_into_roundtrip`（快照完整性、schema v3、笔记/待办/设置、覆盖写入）；
  - app：`backup::tests` 2 项（备份 DB+图片+清单可重新打开；导出 Markdown 只带引用图片）；
  - 脚本：`verify-mvp-linux.sh` 实测 `--backup` 产出可打开 DB（2 笔记、1 已完成待办）与 `backup.json`，`--export-notes` 产出 2 篇 `.md` 与 `export.json`（PASS）。
- 剩余缺口：恢复/导入 UI、定时自动备份、压缩包/云同步、加密备份。
- 后续验证步骤：
  1. 在设置页点击“立即备份”，确认 `<data_dir>/backups/<ms>/tips.db`、`images/`、`backup.json` 生成；
  2. 退出应用，将备份目录中的 `tips.db` 与 `images/` 复制到全新数据目录后启动，确认笔记/待办/设置/图片恢复；
  3. 运行中执行 `--backup` 后检查 `PRAGMA integrity_check` 与 WAL 场景一致性。

## 4. Wayland 热键（Wayland global hotkey）

**本轮状态：未实现 / 无法在本沙箱验证。**

- 原因与缺失环境：
  - 当前仅有 Xorg `:99`（Xvnc + xfwm4），未安装/运行 Wayland 合成器；
  - `global-hotkey 0.11` 在 Linux 仅支持 X11；Wayland 下没有全局键盘抓取，需要通过
    `org.freedesktop.portal.GlobalShortcuts`（xdg-desktop-portal + 桌面后端）实现，需要合成器与 portal 服务；
  - 现有代码在 Wayland 下会保留 registration 的原始错误到 `report.hotkey.error` / `report.errors`，不会崩溃。
- 后续实现与验证步骤：
  1. 环境：安装 `weston`/`sway`/GNOME/KDE Wayland 会话，启动 `xdg-desktop-portal` 及对应后端（`xdg-desktop-portal-gtk`/`-kde`/`-gnome`），确认 `org.freedesktop.portal.Desktop` 在线；
  2. 代码：为 Wayland 会话接入 GlobalShortcuts portal（`ashpd` 或 `zbus` 调用 `CreateSession`/`BindShortcuts`/`ListShortcuts`，持久化 shortcut id 到 `settings.hotkey`），在设置页呈现 portal 授予的绑定；
  3. 验证：`--theme`/热键绑定后真实按键触发；拒绝/冲突时保留旧值；重启恢复；`report.hotkey.registered/error` 反映 portal 结果；
  4. 同时补验 M0 遗留的 Wayland 窗口项：`WindowKind::LayerShell`、无边框/置顶/边缘吸附（X11 逻辑不可直接套用）。

## 5. IME / HiDPI

### 5.1 IME（输入法）

**本轮状态：未验证；缺失输入法环境。**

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

**本轮状态：X11 2x 缩放冒烟已实测通过；混合 DPI/分数缩放未验证。**

- 已做：
  - `GPUI_X11_SCALE_FACTOR=2` 启动（`--main-bounds 60,40,380,480`）：X11 物理窗口 760x960、逻辑 bounds 保持 380x480，布局/中文/卡片/预览清晰无裁切；
  - 吸附仍按逻辑坐标工作：`xdotool windowmove 5 5`（物理）→ 逻辑 (2.5,2.5) → 吸附到 (0,0)；
  - 默认 1x 从 `Xft.dpi: 1` 计算（日志 `Using scale factor from Xft.dpi: 1`）。
- 测试：`verify-mvp-linux.sh` 新增 2 项 HiDPI 断言（物理 760x960 + 逻辑 bounds；2x 下吸附到原点），均 PASS。
- 剩余缺口与验证步骤：
  1. 真实高 DPI 屏或 `xrandr` 多显示器混合 DPI：确认每个显示器 scale 正确、跨屏拖动后窗口尺寸/吸附不跳变；
  2. 分数缩放（1.25/1.5）文字与图标清晰度、图片预览尺寸、滚动条命中区域；
  3. Windows（PerMonitorV2）与 macOS Retina 真机缩放/字体渲染未验证；
  4. 命令示例：`GPUI_X11_SCALE_FACTOR=1.5 scripts/run-linux.sh` 或在系统设置切换 125%/150%/200% 后重复 `verify-mvp-linux.sh` 的关键步骤并截图对比。

## 6. 关联验证边界（非缺口项但需真机补验）

- **rfd 系统选择器成功路径**：沙箱无 `xdg-desktop-portal`/`zenity`/`kdialog`，仅验证了 rfd 调用失败 → 内置路径输入回退。在有 portal/zenity 的桌面需验证：点击“插入图片”弹出系统对话框、选择图片后直接插入并复制到 `images/`；选中非图片/取消时的行为（取消会回退到内置路径对话框，可在后续按产品偏好调整）。
- **真实托盘宿主菜单交互**：已验证 SNI 注册与菜单标签原地刷新（`tray-icon` ksni + `gtk-sni-tray` 宿主），但未通过宿主菜单点击触发“新建笔记 / 打开待办 / 设置”动作；需在真实 KDE/GNOME/XFCE 面板点击菜单逐项验证。
- **Windows/macOS**：本轮未做真机运行/构建验证；新增模块中 autostart 在非 Linux 返回明确错误，其余（rfd、单实例锁、图片/备份/导出工具）使用跨平台 API，仍需按 `docs/CROSS-PLATFORM.md` 第 7 节在真机补验。
