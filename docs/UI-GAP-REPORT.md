# tips · MVP 交互自检与原型对齐报告

- 日期：2026-12-18
- 分支：`feat/mvp`（本地提交，不 push、不打包）
- 对照材料：
  - 单文件原型：`/trae/shared/agv2_8ba4d978b29c681a1fc22844243368f0ac1d64bb/tips-handoff/tips-prototype.html`
  - 差距文档：`/trae/shared/agv2_8ba4d978b29c681a1fc22844243368f0ac1d64bb/tips-handoff/UX-PROTOTYPE-GAP.md`
- 实际实现：`feat/mvp`（GPUI 0.3.0 + gpui-component 1.0.0，Linux X11 实跑）

## 1. 共享材料可读性验证

| 文件 | 行数 | 字节数 | 读取结果 | sha256 前 20 位 |
| --- | ---: | ---: | --- | --- |
| `tips-prototype.html` | 6662 | 372610 | 可读；自包含单文件 HTML，含样式/脚本/内联资源，state key `tips.prototype.state.v1` | `cf13a5ae04f66435a9ab` |
| `UX-PROTOTYPE-GAP.md` | 151 | 22492 | 可读；19 页面（P01–P19）、26 交互（I01–I26）、G01–G09 与待复核项 | `183fc09a7eec6b063177` |

两份文件均实际读取并用于逐页/逐交互对照；未修改共享盘文件。

## 2. 验证结果总览

| 验证项 | 命令 / 方式 | 结果 |
| --- | --- | --- |
| Core 单测 | `cargo test -p tips-core` | 28 passed / 0 failed |
| App 单测 | `cargo test -p tips-app` | 34 passed / 0 failed |
| 基础 Linux 验证 | `DISPLAY=:99 bash scripts/verify-linux.sh --no-build` | **21 PASS / 0 FAIL** |
| MVP Linux 验证 | `DISPLAY=:99 bash scripts/verify-mvp-linux.sh --no-build` | **41 PASS / 0 FAIL** |
| UI 审计（扩展） | `DISPLAY=:99 bash scripts/verify-ui-audit-linux.sh --no-build` | **93 PASS / 0 FAIL** |
| fallback UI 检查 | `cargo check -p tips-app --no-default-features --features fallback-ui` | 通过，无警告 |
| Windows 交叉检查 | `cargo check -p tips-app --target x86_64-pc-windows-gnu` | 通过，无警告 |
| 默认构建警告 | `cargo check -p tips-app` | 通过，无警告 |

> 说明：`verify-linux.sh` / `verify-mvp-linux.sh` 中全局热键测试会按原型行为唤出快速记录浮层，脚本已补 `Esc` 关闭浮层再继续后续点击断言；`verify-ui-audit-linux.sh` 已按 v2 动作栏与紧凑布局重新校准，并新增动作栏/图钉/菜单/搜索/格式/待办/设置滚动/最小化唤醒等断言（47 → 93 项）。`verify-mvp-linux.sh` 中笔记卡片选择按真实排序（置顶笔记 `SQLite FTS5 check` 固定第一）校准，编辑现有笔记改为编辑该置顶笔记、再切回新建的 MVP 笔记。脚本变更仅影响自动化回归，不改变产品行为。

## 3. 修复清单（每项附截图与验证）

截图根目录：`docs/evidence/ui-audit/final/`（下列路径均相对该目录，特殊标注除外）。

### 3.1 本轮自检发现并修复的交互/功能缺陷

| # | 问题 | 修复 | 验证 / 截图 |
| --- | --- | --- | --- |
| 1 | 360 宽度图片插入弹窗溢出、Esc/点击遮罩无效、关闭后焦点丢失 | 弹窗宽度 `min(full, 332px)`、内边距收敛；遮罩独立点击层 + Esc 关闭；关闭/插入后回焦编辑器或标题 | `s2 Escape closes dialog and restores editor focus`、`s2 backdrop click closes dialog and restores editor focus`；`05-image-dialog-360.png`、`06-image-after-escape-360.png`、`07-image-after-backdrop-360.png` |
| 2 | 笔记为空时顶部 New 与空态 CTA 重复 | 空列表时不渲染列表与顶部 New，仅保留居中空态 CTA | `s2 deleting all notes reaches empty state`；`08-notes-empty-360.png` |
| 3 | Tab / 笔记卡片无法用键盘聚焦，点击选中无焦点反馈 | Tab、笔记卡片使用 keyed FocusHandle 加入 Tab 顺序；Enter/Space 触发；加焦点环样式 | `s5 keyboard activates Todos tab`、`s5 keyboard selects second note card`；`11-keyboard-focus-todos-tab.png`、`12-keyboard-todos-active.png`、`13-keyboard-focus-note-card.png`、`14-keyboard-card-selected.png` |
| 4 | 待办添加后输入框丢焦点；标题区域只有勾选框可点；删除 × 无说明 | 添加后回焦 `todo_input`；标题整行可点击切换完成；勾选框绑定标题 `accessibility_label`；× 增加 tooltip/无障碍标签 | `s2 todo add keeps focus and Enter adds`、`s2 todo title click toggles completion`；`04-todos-completed-360.png` |
| 5 | 设置复选框只有小方块可点；勾选无勾号；360 宽度字号按钮换行后 XL 无法点 | 复选框使用整行 `.label()`；接入 `gpui_kit_assets::Assets` 显示勾号；设置行随宽度换行且可点击 | `s1 checkbox label click toggles debug terminal`、`s1 checkbox toggles debug terminal off again`、`s1 wrapped XL font button is clickable at 360`；`01-settings-360-en.png`、`02-settings-checkbox-checked.png`、`03-settings-360-en-font18.png` |
| 6 | 窗口关闭时未落盘的自动保存可能丢失 | 注册 `on_window_should_close` 调用 `flush_before_close`，托盘退出同样 flush | `s4 window close exits app`、`s4 close flushes pending autosave` |
| 7 | 恢复最近备份无确认；恢复失败无错误显示；恢复成功后界面偏好不同步 | 新增恢复确认弹窗（取消/确认/Esc/遮罩）；失败保留弹窗并显示红字错误；成功后 `sync_preferences_from_db` 同步主题/语言/字号/字体/透明度/终端/置顶/吸附/滑块 | `s3b restore error surfaced in dialog`、`s3 restore applies *`（主题/语言/字号/字体/透明度/终端/置顶/吸附共 11 项）；`09-restore-before.png`、`09b-restore-confirm.png`、`10-restore-synced-360.png`、`10b-restore-error.png` |
| 8 | 恢复后「恢复最近备份」按钮实测坐标偏移、深色设置页底部不可达 | 调整设置页结构（移除常驻 autostart 状态行，仅保留错误行）并更新回归脚本滚动/坐标 | `settings restore entry (UI button)`（`verify-mvp` PASS，notes=2、pre-restore 备份创建）；`docs/evidence/ui-audit/final/` 对应截图 |
| 9 | 深色调试终端 chip 对比度低、最新日志被顶出可视区 | 终端头部 chip 改自定义浅色文字 + hover；日志行数 8→6 保证最新输出可见 | `s3d` 全部命令断言；`10e-terminal-commands.png`、`10f-terminal-final.png` |
| 10 | 恢复/切换语言后设置页控件占位符、主题字体 token 不一致 | 语言切换刷新输入占位符；主题切换后重新应用字号 rem；System 主题按 `window_appearance` 解析并持久化 | `s1 locale switches to English`、`s1 theme System persists selection`、`s1 theme System resolves for current appearance`；`01-settings-360-en.png` |

