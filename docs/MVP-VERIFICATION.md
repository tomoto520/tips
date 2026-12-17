# Tips MVP 实现与验证记录（Linux/X11 实测）

- 分支：`feat/mvp`（基线 commit `496eace`；MVP 功能提交 `b8415c0`；本轮后续改进在 `feat/mvp` 上本地提交；仅本地 commit，未 push）
- 日期：2026-12-17 / 2026-12-18（容器时间）
- 验证脚本：`scripts/verify-mvp-linux.sh`、`scripts/verify-linux.sh`
- 证据目录：`docs/evidence/mvp/`（报告、日志、13 张关键截图，含 HiDPI 2x 与设置页数据/恢复区）
- 运行环境：Xorg `:99`（Xvnc 1364x1024）+ xfwm4（无 compositor）；rustc/cargo 1.100.1
- 缺口清单与处理边界：`docs/MVP-GAPS.md`

## 1. 已实现项

### 第一阶段（核心闭环）

1. **主窗口小窗常驻布局（默认 380x680，最小 320x480）**
   - 顶部标题栏 + 语言快捷切换，分段页签：笔记 / 待办 / 设置；
   - 保留 M0 的 X11 无边框（`_MOTIF_WM_HINTS`）、置顶（`_NET_WM_STATE_ABOVE`）与屏幕/窗口边缘吸附（启动后显式移动、EWMH 重试、1.2s 后启用吸附）。
2. **笔记**
   - 新建（空笔记并聚焦标题）、编辑标题/正文、删除当前笔记；
   - 450ms 防抖自动保存，切换笔记/页签、失焦时立即落库；保存状态（保存中/已保存/错误）展示；
   - 卡片式笔记列表：标题/摘要、选中态高亮边框与阴影、按置顶+更新时间排序，空状态与新建入口。
3. **待办**
   - 输入框回车或“添加”按钮新建；勾选完成（完成后置底并显示删除线）；删除；
   - 顶部显示 `已完成/总数`，空状态提示。
4. **SQLite 持久化**
   - 迁移 v3 `0003_add_todos_and_settings.sql`（`todos`、`settings` 表及索引，附 `.down.sql`）；
   - 新增 `Todo` 结构与 `update_note / delete_note / get_note / create_todo / list_todos / set_todo_completed / delete_todo / get_setting / set_setting`；
   - 启动恢复笔记、待办与持久化设置（语言/主题/快捷键/备份计划）；数据库打开失败时回退内存库并在报告中记录原始错误；WAL/FTS5/外键/完整性检查保持。
5. **中英文切换**
   - 顶部快捷按钮与设置页均可即时切换；刷新所有输入框占位符、托盘菜单与报告 `i18n`；写入 `settings.language` 供重启恢复；中英文目录 key 数量一致（parity 单测通过）。

### 第二阶段

6. **Markdown 编辑与预览、图片插入**
   - 编辑/预览模式切换；预览使用 `gpui-component TextView::markdown`，实时读取编辑器内容（无需先保存）；
   - 点击“插入图片”优先调用系统文件选择器（`rfd 0.18 FileDialog`，后台线程调用避免阻塞 UI）；不可用/失败/取消时自动回退到内置路径输入对话框（路径 + 可选描述 + 错误提示 + 取消/插入），可用 `TIPS_FILE_PICKER=fallback` 强制回退；
   - 校验文件存在与格式（PNG/JPG/JPEG/GIF/WebP），复制到 `<data_dir>/images/<毫秒>_<文件名>`（重名追加 `_1`/`_2`），以 `![alt](images/<file>)` 追加到正文；`report.images` 记录选择器尝试/选中/回退次数与最近结果；
   - 预览通过自定义 `image_source` 解析本地相对路径（同时保留 http/https/data URI 默认行为）。
7. **删除笔记清理孤儿图片**
   - 删除笔记后扫描所有剩余笔记正文（Markdown `![..](images/..)`、HTML `<img src>`、`./images/..`、反斜杠与纯文本路径），仅删除 `<data_dir>/images/` 下不再被任何剩余笔记引用的文件；共享引用保留；
   - `report.images` 记录 `cleanup_runs / removed_orphans / cleanup_errors`。
