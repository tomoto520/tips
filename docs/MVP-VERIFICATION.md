# Tips MVP 实现与验证记录（Linux/X11 实测）

- 分支：`feat/mvp`（基线 commit `496eace`，从原工作分支创建；仅本地 commit，未 push）
- 日期：2026-12-17（容器时间）
- 验证脚本：`scripts/verify-mvp-linux.sh`、`scripts/verify-linux.sh`
- 证据目录：`docs/evidence/mvp/`（报告、日志、11 张关键截图）
- 运行环境：Xorg `:99`（Xvnc 1364x1024）+ xfwm4（无 compositor）；rustc/cargo 1.100.1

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
   - 启动恢复笔记、待办与持久化设置（语言/主题/快捷键）；数据库打开失败时回退内存库并在报告中记录原始错误；WAL/FTS5/外键/完整性检查保持。
5. **中英文切换**
   - 顶部快捷按钮与设置页均可即时切换；刷新所有输入框占位符与报告 `i18n`；写入 `settings.language` 供重启恢复；中英文目录 key 数量一致（parity 单测通过）。

### 第二阶段

6. **Markdown 编辑与预览、图片插入**
   - 编辑/预览模式切换；预览使用 `gpui-component TextView::markdown`，实时读取编辑器内容（无需先保存）；
   - 内置“插入图片”对话框（路径 + 可选描述 + 错误提示 + 取消/插入）；
   - 校验文件存在与格式（PNG/JPG/JPEG/GIF/WebP），复制到 `<data_dir>/images/<毫秒>_<文件名>`，以 `![alt](images/<file>)` 追加到正文；
   - 预览通过自定义 `image_source` 解析本地相对路径（同时保留 http/https/data URI 默认行为）。
7. **设置页**
   - 语言：简体中文 / English；
   - 主题：浅色 / 深色；
   - 全局快捷键：输入绑定 + “应用”/回车；成功时先解绑旧值再注册新值，`Ctrl+Alt+K` 实测可触发事件；非法或冲突绑定保留旧值并显示/报告原始错误；写入 `settings.hotkey` 供重启恢复。
8. **深浅色主题与视觉打磨**
   - 接入 gpui-component `Theme::change` 浅色/深色主题，Linux 保留 `Noto Sans CJK SC` 字体设置；
   - 卡片式列表、圆角、柔和阴影（`shadow_xs`/`shadow_lg`）、克制配色（中性背景 + 主色强调 + 危险色提示）、空状态与分段控件。

### 回退路径与跨平台

- `--no-default-features --features fallback-ui` 可编译运行：展示状态摘要、笔记/待办只读列表，支持语言与主题切换（无输入控件，降级为只读视图）；
- 新增 CLI：`--theme <light|dark>`；`--locale` 为显式覆盖，未传时按 `settings.language` 恢复；热键按照 `settings.hotkey` 注册；
- `Report` 新增 `theme` 字段（向后兼容原有 M0 JSON 字段）。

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