### 3.2 对照原型补齐的功能差异

| # | 原型项 | 修复/实现 | 验证 / 截图 |
| --- | --- | --- | --- |
| 11 | P06 / I06 快速记录浮层 | 笔记/待办切换、Enter 保存、Shift+Enter 换行、Esc/遮罩关闭、草稿跨开关保留；顶栏「速记/Quick」、全局热键、托盘菜单、终端 `quick` 均可呼出 | `s3c quick capture opens`、`s3c quick note saves title+body and closes`、`s3c quick todo saves`、`s3c Escape closes quick capture`、`s3c quick capture keeps draft across close/reopen`；`10c-quick-capture-note.png`、`10d-quick-capture-todo.png` |
| 12 | P12 / I20 托盘 7 项 + 动态文案 | 托盘菜单 7 项：打开 tips / 快速记录笔记 / 新建待办 / 置顶窗口或取消置顶 / 设置 / 调试终端 / 退出 tips；语言切换与置顶状态动态刷新 | `verify-linux` 的 `tray menu labels (initial zh-CN)`、`tray menu dynamic refresh`、`verify-mvp` 的 `always-on-top stacking`；报告 `tray.menu_items` 与 `ui.pinned` |
| 13 | I03 置顶切换 | 顶栏图钉、设置「始终置顶」、终端 `pin [on/off]`、托盘菜单四处联动；Linux X11 EWMH `_NET_WM_STATE_ABOVE` 实际清除/恢复 | `s3c header pin toggle updates state`、`s3c unpin clears X11 _NET_WM_STATE_ABOVE`、`s3c re-pin restores X11 _NET_WM_STATE_ABOVE`、`s3d terminal pin off` |
| 14 | 最新反馈第 1 条：顶栏置顶去文字 | 顶栏只保留图钉图标：已置顶用实心按钮 + `pin.svg`，未置顶用 ghost + `pin-off.svg`；悬浮提示「已置顶 · 点击取消置顶」/「置顶窗口」，同时作为无障碍标签 | `s3c header pin toggle updates state`；`pin/header-zh.png`、`pin/header-tooltip.png`、`pin/header-unpinned-zh.png`、`pin/header-unpinned-tooltip.png` |
| 15 | P08 / I14 / I15 字体、字号、透明度 | 「默认/宋体/等宽」阅读字体作用于笔记正文/预览/卡片/快速记录文本区；字号 13/14/16/18；透明度 70–100 滑块；均落库持久化 | `s1 wrapped XL font button is clickable at 360`、`s3d terminal font serif`、`s3d terminal opacity 80`、`verify-mvp` 的 `font size setting (16px large) persisted`、`opacity setting (70% slider) persisted`；`03-settings-360-en-font18.png` |
| 16 | P13 / I19 调试终端命令 | 支持 `help/?`、`clear`、`close/exit`、`status`、`notes`、`todos`、`theme <light|dark|system>`、`lang <zh|en>`、`font <default|serif|mono|13-18>`、`fontsize`、`opacity <70-100>`、`pin [on|off]`、`snap <left|right|top|bottom|ghost|on|off>`、`size <w>x<h>`、`backup`、`export`、`quick [note|todo]`、`tray`；输入框 Enter 执行 | `s3d terminal theme system`、`font serif`、`opacity 80`、`lang en`、`pin off`、`size resizes window`、`snap left docks to screen edge`、`snap ghost restores origin`、`terminal command counter`；`10e-terminal-commands.png` |
| 17 | P07 / P10 系统主题、窗口开关 | 主题增加「跟随系统/System」；设置增加「始终置顶」「自动吸附」复选框；关闭自动吸附后拖拽不再吸附 | `s1 theme System persists selection`、`s1 theme System resolves for current appearance`、`s3 restore applies pin state`、`s3 restore applies auto-snap state` |
| 18 | I02 自动吸附 | `snap_enabled` 持久化；设置/终端/托盘可控制；保持屏幕四边与 peer 窗口边缘吸附 | `verify-linux` 的 5 项 snap 断言；`verify-mvp` 的 `always-on-top stacking` 之前 peer 吸附断言 |
| 19 | P17 恢复错误态 | 无有效备份时错误信息在弹窗内显示，不关闭弹窗；CLI 拒绝更高 schema 备份且不修改数据 | `s3b restore error surfaced in dialog`、`restore rejects newer schema`；`10b-restore-error.png` |
| 20 | P18 / I25 多宽度响应 | 360 / 390 为单列折叠布局，768 / 1024 / 1440 为左右分栏宽布局；最小窗口 360×480 | 截图 `widths/notes-360.png`、`widths/notes-390.png`、`widths/notes-768.png`、`widths/notes-1024.png`、`widths/notes-1440.png`；`verify-mvp` 的 `responsive wide layout`、`resizable min 360x480` |