8. **设置页**
   - 语言：简体中文 / English；
   - 主题：浅色 / 深色；
   - 全局快捷键：输入绑定 + “应用”/回车；成功时先解绑旧值再注册新值，`Ctrl+Alt+K` 实测可触发事件；非法或冲突绑定保留旧值并显示/报告原始错误；写入 `settings.hotkey` 供重启恢复；
   - 启动：开机自动启动复选框（Linux XDG `.desktop`；Windows `HKCU\...\Run` 值 `Tips`；macOS `~/Library/LaunchAgents/com.tips.app.plist`）；
   - 数据：
     - “立即备份”（`<data_dir>/backups/<毫秒>/`）、“导出笔记”（`<data_dir>/exports/<毫秒>/`）、“恢复最近备份”（校验最近有效备份 → 自动预备份 → 恢复 DB/图片与笔记/待办/语言/主题）；
     - “启动时备份”“每日备份”复选框（写入 `settings.backup_on_startup` / `backup_daily`）；
     - 显示成功/失败提示；`report.autostart`、`report.backup` 记录状态与路径。
9. **深浅色主题与视觉打磨**
   - 接入 gpui-component `Theme::change` 浅色/深色主题，Linux 保留 `Noto Sans CJK SC` 字体设置；
   - 卡片式列表、圆角、柔和阴影（`shadow_xs`/`shadow_lg`）、克制配色（中性背景 + 主色强调 + 危险色提示）、空状态与分段控件。

### 托盘、单实例与备份恢复

10. **托盘菜单**
    - 5 个菜单项：显示窗口 / 新建笔记 / 打开待办 / 设置 / 退出（en: Show window / New note / Open todos / Settings / Quit），带分隔线；
    - 语言切换时原地 `set_text` 刷新菜单项与 tooltip，不重建托盘图标；`report.tray` 记录 `menu_locale / menu_items / refresh_count`；
    - 菜单事件接入：显示/激活窗口、新建笔记、切换到待办/设置页、退出。
11. **单实例 + IPC 唤醒**
    - 启动时对 `<data_dir>/tips.lock` 获取文件锁（`File::try_lock`，跨平台）；`--no-single-instance` 可禁用；
    - 第一实例在 `<data_dir>/tips-ipc.sock`（Unix domain socket）或 `\\.\pipe\tips-<hash>`（Windows 命名管道）监听 `show-window`；
    - 第二实例启动时发送 `show-window` 后打印 `Tips is already running (data dir: ...)` 并以退出码 3 退出；
    - 第一实例收到后 `activate_window()` + 平台层 `show_and_focus`：X11 重新断言无边框/置顶、`ConfigureWindow(StackMode::ABOVE)`、`_NET_ACTIVE_WINDOW`；Windows `ShowWindow(SW_RESTORE)` + `HWND_TOPMOST` + `SetForegroundWindow`；macOS `makeKeyAndOrderFront` + `orderFrontRegardless`；
    - `report.instance` 记录 `lock_path / ipc_endpoint / ipc_ready / wake_requests / last_wake_ms / wake_error`。
12. **备份、恢复与定时备份**
    - `crates/core/src/db.rs`：`Database::backup_to`（`VACUUM INTO`）、`validate_database_file`（只读校验 schema 版本 1..=3、`integrity_check`、必需表）、`Database::restore_from_file`（SQLite 在线 Backup API + 自动迁移旧 schema）、`Database::replace_notes`；
    - `crates/app/src/backup.rs`：
      - `backup_data`：`tips.db` 快照 + `images/` + `backup.json`（含 `schema_version`）；
      - `export_notes`：每篇 `<id>_<标题>.md` + 仅引用图片 + `export.json`；
      - `--restore <DIR>` / `restore_data`：接受备份目录或导出目录；先校验（版本更新/损坏/缺表/manifest 不一致均拒绝，不改动当前数据、不产生预备份）；校验通过后自动备份当前库到 `<data_dir>/backups/pre-restore-<ms>/`；备份恢复替换 DB + `images/`，导出恢复替换笔记 + `images/` 并保留待办/设置；当前库损坏时原样保全 `tips.db`/`-wal`/`-shm` 后重建；有实例锁时拒绝覆盖运行中的实例；
      - 定时备份：`backup_on_startup`、`backup_daily`、`backup_last_daily`；启动时 `run_scheduled_backups`（启动备份 + 当日首次每日备份）；运行中轮询约 60s 检查每日到期；每日按 UTC 日期去重；CLI `--backup-schedule off|startup|daily|both`。