# 回退 UI
cargo build -p tips-app --no-default-features --features fallback-ui
```

- 数据目录默认遵循 XDG（Linux `~/.local/share/tips`，Windows `%APPDATA%\tips`，macOS `~/Library/Application Support/tips`），图片存于其下 `images/`；
- 启动后默认加载已保存的语言/主题/快捷键，未保存时默认中文、浅色、`Ctrl+Alt+Space`；
- 其他用法：`./target/debug/tips-app --help`。

测试与验证命令：

```bash
cargo test -p tips-core
cargo test -p tips-app
DISPLAY=:99 scripts/verify-linux.sh       # M0 窗口/吸附/热键/托盘/SQLite/i18n 回归
DISPLAY=:99 scripts/verify-mvp-linux.sh   # MVP UI 自动化（xdotool + SQLite 断言 + 截图）
```

## 3. 测试结果

| 检查项 | 结果 | 证据 |
|--------|------|------|
| `cargo test -p tips-core` | **24 passed / 0 failed** | `docs/evidence/mvp/core-tests.log`（迁移/回滚/v2→v3 升级保留笔记、笔记更新删除、待办 CRUD/排序、设置覆盖、快照几何、i18n parity/回退/插值） |
| `cargo test -p tips-app` | **4 passed / 0 failed** | `docs/evidence/mvp/app-tests.log`（快捷键解析与规范化、笔记摘要、图片格式校验、图片文件名与 Markdown 拼接） |
| `scripts/verify-linux.sh`（M0 回归，更新为 v3/380x680） | **18 PASS / 0 FAIL** | `m0-output/linux/summary.txt`（无边框、置顶堆叠、初始/peer 位置、5 个吸附场景、Ctrl+Alt+Space、ksni 托盘、schema v3 首次迁移 `[1,2,3]`、重启幂等、zh-CN/en） |
| `scripts/verify-mvp-linux.sh`（MVP UI 自动化） | **18 PASS / 0 FAIL** | `docs/evidence/mvp/summary.txt` 与 11 张截图 |
| Windows 目标交叉检查 `cargo check -p tips-app --target x86_64-pc-windows-gnu` | **通过**（默认与 fallback 两条路径） | 本轮实跑输出；真机 UI 未验证 |
| Linux fallback 路径 `cargo check ... --features fallback-ui` | **通过**（无告警） | 本轮实跑输出 |
| macOS 交叉检查 | **未完成**（Linux 缺 Darwin SDK/`-arch` 工具链，同 M0） | 需 macOS 真机 |

`verify-mvp-linux.sh` 自动覆盖的 18 项：

1. 构建与两组单元测试（3 项）；
2. 笔记：新建+输入标题/正文+防抖自动保存；从列表选中已有笔记并编辑；保存后列表重排再切回目标笔记（3 项）；
3. Markdown 预览模式切换不异常（1 项，含截图）；
4. 图片插入：弹窗、路径校验、复制到 `images/` 并追加 Markdown（1 项）；
5. 待办：新建两条、勾选第一条完成、删除未完成项（3 项）；
6. 设置：切到 English（DB + report）、切到深色主题（DB + report）、快捷键改绑 `Ctrl+Alt+K`（DB + report 注册成功）、新热键实际触发事件（4 项）；
7. 删除当前笔记（数据库剩余 2 条）（1 项）；
8. 重启恢复：主题 dark、语言 en、快捷键 `Ctrl+Alt+K` 恢复并触发、schema v3 且 `newly_applied=[]`、笔记/待办/编辑内容恢复（2 项）。

说明：自动化脚本坐标按本环境 1364x1024、xfwm4、主窗口初始位置 100,100 标定；若更换显示环境需同步调整脚本中的相对坐标。

## 4. 未完成 / 未验证项

- **Windows/macOS 真机运行验证**：本轮仅完成 Windows `cargo check`（默认 + fallback）与 Linux 实际运行；真实 Windows/macOS 的 UI、托盘、全局热键、本地图片路径与字体渲染需真机验证（清单见 `docs/CROSS-PLATFORM.md` 第 3/4/7 节）。
- **Wayland**：当前环境仅有 Xorg + xfwm4；`WindowKind::LayerShell`、Wayland 下无边框/置顶/吸附未实测；`global-hotkey 0.11` 在 Linux 仅支持 X11，Wayland 下会在报告中保留原始注册错误。
- **真实桌面托盘宿主**：托盘仍通过 session D-Bus + `gtk-sni-tray-standalone --watcher` 验证 ksni 注册；真实 KDE/GNOME/Waybar 宿主与托盘菜单文本随语言切换刷新未实测（当前切换语言不会重建托盘菜单）。
- **回退 UI（fallback-ui）**：仅提供只读列表与语言/主题切换，不含笔记/待办编辑与快捷键设置交互，属于降级路径。
- **图片插入交互**：当前为内置路径输入对话框，未接入系统原生文件选择器；删除笔记不会清理已复制到 `images/` 的孤儿图片；预览不支持远程图片尺寸控制/本地图片缺失占位。
- **打包与签名**：未做安装包、代码签名、公证、自动更新。
- **其他产品化项**：笔记搜索/置顶切换、待办编辑与拖拽排序、撤销/重做、快捷键冲突提示的本地化文案等未在本次 MVP 范围实现。

## 5. 已知注意事项

- 新增数据库迁移 v3 向下回滚脚本 `0003_add_todos_and_settings.down.sql`；升级 v2→v3 保留已有 notes 与 FTS 数据（有单测）。
- 主题切换时 `Theme::change` 后重新设置 Linux 字体族，避免中文字体回退不确定。
- 快捷键冲突/非法绑定的原始错误会保留在 `report.hotkey.error` 与 `report.errors`，并显示在设置页；失败时旧绑定保持不变。