### 3.3 尚存或需设计决策的差异

| 项 | 现状 | 说明 / 建议 |
| --- | --- | --- |
| I05 双击缩放手柄重置 390×680 | **未生效**：代码已接入 `click_count >= 2`，但 X11 原生 `_NET_WM_MOVERESIZE` 抓取指针后第二次点击未到达应用（实测点击两次 `resize_events=1`，窗口尺寸未变） | 需决策：自研拖拽缩放循环（替换原生 resize）/ 保留原生并去掉双击承诺 / 提供其他重置入口；当前可用终端 `size 390x680` + `snap ghost` 达到等效效果 |
| I07 / P09 快捷键冲突 | 已实现输入、校验、`Apply` 持久化与错误提示；无录制态、冲突占用方列表、重试/仍要使用/恢复默认 | 需交互设计与产品决策；当前保留手动输入组合键 |
| P11 / I16 / I17 备份恢复 | 已实现：立即备份（SQLite 快照 + manifest）、导出 Markdown（含图片）、恢复最近备份（确认/错误/同步）；CLI 支持 `--backup/--restore/--export-notes` 与定时备份 | 与原型差异：原型为 JSON 粘贴/文件/示例 + 结构校验 + 加载态 + 撤销；需决策统一备份格式（JSON vs 目录快照）、字段规范、覆盖 vs 合并、图片内嵌/引用、是否保留 Markdown 导出 |
| P08 / I14 字号模型 | 4 档 13/14/16/18 为全局 UI rem 缩放（延续上一轮用户要求） | 原型 13–18px 仅作用于笔记内容且连续；需设计确认全局 vs 仅正文、是否连续滑杆 |
| P08 / I15 窗口透明度 | 70–100% 作用于整个窗口（内容 + 背景），无点击穿透 | 原型仅桌面舞台窗口；需确认是否仅背景/是否点击穿透/最小文字对比度 |
| P01 笔记列表 | v2 紧凑卡片：标题+2 行摘要+底部元数据（相对时间 / 图片数 / 待办数），有图时 40×40 缩略图；标题行单一计数 + 主操作栏含搜索（标题/正文包含过滤）；选中/删除/新建/空态保留 | 已按 v2 与 380 紧凑反馈改造；仍缺分类/标签（数据模型无字段）、置顶笔记、分组、全文搜索高亮；见第 6、7 节 |
| P02 / I11 待办 | 新增（Enter/按钮）、勾选/标题切换、删除 ×、`done/total` 计数、空态 | 缺撤销/toast、完成动画、按日期分组、来源笔记跳转、删除确认 |
| P03 / P04 / I09 Markdown | 标题+正文自动保存、Markdown 预览、图片插入；v2 格式动作条（标题/加粗/斜体/无序列表/任务清单/引用/代码/链接/图片，按选区/当前行切换并自动保存） | 已补齐格式按钮与可钉选；仍缺全屏编辑/返回、预览内任务勾选回写、清空草稿 |
| P05 / I10 图片插入 | 当前为路径输入弹窗（fallback），校验空路径、复制到 `data/images` 并插入 Markdown | 原型为图片面板/示例图/粘贴拖入/附件条；需先定图片选择器方案（rfd 在 Linux 环境不可用时的 fallback 体验） |
| P12 / I20 / I21 托盘与窗口关闭 | 7 项文本菜单，动态置顶文案；顶栏动作栏已含「最小化到托盘」（`minimize_window`，IPC 唤醒可恢复 `IsViewable`）；关闭窗口=退出并落盘，托盘「退出 tips」同 | 仍无托盘图标/托盘菜单解释与键盘方向键导航；关闭行为与托盘图标需产品决策；Linux Wayland 尚未实机验证 |
| P15 / I04 缩放反馈 | 四边四角 5px 原生缩放手柄；无尺寸 HUD、无吸附状态缩放解除策略 | 原型最小 336×480、最大 720×880；MVP 按需求支持 360–1440、最小 360×480，需确认最大尺寸与 HUD 必要性 |
| P16 / I18 空态与清空 | 笔记/待办空态已对齐；无「清空数据」「恢复演示数据」UI 与 macOS/Windows 验证 | 原型空态预览是评审能力；真实应用是否提供清空数据需确认（破坏性操作与撤销策略） |
| P13 / I19 调试终端 | 命令与开关已对齐；日志仅保留/显示最近 6 行（原型最多 140 行）、无 ↑↓ 历史、`Ctrl+\`` 仅窗口已聚焦时生效 | 需确认是否仅 Debug/高级设置、日志脱敏、命令权限；历史与无焦点快捷键待补齐或决策 |
| I23 键盘焦点/可访问性 | Tab 可依次到达顶栏/动作栏/Tab/搜索/卡片/编辑器；Esc 关闭动作菜单并恢复原焦点（即使打开菜单时焦点在编辑器输入框，已修复）；菜单项/菜单行暂不能方向键导航；恢复弹窗与终端无焦点陷阱；无屏幕阅读器完整语义 | 需按原型焦点顺序继续补齐动作菜单键盘导航，并做平台可访问性验收 |
| 最新反馈第 2 条（可钉选动作栏） | **已按 v2 落地**：6 处上下文动作栏、默认 2–3 个、≤640 最多 2（>640 最多 3）、其余进「…」、菜单项图标+名称+一句解释+图钉开关、可钉出/取消并持久化、宽度变化即时调整容量；详见第 6 节 | 仍需设计决策：待办「来源」动作（无数据字段）、菜单键盘导航、删除/恢复无撤销 toast |

## 4. 当前实际页面按钮 / 功能清单（供设计对照 v2）

图标现状：除图钉（本地 Lucide `pin.svg` / `pin-off.svg`）、勾选框勾号（`gpui-kit-assets`）、待办删除 `×`、拖拽提示 `⋮⋮` 外，其余均为纯文字按钮；无图标体系（搜索/标签/更多/日历等未引入）。

### 4.1 顶栏（所有页面固定）