### CLI 与回退路径、跨平台

- 新增 CLI：
  - `--install-autostart` / `--remove-autostart`（Linux XDG `.desktop` / Windows Run 键 / macOS LaunchAgents plist 安装/移除，不启动窗口）；
  - `--backup <DIR>`（SQLite `VACUUM INTO` 快照 + `images/` + `backup.json` 清单）；
  - `--export-notes <DIR>`（每篇笔记导出 `<id>_<标题>.md`，仅复制被引用的图片 + `export.json`）；
  - `--restore <DIR>`（校验并恢复备份或导出目录，恢复前自动备份当前库，输出 JSON 摘要）；
  - `--backup-schedule <off|startup|daily|both>`（写入定时备份设置并输出 JSON，不启动窗口）；
  - `--no-single-instance`（同时禁用文件锁与 IPC 唤醒）、`--theme <light|dark>`、`--locale` 显式覆盖（未传时按 `settings.language` 恢复）；热键按照 `settings.hotkey` 注册；
- `--no-default-features --features fallback-ui` 可编译运行：展示状态摘要、笔记/待办只读列表，支持语言与主题切换（无输入控件，降级为只读视图）；
- `Report` 新增 `theme`、`images`、`autostart`、`instance`、`backup` 与托盘刷新相关字段（向后兼容原有 M0 JSON 字段）。

## 2. 运行方式

```bash
# 构建（默认 gpui-component UI）
cargo build -p tips-app

# Linux 运行（脚本会处理 DBus 发现与可选托盘宿主）
DISPLAY=:99 scripts/run-linux.sh

# 直接运行示例（固定窗口位置/数据目录，关闭托盘便于本地调试）
./target/debug/tips-app \
  --data-dir ./mvp-output/run/data \
  --report ./mvp-output/run/report.json \
  --no-tray

# 指定语言/主题（显式参数优先于已保存设置）
./target/debug/tips-app --locale en --theme dark --data-dir /tmp/tips

# 无头 CLI 示例
./target/debug/tips-app --data-dir ./data --backup ./backup-dir
./target/debug/tips-app --data-dir ./data --export-notes ./export-dir
./target/debug/tips-app --data-dir ./data --restore ./backup-or-export-dir
./target/debug/tips-app --data-dir ./data --backup-schedule both
./target/debug/tips-app --install-autostart
./target/debug/tips-app --remove-autostart

# 强制图片选择器使用内置路径回退对话框
TIPS_FILE_PICKER=fallback ./target/debug/tips-app --no-tray

# 回退 UI
cargo build -p tips-app --no-default-features --features fallback-ui
```

- 数据目录默认遵循 XDG（Linux `~/.local/share/tips`，Windows `%APPDATA%\tips`，macOS `~/Library/Application Support/tips`），图片存于其下 `images/`，备份/导出默认写入 `backups/`、`exports/`；
- 启动后默认加载已保存的语言/主题/快捷键/备份计划，未保存时默认中文、浅色、`Ctrl+Alt+Space`、不定时备份；
- 其他用法：`./target/debug/tips-app --help`。

测试与验证命令：

```bash
cargo test -p tips-core
cargo test -p tips-app
DISPLAY=:99 scripts/verify-linux.sh       # M0 窗口/吸附/热键/单实例 IPC 唤醒/托盘菜单刷新/SQLite/i18n 回归
DISPLAY=:99 scripts/verify-mvp-linux.sh   # MVP UI 自动化（xdotool + SQLite 断言 + CLI + 恢复/定时备份 + HiDPI + 截图）
```

## 3. 测试结果