| 位置 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 顶栏左 | `T` 标记 + `Tips` + 中间空白拖拽区 | 字母 T 方块 | 按住拖动窗口（`on_mouse_down` 起始移动，记 `drag_events`）；吸附开启时沿用吸附逻辑 | 高（窗口操作） |
| 顶栏右（Quick 左侧） | `⋮⋮` | 文本提示 | 仅视觉提示，不单独响应点击/拖拽（拖拽热区为左侧+中间空白） | — |
| 顶栏右 | `速记` / `Quick` | 无（文字） | 打开快速记录浮层（笔记页签初始）；高频入口 | **高**（建议 v2 常驻/钉住候选） |
| 顶栏右 | 图钉 | `pin.svg`（已置顶，secondary 实心） / `pin-off.svg`（未置顶，ghost） | 切换置顶（持久化 + X11 EWMH + 托盘文案同步）；悬浮/无障碍文案「已置顶 · 点击取消置顶」/「置顶窗口」 | **高**（最新已去「已置顶」文字） |
| 顶栏右 | `EN` / `中文` | 无（文字） | 切换界面语言 zh-CN ↔ en（持久化 + 托盘/占位符刷新） | 中（首次设置/演示常用） |

### 4.2 标签栏（所有页面）

| 位置 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 标签栏 | `笔记` / `Notes` | 无 | 切换笔记页；可 Tab 聚焦 + Enter/Space；键盘焦点环 | **高** |
| 标签栏 | `待办` / `Todos` | 无 | 切换待办页；可 Tab 聚焦 + Enter/Space | **高** |
| 标签栏 | `设置` / `Settings` | 无 | 切换设置页；可 Tab 聚焦 + Enter/Space | 中 |

### 4.3 笔记页

| 位置 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 列表标题行右 | `新建` / `New` | 无（文字，主按钮） | 新建空笔记并选中、聚焦标题；无笔记时隐藏，仅保留空态 CTA | **高** |
| 笔记列表 | 笔记卡片（标题 + 摘要） | 无（文字卡片） | 点击选中加载到编辑器；可 Tab 聚焦 + Enter/Space；选中高亮 + 焦点环；显示标题与正文摘要（2 行截断） | **高** |
| 编辑器标题行右 | `删除` / `Delete` | 无（ghost 文字） | 立即删除当前选中笔记（无确认，同时清理孤立图片）；空列表时隐藏 | 中（危险，建议确认/撤销） |
| 编辑器工具栏左 | `编辑` / `Edit` | 无 | 切到编辑模式（自动保存标题/正文） | **高** |
| 编辑器工具栏左 | `预览` / `预览`（`Markdown preview`） | 无 | 切到 Markdown 预览模式；隐藏「插入图片」 | 中 |
| 编辑器工具栏左 | `插入图片` / `Insert image` | 无 | 打开图片插入弹窗（仅编辑模式显示） | 中 |
| 编辑器工具栏右 | `已保存` / `保存中…` / 错误文本 | 无（只读状态） | 自动保存状态反馈：`Saved`/`Saving…`/错误（红字），约 600ms 防抖 | 状态反馈 |
| 标题输入 | 标题占位符 `Title` | — | 输入标题并自动保存 | **高** |
| 正文输入 | 占位符 `开始写作… 支持 Markdown` | — | 多行正文编辑、自动保存；应用阅读字体 | **高** |
| 空态 | `暂无笔记，创建一条开始使用` + `新建笔记` / `New note` | 无 | 单一居中 CTA，新建首条笔记 | **高**（首次） |

### 4.4 图片插入弹窗（覆盖层）

| 位置 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 弹窗 | 图片路径输入 | — | 输入本地图片路径（PNG/JPG/GIF/WebP）；空路径显示错误 | 中 |
| 弹窗 | 描述（可选）输入 | — | 作为图片替代文本写入 Markdown | 低 |
| 弹窗底部 | `取消` / `Cancel` | 无 | 关闭弹窗并回焦编辑器/标题 | 中 |
| 弹窗底部 | `插入` / `Insert` | 无（主按钮） | 校验并复制图片到 `data/images`，在正文追加 Markdown；失败在弹窗显示错误；Esc/点击遮罩同取消 | 中 |

### 4.5 待办页

| 位置 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 标题行 | 标题 + `done/total done` 计数 | 无 | 只读计数（如 `1/3 已完成`） | 状态 |
| 输入行 | 待办输入框 | — | 回车添加，添加后保持焦点连续录入 | **高** |
| 输入行右 | `添加` / `Add` | 无（主按钮） | 点击添加待办 | **高** |
| 每条待办左 | 复选框 | 勾选 SVG（`gpui-kit-assets`） | 点击切换完成；无障碍标签为待办标题 | **高** |
| 每条待办中 | 标题文字 | 无 | 整行点击切换完成/取消；完成后删除线 + 弱化色 | **高** |
| 每条待办右 | `×` | 文字 `×` | 删除该待办；tooltip/无障碍文案「删除」 | 中（危险） |
| 空态 | `暂无待办` / `No todos yet` | 无 | 列表为空时显示 | 状态 |

### 4.6 设置页

| 分组 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 外观 · 语言 | `简体中文` / `English` 两段按钮 | 无 | 切换界面语言并持久化 | 中 |
| 外观 · 主题 | `浅色` / `深色` / `跟随系统` | 无 | 切换主题；`system` 按系统外观解析；持久化 | 中（深色常用） |
| 外观 · 字号 | `小13` / `中14` / `大16` / `特大18` | 无 | 设置全局 rem 字号；360 宽度下换行可点；持久化 | 中 |
| 外观 · 阅读字体 | `默认` / `宋体` / `等宽` | 无 | 切换笔记正文/预览/卡片/快速记录文本区字体；持久化 | 中 |
| 外观 · 透明度 | 滑块 70–100 及左右标签 | 滑块圆点 | 拖动调整窗口透明度 70–100%，实时生效并持久化 | 低-中 |
| 偏好 | `显示调试终端` 复选框 | 勾选 SVG | 整行可点；开关面板；持久化（命令行 `--debug-terminal` 可强制显示） | 低（开发） |
| 偏好 | `开机自动启动` 复选框 | 勾选 SVG | 写/删系统自启动项；失败在行下显示错误红字 | 低 |
| 偏好 | `始终置顶` 复选框 | 勾选 SVG | 与顶栏图钉/托盘/终端同步；持久化 + EWMH | 中 |
| 偏好 | `自动吸附` 复选框 | 勾选 SVG | 控制拖拽吸附屏幕/窗口边缘；持久化 | 中 |
| 快捷键 | 输入框 + `应用` / `Apply` | 无 | 输入组合键（如 `Ctrl+Alt+Space`）并注册；显示 Active 绑定与校验错误/已更新提示 | 中 |
| 数据 | `立即备份` / `Back up now` | 无 | 生成 SQLite 快照 + manifest 到 `data/backups/<时间戳>`；显示路径提示/错误 | 中 |
| 数据 | `导出笔记` / `Export notes` | 无 | 导出 Markdown（含引用图片）到目录；显示导出数量/路径/错误 | 中 |
| 数据 | `恢复最近备份` / `Restore latest backup` | 无 | 打开恢复确认弹窗（不直接覆盖） | 低-中（危险） |
| 数据 | `启动时备份` / `Back up on startup` 复选框 | 勾选 SVG | 控制启动时备份调度；持久化 | 低 |
| 数据 | `每日备份` / `Daily backup` 复选框 | 勾选 SVG | 控制每日首次运行备份；持久化 | 低 |
| 数据 | 内联成功/错误提示 | 无（文本） | 备份/导出/恢复结果与错误信息（红字/普通） | 状态 |

### 4.7 恢复确认弹窗（覆盖层）

| 位置 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 弹窗 | 标题「恢复最近备份」+ 说明 | 无 | 提示将用最近备份覆盖当前数据，并自动创建恢复前安全备份 | 中 |
| 弹窗 | 错误文本（失败时） | 无（红字） | 无有效备份/校验失败时显示在弹窗内并保持弹窗 | 错误态 |
| 弹窗底部 | `取消` / `Cancel` | 无 | 关闭弹窗（Esc/遮罩同） | 中 |
| 弹窗底部 | `确认恢复` / `Restore` | 无（主按钮） | 执行恢复：整库替换 + 预恢复快照 + 同步全部界面偏好；失败显示错误 | 低-中（危险） |

### 4.8 快速记录浮层（覆盖层）

| 位置 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 浮层顶部 | 标题 `快速记录` / `Quick capture` | 无 | 只读标题 | — |
| 浮层顶部 | `笔记` / `Note`、`待办` / `Todo` 切换按钮 | 无 | 切换记录类型；切换保留各自草稿 | **高** |
| 浮层主体 | 笔记文本域 / 待办输入框 | — | 笔记支持多行（Shift+Enter 换行、Enter 保存）；待办 Enter 保存；Esc 关闭；点击遮罩关闭；草稿跨开关保留 | **高** |
| 浮层底部 | `取消` / `Cancel` | 无 | 关闭浮层（保留草稿） | 中 |
| 浮层底部 | `保存` / `Save` | 无（主按钮） | 保存笔记/待办并关闭；笔记保存后在笔记页选中新笔记；保存失败显示错误 | **高** |

### 4.9 调试终端面板（设置开启 / `--debug-terminal` / 托盘 / 终端开关）

| 位置 | 名称/文案 | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 面板头部 | `调试终端` / `Debug terminal` + 状态圆点 | 无 | 只读标题 | — |
| 面板头部右 | `help` chip | 无（文字 chip） | 执行 `help` 输出命令列表 | 低（开发） |
| 面板头部右 | `status` chip | 无 | 执行 `status` 输出主题/语言/字体等状态 | 低（开发） |
| 面板头部右 | `清空` / `Clear` chip | 无 | 清空日志并记录 cleared | 低（开发） |
| 面板头部右 | `关闭` / `Close` chip | 无 | 收起面板（不关闭开关，除 CLI 强制显示） | 低（开发） |
| 面板日志区 | 最近 6 行日志 | 无（等宽文本） | 只读滚动日志；空时显示 `暂无日志` | 低（开发） |
| 面板底部 | 命令输入框 `输入命令 (help)…` | — | Enter 执行命令（支持 theme/lang/font/opacity/pin/snap/size/backup/export/quick/tray/notes/todos/help/clear/close） | 低（开发） |

### 4.10 托盘菜单（7 项，纯文本无图标）

| 顺序 | 名称/文案（中文 / 英文） | 图标 | 行为 | 常用度 |
| --- | --- | --- | --- | --- |
| 1 | 打开 tips / Open tips | 无 | 显示并聚焦主窗口（保持置顶状态） | **高** |
| 2 | 快速记录笔记 / Quick capture note | 无 | 显示窗口并打开快速记录（笔记） | **高** |
| 3 | 新建待办 / New todo | 无 | 显示窗口并打开快速记录（待办） | 中 |
| 4 | 置顶窗口↔取消置顶 / Pin window↔Unpin window | 无 | 切换置顶并同步顶栏图钉、设置与 label | 中 |
| 5 | 设置 / Settings | 无 | 显示窗口并切到设置页 | 中 |
| 6 | 调试终端 / Debug terminal | 无 | 显示窗口并切到调试终端（开发用） | 低 |
| 7 | 退出 tips / Quit tips | 无 | flush 自动保存与 report 后退出进程 | 低 |

### 4.11 窗口交互与隐藏入口（非页面按钮）

| 入口 | 触发方式 | 行为 | 常用度 |
| --- | --- | --- | --- |
| 窗口拖动 | 顶栏左侧/中间空白按下拖动 | 原生移动；吸附开启时吸附屏幕/其他窗口边缘 | **高** |
| 四边四角缩放 | 窗口边缘 5px 隐形手柄（上/下/左/右/四角） | 8 向原生缩放；最小 360×480；记录 `resize_events`/`last_resize_edge` | **高** |
| 双击缩放手柄 | 设计目标：双击重置 390×680 并回默认位置 | 代码已接入，但 X11 原生 moveresize 抓取导致第二次点击未到达应用，当前**未生效** | 低 |
| 全局热键 | 默认 `Ctrl+Alt+Space`，设置可改 | 唤醒/置顶主窗口并打开快速记录浮层 | **高** |
| `Ctrl+\`` | 窗口有焦点时按下 | 开关快速记录浮层（主页面快捷键）；启动无焦点时需先聚焦 | 中 |
| 置顶状态 | 启动默认置顶；设置/托盘/终端/图钉可改 | 持久化；Linux X11 EWMH `_NET_WM_STATE_ABOVE` 同步 | 中 |
| CLI 参数 | `--debug-terminal`、`--backup <dir>`、`--restore <dir>`、`--export-notes <dir>`、`--backup-schedule ...`、`--install-autostart`、`--remove-autostart`、`--main-bounds`、`--peer-window` 等 | 启动页/自动化/备份恢复/自启管理（非页面按钮） | 低（运维/开发） |