| 检查项 | 结果 | 证据 |
|--------|------|------|
| `cargo test -p tips-core` | **28 passed / 0 failed** | `docs/evidence/mvp/core-tests.log`（迁移/回滚/v2→v3、笔记/待办/设置、`VACUUM INTO` 备份、schema 校验拒绝更新/损坏/缺表、在线恢复与旧 schema 升级、`replace_notes`、快照几何、i18n parity/回退/插值） |
| `cargo test -p tips-app` | **27 passed / 0 failed** | `docs/evidence/mvp/app-tests.log`（快捷键、笔记摘要、图片导入/唯一命名/格式校验/引用提取/孤儿清理含 DB 集成、选择器回退判定、备份/导出、备份恢复+预备份、拒绝更新 schema、导出恢复、定时备份、最近备份选择、autostart Linux/Windows/macOS 构建器与启停、单实例锁、IPC 命令/命名管道名/Unix 服务收发/过期 socket 替换） |
| `scripts/verify-linux.sh`（M0 回归） | **21 PASS / 0 FAIL** | `m0-output/linux/summary.txt`（无边框、置顶堆叠、初始/peer 位置、5 个吸附场景、Ctrl+Alt+Space、单实例 IPC 唤醒后主窗口 active 且位于 peer 之上、ksni 托盘注册、托盘初始中文菜单、zh→en→zh 原地刷新、schema v3 首次迁移 `[1,2,3]`、重启幂等、zh-CN/en） |
| `scripts/verify-mvp-linux.sh`（MVP UI 自动化） | **33 PASS / 0 FAIL** | `docs/evidence/mvp/summary.txt` 与 13 张截图（含 `12-hidpi-2x.png`、`13-settings-data.png`） |
| Linux fallback 路径 `cargo check -p tips-app --no-default-features --features fallback-ui` | **通过**（无告警） | 本轮实跑输出 |
| Windows 目标交叉检查 `cargo check -p tips-app --target x86_64-pc-windows-gnu` | **通过**（默认与 fallback 两条路径，均无告警） | 本轮实跑输出；真机 UI/自启动注册表/命名管道运行未验证 |
| macOS 交叉检查 | **未完成**（Linux 缺 Darwin SDK/`-arch` 工具链，同 M0） | 需 macOS 真机 |

`verify-mvp-linux.sh` 自动覆盖的 33 项：

1. 构建与两组单元测试（3 项）；
2. 笔记：新建+输入标题/正文+防抖自动保存；从列表选中已有笔记并编辑；保存后列表重排再切回目标笔记（3 项）；
3. Markdown 预览模式切换不异常（1 项，含截图）；
4. 图片插入：弹窗、路径校验、复制到 `images/` 并追加 Markdown；`report.images` 记录 rfd 尝试 + 回退路径（2 项）；
5. 待办：新建两条、勾选第一条完成、删除未完成项（3 项）；
6. 设置：切到 English（DB + report）、切到深色主题（DB + report）、快捷键改绑 `Ctrl+Alt+K`（DB + report 注册成功）、新热键实际触发事件（4 项）；
7. 删除当前笔记（数据库剩余 2 条）+ 删除笔记后清理孤儿图片（`images/` 为空、`cleanup_runs>=1`、`removed_orphans` 含插入文件）（2 项）；
8. 重启恢复：主题 dark、语言 en、快捷键 `Ctrl+Alt+K` 恢复并触发、schema v3 且 `newly_applied=[]`、笔记/待办/编辑内容恢复（2 项）；
9. 单实例：运行中最小化主窗口后再次启动同数据目录 → 退出码 3、`show-window` 送达（`wake_requests` 递增）、主窗口 active；窗口重新可见且含 `_NET_WM_STATE_ABOVE`（2 项）；
10. CLI：`--backup`（快照可重开：2 笔记、1 已完成待办、`backup.json`）、`--export-notes`（2 篇 Markdown + 清单）、`--install-autostart`/`--remove-autostart`（临时 `XDG_CONFIG_HOME` 下 `.desktop` 创建/删除）（3 项）；
11. 恢复 CLI：备份格式恢复（校验 schema、自动 pre-restore 备份含被改数据、恢复 2 笔记+待办+图片）；拒绝 schema v99 且不改动数据/不产生预备份；导出 Markdown 恢复（2 笔记+引用图片+预备份）（3 项）；
12. 定时备份：`--backup-schedule both` + 首次启动生成启动/每日备份并记录 `last_daily`；同日重启只新增启动备份、每日跳过（计数 0→2→3）（2 项）；
13. 设置页恢复入口：滚动到数据区点击“恢复最近备份”，`restore_runs>=1`、生成预备份、笔记仍为 2（1 项，截图 `13-settings-data.png`）；
14. HiDPI 2x：逻辑 380x480 对应物理 760x960 且无 errors；2x 下吸附到屏幕原点（2 项，含 `12-hidpi-2x.png`）。

说明：自动化脚本坐标按本环境 1364x1024、xfwm4、主窗口初始位置 100,100 标定；若更换显示环境需同步调整脚本中的相对坐标。

## 4. 未完成 / 未验证项

缺口逐项状态、缺失环境与验证步骤见 `docs/MVP-GAPS.md`，摘要如下：

- **自动启动**：Linux XDG autostart 已实测；Windows Run 注册表与 macOS LaunchAgents 已实现代码路径、纯函数单测并通过 Windows 交叉检查，真机生效/注销重登/launchctl 集成未验证（缺 Windows/macOS 真机）。
- **单实例**：文件锁 + IPC 唤醒（Unix socket / Windows 命名管道）已实现；Linux 实测通过；Windows 命名管道运行时与 macOS 窗口激活需真机验证；唤醒命令仅 `show-window`。
- **导出 / 备份 / 恢复**：备份/导出/恢复（备份与导出格式）/启动时与每日定时备份已实现并验证（单测、CLI、设置页恢复按钮与开关）；无独立后台守护进程、无旧备份自动清理/压缩/加密/云同步；设置页恢复入口仅“最近有效备份”，不支持选择任意目录或恢复导出目录（CLI 支持）。
- **Wayland 热键**：本沙箱仅有 Xorg，`global-hotkey 0.11` Linux 仅支持 X11；Wayland 需接入 `org.freedesktop.portal.GlobalShortcuts`，未实现/未验证（缺条件）；Wayland 窗口（LayerShell/无边框/置顶/吸附）亦未实测。
- **IME**：沙箱无 fcitx/ibus/XIM 服务与 `XMODIFIERS`，GPUI X11 走 XIM 路径，未验证预编辑/候选窗/提交（缺条件）。
- **HiDPI**：X11 `GPUI_X11_SCALE_FACTOR=2` 冒烟通过（物理 760x960、逻辑 bounds、2x 吸附）；混合 DPI/分数缩放、Windows/macOS 真机缩放未验证。
- **其他**：
  - **Windows/macOS 真机运行验证**（UI、托盘、全局热键、本地图片路径与字体渲染、自启动、单实例命名管道、恢复/备份）；
  - **真实桌面托盘宿主**：已验证 SNI 注册与菜单标签原地刷新，未通过真实 KDE/GNOME/Waybar 面板点击菜单动作；
  - **rfd 成功选中路径**：沙箱无 `xdg-desktop-portal`/`zenity`，仅验证失败→内置路径回退；需在有 portal/zenity 的桌面补验系统对话框选中/取消行为；
  - **回退 UI（fallback-ui）**：仅只读列表与语言/主题切换，不含编辑、设置页按钮与恢复入口交互；
  - **打包与签名**：未做安装包、代码签名、公证、自动更新；
  - **其他产品化项**：笔记搜索/置顶切换、待办编辑与拖拽排序、撤销/重做、快捷键冲突提示本地化文案。

## 5. 已知注意事项

- 新增数据库迁移 v3 向下回滚脚本 `0003_add_todos_and_settings.down.sql`；升级 v2→v3 保留已有 notes 与 FTS 数据（有单测）。
- 主题切换时 `Theme::change` 后重新设置 Linux 字体族，避免中文字体回退不确定。
- 快捷键冲突/非法绑定的原始错误会保留在 `report.hotkey.error` 与 `report.errors`，并显示在设置页；失败时旧绑定保持不变。
- 图片选择器在无 portal/zenity 环境会在 `app.log` 记录 D-Bus/zenity 错误并自动回退到内置路径输入框，属预期行为；`report.images.last_picker_result` 为 `imported-fallback`。
- 删除笔记后的孤儿清理为保守策略：只要任何剩余笔记正文出现该 `images/<name>` 引用就保留；无法解析的图片不会被误删。
- 单实例 IPC：Unix socket 位于 `<data_dir>/tips-ipc.sock`，进程崩溃遗留的 socket 会在持有文件锁的新实例启动时清理；`--no-single-instance` 同时禁用锁与 IPC；`--restore` 在检测到运行中实例时拒绝执行。
- 恢复校验先于预备份：被拒绝的快照不会写入 `<data_dir>/backups/`，也不会改动当前数据；备份恢复会替换 `images/` 目录，导出恢复保留待办与设置。
- 定时备份每日去重按 UTC 日期（`YYYY-MM-DD`），仅在应用启动或运行期间触发；`report.backup` 中的路径为实际生成的备份目录。