> 最新反馈第 2 条“默认只显示用户钉住的常用动作（2–4 个，窄屏更少），其余收进「…」，菜单每项图标+名称+一句解释，可钉出/取消并持久化”已按 v2 原型落地，见第 6 节（第 4 节为 v1 自检时的按钮清单，保留作历史对照）。

## 5. 截图证据索引

目录：`docs/evidence/ui-audit/final/`

| 文件 | 内容 |
| --- | --- |
| `01-settings-360-en.png` | 360 宽英文设置页（主题 Light/Dark/System、字号换行、字体、透明度） |
| `02-settings-checkbox-checked.png` | 复选框整行点击 + 调试终端开启（含勾号图标） |
| `03-settings-360-en-font18.png` | 滚动后设置底部（偏好/热键/数据）与 XL 18 持久化结果 |
| `04-todos-completed-360.png` | 待办添加/完成/计数 360 宽 |
| `05-image-dialog-360.png` | 图片插入弹窗 360 宽不溢出 |
| `06-image-after-escape-360.png` | Esc 关闭弹窗后回焦编辑器（自动保存验证） |
| `07-image-after-backdrop-360.png` | 点击遮罩关闭弹窗后回焦编辑器 |
| `08-notes-empty-360.png` | 删除全部笔记后的单一空态 CTA |
| `09-restore-before.png`、`09b-restore-confirm.png` | 恢复前数据状态 + 恢复确认弹窗 |
| `10-restore-synced-360.png` | 恢复后主题/语言/字号/字体/透明度/终端/置顶/吸附同步 |
| `10b-restore-error.png` | 无有效备份时弹窗内错误态 |
| `10c-quick-capture-note.png`、`10d-quick-capture-todo.png` | 快速记录笔记/待办浮层 |
| `10e-terminal-commands.png`、`10f-terminal-final.png` | 调试终端命令执行与 `size`/`snap` 结果 |
| `11`–`14-keyboard-*.png` | Tab 焦点环、键盘切换 Todos、笔记卡片键盘选中 |
| `pin/header-zh.png` | 中文顶栏已置顶：仅图钉图标（无「已置顶」文字） |
| `pin/header-tooltip.png` | 已置顶悬浮提示「已置顶 · 点击取消置顶」 |
| `pin/header-unpinned-zh.png` | 未置顶状态：ghost pin-off 图标 |
| `pin/header-unpinned-tooltip.png` | 未置顶悬浮提示「置顶窗口」 |
| `widths/notes-360.png`、`notes-390.png`、`notes-768.png`、`notes-1024.png`、`notes-1440.png` | 360/390/768/1024/1440 宽度最终二进制截图（360/390 单列，768+ 左右分栏） |

> 说明：`notes-1440.png` 在临时 Xvnc `:98`（1600×1000，无合成器）抓取，窗口四周黑边为透明阴影落在黑色根窗口上的截图伪影；窗口内容区宽度为 1440 逻辑像素。其余截图在 `:99` 获取。

## 6. v2 可钉选动作栏落地（对照 `tips-handoff-v2`）

对照材料（共享盘，只读，未修改）：
- `/trae/shared/agv2_ff277019355c7780b9403cf8dd2573e57934abbd/tips-handoff-v2/tips-prototype.html`（10917 行 / 530947 字节，可读）
- `/trae/shared/agv2_ff277019355c7780b9403cf8dd2573e57934abd/tips-handoff-v2/UX-PROTOTYPE-GAP.md`（203 行 / 28242 字节，可读）

### 6.1 落地内容

| 上下文 | 动作（id / 名称） | 默认钉选 | 说明 |
| --- | --- | --- | --- |
| 标题栏 `header` | `pin` 置顶、`settings` 设置、`minimize` 最小化到托盘、`quick` 快速记录 | `pin, settings, minimize` | 全窗口仅一个图钉，位于标题栏右侧动作栏；钉住=primary 实心强调色 `pin.svg`，未钉住=ghost 虚线描边 `pin-off.svg`，悬浮「已置顶 · 点击取消置顶 / 置顶窗口」；容量 ≤640 显示前 2 个（380 下为 pin + settings + …），>640 显示前 3 个（700 下为 pin + settings + minimize + …） |
| 主页面 `main` | `new-note` 新建笔记、`new-todo` 新建待办、`quick` 快速记录、`search` 搜索笔记 | `new-note, new-todo, quick, search` | 出现在笔记/待办页标题行右侧；搜索动作切到笔记并聚焦搜索框；新建待办切到待办并聚焦输入框 |
| 编辑器 `editor` | `edit` 编辑、`preview` 预览、`image` 插入图片、`delete` 删除笔记（danger） | `edit, preview, delete` | 替换旧独立按钮；删除经动作菜单/钉出后可执行并清理孤立图片 |
| 格式工具条 `editorFormat` | `heading` 标题、`bold` 加粗、`italic` 斜体、`list` 无序列表、`task` 任务清单、`quote` 引用、`code` 代码、`link` 链接、`image` 图片 | `bold, list, image` | 仅编辑模式显示；标题/列表/任务/引用按当前行切换，加粗/斜体/代码/链接包裹选区或插入占位并选中；修改后自动保存 |
| 待办项 `todo` | `toggle` 完成/恢复、`copy` 复制文本、`delete` 删除待办（danger） | `copy, delete` | 每行右侧动作栏；复制写入系统剪贴板（`xclip` 验证） |
| 设置页 `settings` | `appearance` 外观与主题、`shortcut` 快捷键、`window` 窗口与终端、`data` 数据与备份、`backup` 从备份恢复、`export` 导出备份 | `appearance, shortcut, data` | 前 4 项滚动定位到对应设置卡片；备份打开恢复确认弹窗；导出执行既有导出流程 |

统一行为：
- 菜单每项 = 图标 + 名称 + 一句解释 + 右侧图钉开关；危险动作 `danger` 用警示色图标/文字。
- 图钉开关：钉出时插入列表首位、取消时移除；写入 SQLite `settings.pinned_actions`（JSON，按上下文），菜单不关闭，菜单底部显示「已钉选 p 个 · 当前宽度最多显示 n 个 · 钉选自动保存」。
- 容量：`width <= 640` → 2，否则 3；窗口宽度变化时按当前帧宽度即时重算（`verify-ui-audit` 实测 700→380→700 容量 3→2→3）。
- 菜单：按动作栏右侧锚点右对齐并 clamp，空间不足自动上翻；高度受限时可滚动；点击遮罩 / Esc 关闭；打开时把键盘焦点移到根并记录原焦点，关闭时恢复（修复焦点在编辑器输入框时 Esc 无法关闭菜单的问题）。
- 图标：从 `gpui-kit-assets` 复制 27 个 Lucide SVG 到 `crates/app/assets/icons/` 并 `include_bytes!` 嵌入；按钮 32×32 compact、ghost/secondary/primary 状态、`tooltip` 与 `accessibility_label`。
- 文案：`zh-CN.json` / `en.json` 新增 `ab.*`、`search.*`、`time.*`、`notes.meta.*`、`notes.pin_action.tooltip.*` 共 85 个 key。
- 报告字段（`report.rs`）：`ui.action_bar_capacity`、`ui.pinned_actions`、`ui.action_menu_open`、`ui.format_actions`、`ui.last_format_action`、`ui.minimize_events`、`ui.note_search_query`、`ui.visible_note_count`。
- 数据：core `Note` 增加 `updated_at`；`list_notes/search_notes/get_note` 读取该列用于相对时间与排序。
- 最小化恢复：Linux `platform::linux::show_and_focus` 增加 `map_window`，实测最小化后 `IsUnMapped`、第二实例 IPC 唤醒后 `IsViewable`。

### 6.2 与 v2 原型的差异 / 修复

| # | 差异 / 问题 | 处理 | 证据 / 验证 |
| --- | --- | --- | --- |
| v2-1 | 顶部「已置顶」文字与图钉重复 | 去掉文字，仅图钉两态 + 悬浮说明（沿用并强化为动作栏内单一图钉） | `16-header-pin-pinned-380.png`、`17-header-pin-unpinned-380.png`、`17b/17c-*-hover-380.png`；`s3c header pin toggle`、`s6 header pin *` |
| v2-2 | 六处上下文动作栏 + 钉选持久化 | 全部落地，默认值见 6.1；`pinned_actions` 落库且重启恢复 | `18`–`26-*.png`、`s6 default pinned actions`、`s6 pin quick/italic/export`、`s6b reopened pinned * persisted` |
| v2-3 | 菜单「图标+名称+一句解释+图钉开关」 | 已实现；钉选不关菜单；`…` 按钮激活态可见 | `18-header-menu-380.png`、`22-format-menu-380.png`、`24-format-menu-italic-pinned-380.png`、`26-settings-menu-380.png`、`25-todo-menu-380.png` |
| v2-4 | 宽度变化容量即时调整（≤640 最多 2，>640 最多 3） | 按帧宽计算；`verify-ui-audit` 实测 live resize 3→2 | `30-actions-700-cap3.png`、`31-actions-380-resized-cap2.png`；`s6 action bar capacity at 380/700`、`s6b capacity updates live on width change` |
| v2-5 | 设置动作滚动定位到卡片 | 改用 GPUI 原生 `overflow_y_scroll + track_scroll + scrollbar`（gpui-component `overflow_y_scrollbar` 会覆盖自定义 handle），按 child bounds 索引 1..4 计算偏移；data/shortcut 滚动自动 clamp 到底部 | `27-settings-scrolled-window-380.png`、`28-settings-scrolled-data-380.png`；`s6` 设置动作截图 |
| v2-6 | 焦点在编辑器时 Esc 无法关闭动作菜单 | 打开菜单时记录 `window.focused` 并聚焦根 `FocusHandle`，关闭时恢复原焦点 | `s6 Escape closes menu when editor had focus`（新增断言） |
| v2-7 | 搜索仅形态无功能 | 新增笔记搜索框（标题/正文包含过滤），过滤列表并自动切换选中笔记与编辑器；清空恢复；空结果提示 | `15-search-filter-380.png`；`s6 note search records query/filters visible notes/clearing restores all notes` |
| v2-8 | 格式工具条按钮缺失 | 新增 `markdown_format` 纯函数 + 9 个格式动作 + 3 个单测 | `s6 format bold action counted/last/bold writes markdown to DB`；`23-format-bold-applied-380.png` |
| v2-9 | 待办「来源」动作 | **未实现**：数据模型无来源字段，按约定不擅自改数据口径 | 列入待设计决策（第 8 节） |
| v2-10 | 主操作栏/编辑器等原有入口迁移 | 旧 `速记` 文字、独立 `新建`、`删除`、`编辑/预览/插入图片` 按钮均收进动作栏/菜单；无笔记时搜索与菜单可新建，空态保留 | `20-main-menu-380.png`、`21-editor-menu-380.png`、`08-image-after-escape-360.png`、`08-notes-empty-360.png` |

截图：`docs/evidence/ui-audit/final/15`–`32-*.png`。

## 7. 380 宽紧凑反馈修复（逐条前后对照）

截图目录：`docs/evidence/ui-audit/final/v2-compact/`（before = 改造前 380 宽；after = 改造后 380 宽）。

| 反馈 | 改造前问题 | 本次处理 | 前后截图 |
| --- | --- | --- | --- |
| 1. 顶部两个图钉 | 旧实际顶栏为「⋮⋮ 速记 图钉 EN」；v2 原型评审截图出现两个图钉（标题旁 + 筛选旁）；要求只保留一个、放标题栏右侧 | 顶栏动作栏只保留一个 `pin`：位于标题栏右侧第一项；钉住=实心强调色 `pin.svg`，未钉住=ghost 虚线描边 `pin-off.svg`，悬浮文案说明状态；「速记」文字、旧 `⋮⋮` 移除，快速记录进入 `…` 菜单 | `before-380-notes.png` / `after-380-notes.png`；两态悬浮：`16/17/17b/17c-*.png` |
| 2. 笔记计数重复 | 反馈指出 tab 上的“3”与“最近编辑 3 条”重复；实际实现核对后**没有** tab badge，也没有「最近编辑 N 条」 | 标题行仅保留唯一计数 `notes.count`（如「2 条笔记」）；不新增任何重复计数/副标题 | `before-380-notes.png` / `after-380-notes.png`（标题行「我的笔记 2 条笔记」单一计数） |
| 3. 卡片信息重排 | 原型卡片顶部分类「工作」+ 时间「54 分钟前」，缩略图占位较大；实际数据无分类字段 | 分类「工作」：实际数据模型无分类/标签字段，**暂不实现**（列设计决策）。时间：新增 `Note.updated_at` 与 `relative_time_label`（刚刚/N 分钟前/N 小时前/昨天/N 天前），与图片数、待办任务数统一放在卡片底部元数据行。标题 `text_sm` line-height 1.2、摘要 `text_xs` line-height 1.3 两行截断；卡片 `px 12 / py 10 / gap 6`。缩略图仅正文存在本地图片时显示，40×40 cover，无图不占位 | `before-380-notes.png` / `after-380-notes.png`；有缩略图与元数据：`after-380-notes-thumbnail.png` |
| 4. 整体压缩 | 旧布局 header/搜索/卡片间距偏松；存在说明文字与空白 | 380 宽：header 保持 44px（≤44）；搜索框高 34px（≤36）；卡片 padding 12/10（10–12）；列表 gap 8px；写法/结果提示等非必要文案去掉；待办输入行与列表行同步收紧（见 `after-380-todos.png`）；设置页标题行加入动作栏（见 `after-380-settings.png`） | `before-380-{notes,todos,settings}.png` / `after-380-{notes,todos,settings}.png` |

> 已知细节（留待 v3）：380 宽列表可视高度为内容区 40%（最大 260px），选中卡片为三行摘要时第二张卡片底部元数据可能被列表下沿轻微裁切（列表可滚动）；更细的卡片节奏、留白、选中态与暗色对比等按用户要求等体验设计 v3 再统一调整。

## 8. 仍需设计决策 / 未做项

| 项 | 现状 | 建议决策 |
| --- | --- | --- |
| 分类/标签（如「工作」） | 实际数据模型只有 title/body/pinned/updated_at，无分类字段；卡片分类未实现 | 需确定分类数据模型（单值/多值/颜色）、卡片与筛选入口、导入导出兼容 |
| 待办「来源」动作（todo source） | 动作表无 `source`；数据模型无来源笔记字段 | 需确定待办与笔记的关联模型及跳转交互 |
| 待办复制内容 | 目前仅复制标题文本到剪贴板 | 需确认是否连同完成态/来源/多行格式 |
| 动作菜单键盘导航 | Tab 可到动作栏按钮，Esc 可关并回焦；菜单项/图钉开关无法用方向键在菜单内移动 | 需定焦点陷阱、方向键循环、Enter/Space 语义与关闭后焦点落点 |
| 动作栏最小容量与溢出策略 | 固定：≤640 显示 2、>640 显示 3；用户钉选仅在该容量内展示 | 需确认是否允许用户选择「窄屏显示 1」、钉选超过容量时排序规则（当前按钉选列表顺序、新钉选置顶） |
| 搜索交互 | 标题/正文简单包含过滤，不区分大小写；无高亮、无 FTS 排序、无防抖（逐键即时过滤） | 需确认是否接 FTS5 高亮、范围（标题/正文/待办）、空态与清除按钮样式 |
| 设置动作滚动定位反馈 | 点击后滚动到对应卡片（data/shortcut 因内容不足 clamp 到底部），无目标卡片高亮 | 是否加短暂高亮/闪动或滚动对齐顶部留边 |
| 删除/恢复撤销 | 删除笔记/待办、恢复备份均无 toast/撤销（备份恢复有确认弹窗与预恢复快照） | 需定 toast 体系与撤销时限 |
| 紧凑视觉细节（v3） | 列表高度/卡片密度、缩略图圆角与比例、暗色层级、菜单宽度与间距等为功能性落地 | 等体验设计 v3 原型统一对齐 |
| 上一轮未决项 | 双击缩放手柄重置（X11 原生 moveresize 未生效）、快捷键冲突 UX、字号/透明度模型、托盘图标与菜单解释、Wayland 未实机验证、备份格式（JSON vs 快照） | 沿用第 3.3 节结论，待产品/设计决策 |

## 9. 提交说明

- 本地提交到 `feat/mvp`，未 push、未打包。
- 本地提交到 `feat/mvp`，未 push、未打包。
- v2 + 紧凑反馈改动文件：`crates/app/src/view.rs`（动作栏/菜单/搜索/格式/设置滚动/紧凑笔记页/焦点修复）、`crates/app/src/report.rs`（动作栏/搜索/格式/最小化报告字段）、`crates/app/src/platform/linux.rs`（最小化后 IPC 唤醒 map_window）、`crates/core/src/db.rs`（Note.updated_at）、`crates/app/src/images.rs`（测试字面量）、`crates/core/locales/{zh-CN,en}.json`（85 个新 key）、`crates/app/assets/icons/*.svg`（27 个 Lucide 图标）、`scripts/verify-{linux,mvp-linux,ui-audit-linux}.sh`（回归校准与 v2 断言）、`docs/UI-GAP-REPORT.md`、`docs/evidence/ui-audit/final/`（含 `v2-compact/` 前后对照）。
- 最终验证：`cargo test --workspace`（core 28 + app 34 passed）、`verify-linux` 21/21、`verify-mvp` 41/41、`verify-ui-audit` 93/93、fallback UI `cargo check` 通过、Windows 交叉 `cargo check` 通过。
