# UI v3 对齐关闭表（P0）

> 日期：2026-12-18（Asia/Shanghai）
> 基线：`docs/UI-V3-GAP.md`（8818d21 vs v3 原型）
> 验收标准：v3 原型（`/tmp/v3proto/tips-prototype.html`，未修改）380×680、light、zh、DPR=1
> 实现：`feat/mvp` 工作树（本轮提交）
> 证据目录：`docs/evidence/ui-audit/v3-final/`（`compare-<page>.png` = v3 | before(8818d21) | after；`sbs-<page>.png` = v3 | after；`metrics.json` 为像素锚点量测）

## 1. 验收方式

- 四页各自在 380×680 视口截取：v3 原型用无头 Chrome CDP 强制 380×680；实现用 Linux Xvnc `:99` + `--main-bounds 100,100,422,722`（Linux `WindowBorder` 每侧 21px 阴影内边距，裁剪 `121,121,380,680` 得到 380×680 内容区）。
- 页面数据用 `/tmp/tips-v3verify/seed.py` 从原型 zh 种子恢复（笔记 3、待办 7 含 1 条已完成、主题浅色、语言中文、快捷键 `Ctrl+Shift+Space` 与 v3 种子一致）。原型图片为 base64 data URI，验证数据转为 `data/images/*.png` 并用相对路径引用，以便实现端附件缩略图可加载（这是数据差异，不是布局差异）。
- 以像素行/列与实色块边界量测 + 并排截图人工复核，不以单测/自测通过代替视觉验收。
- 单测：`cargo test -p tips-core` 31 passed；`cargo test -p tips-app` 36 passed（含迁移/回滚/备份 schema v4 更新）。

## 2. 逐页结果（380×680，间距/文字墨水边界相对 v3 最大偏差）

| 页面 | 最大偏差 | 颜色 / 层级 | 证据 | 结论 |
|---|---|---|---|---|
| 笔记页 | 文字锚点 0～-1px；卡片底边累计 ≤1px | 底色/表面/赤陶/sage 渐变/暖阴影/衬线标题/虚线 footer 与 v3 一致 | `v3-final/compare-notes.png`、`sbs-notes.png`、`metrics.json` → notes | 达标 |
| 编辑页（独立页） | 标题/正文 0～1px，工具条字形 2px，meta 1px | 46 子页头/标签/自动保存/24.5 衬线标题/40 工具条/无框正文/附件托盘/等宽 footnote 一致 | `v3-final/compare-editor.png`、`sbs-editor.png` | 达标（见 §4 数据差异） |
| 待办页 | 今日组 0～1px，明天/稍后组累计 +2px；进度标题 +1px，操作按钮位置 0px | 进度卡 356×60/r15/环 38、虚线快速添加 356×44/r14、今天/明天/稍后分组、到期/优先级/来源 chips、列表 r16/p4、30×30 操作按钮均与 v3 DOM/截图一致 | `v3-final/compare-todos.png`、`sbs-todos.png`、`metrics.json` → todos | 达标（最大 +2px，在 ≤2px 边界内） |
| 设置页（首屏 380×680） | 分组标签/行文字 0～2px；主题卡 1px；滑杆 0～1px；快捷键行文字 +1px；版本胶囊 1px | 46 子页头+版本胶囊、分组小标题+accent 点、28 图标、主题卡 113.3×85.5/r13/选中环+勾选徽章、分段控件、字号/透明度滑杆+34px 等宽数值、38×22 开关、虚线字体预览、快捷键 kbd+30px 修改按钮 | `v3-final/compare-settings.png`、`sbs-settings.png`、`metrics.json` → settings | 首屏达标；折叠下内容见 §4 |

`metrics.json` 关键锚点（v3 → 实现，dy 为文字首行差）：

- 笔记：主标题 83→83；卡片 1 标题 162→162、摘要 185→185 / 201→201；卡片 2 272→272；卡片 3 382→381；tab 53→53。
- 待办：主标题 83→83；进度标题 132→133；快速添加占位 205→204；今天组标签 249→249；首行标题 286→287；操作图标行 293→293；明天/稍后组标题 536→538 / 629→631。
- 编辑：子页头标题 60→60；标题 121→121；meta 164→165；正文 246→246、294→294、317→318、341→342；工具条字形 201→203。
- 设置：版本胶囊 [315,53,364,79]→[315,52,365,80]；主题卡填充 [13,113,124,197]→[13,113,124,196]；字号滑杆强调色 [209,411,243,427]→[209,410,243,426]；分组标签 93/216/314/593→93/215/313/593。

## 3. P0 逐项关闭表

| ID | 项目 | 状态 | 实现与证据 |
|---|---|---|---|
| P0-1 | 主题色/字体/圆角/阴影/行高 token | 关闭 | `crates/app/src/v3.rs` 完整 light/dark 调色板（`#F4EFE5`/`#FFFCF7`/`#24211C`/`#C44A25`/`#F6DDD1` 等）、圆角 13/16/12/9/10/11/14/15/999、暖阴影（GPUI `blur_radius`=σ，已按 CSS blur/2 修正）、`ui_font/serif_font/brand_font/mono_font`；`view.rs` 全量改用 px 行高（修复 `rems(1.3)`=20.8px 问题）；`apply_component_theme` 覆盖 gpui-component Theme 并同步 dark |
| P0-2 | 顶栏 | 关闭 | 42px、padding 0 8 0 10；23×23 r7 accent 品牌块+白色 mark、`tips` 斜体 19；动作按钮 30×30 r9 gap2；置顶激活 accent-soft/accent-strong；更多 surface-2；移除顶栏语言按钮；pinned 顶部 46×3 赤陶条 |
| P0-3 | Tab 栏 | 关闭 | 仅 笔记/待办 两个 tab；轨道 x12 h34 r11 surface-2/line/p2/gap2；tab h28 r8 11.5/17.25 650、图标 13；计数徽章 h15 minw16 r5 等宽 8.5（激活 accent-soft/strong，非激活 surface-3/ink-3）；待办计数按未完成（与 v3 6 一致） |
| P0-4 | 笔记页头与搜索 | 关闭 | main-head h40、22px/24.2 衬线 600；搜索框 356×34 r10、图标 14、输入 12px；动作栏 30×30 r9 gap2；无标题旁条数 |
| P0-5 | 笔记卡片 | 关闭 | 卡片 r13 p10（pb9 抵消 GPUI 行高取整累计）、暖线+双层暖阴影；标题 14.5/18.27（sage 15/19.2）衬线 600；摘要 11/15.62 clamp2；sage 渐变+引号水印；缩略图 56×44 r8；虚线 footer+标签胶囊 h18/9.5/圆点+时间 10/15+计数 |
| P0-6 | 独立编辑器页 | 关闭 | 新状态 `editor_open` 与返回逻辑；46 子页头（返回 30、标题 12/18 650、动作 30×30、编辑激活 accent-soft）；标签胶囊可切换；自动保存状态；标题 24.5/32.34 衬线；meta 10.5；40px 工具条 r12；无框正文 13/23.92 自动增长（`auto_grow(1,400)`）；附件托盘 58×43 r8+移除钮；footnote 9.5 等宽；预览态无框阅读 |
| P0-7 | 待办页 | 关闭 | 进度卡 356×60 r15 p10 12 10 11 gap11、38px 环+12.5 衬线数字、标题“今日完成 <b>1</b> / 5”、副标题“还剩 4 件”、右侧 25px 胶囊；快速添加 356×44 r14 1.5 虚线、左 24×24 r8 accent-soft 加号、右 30×30 r9 发送；今天/明天/稍后分组头 h21.8+横线+等宽计数；列表 r16 p4、行 min48、20px 圆复选框、13/19.76 标题、到期/优先级/来源 chips h19 r6 10/10 600；行操作 30×30 r9 gap1（按 v3 380 DOM 实测为 30×30，UI-V3-GAP 表中“24×24”为误读）；进度只统计今天组 |
| P0-8 | 设置页 | 关闭（首屏；折叠下说明见 §4） | 46 子页头+返回+动作+`v0.1` 胶囊 41×22 r999 等宽 9.5；分组小标题 h15 mx3 mb7 10/15 700+4px 赤陶点；设置卡 r16 py2 px12；行 py11 gap9、28×28 r9 图标块（sage 变体透明边）；3 张主题预览卡 113.3×85.5 r13、选中 accent 边+3px accent-soft 外环+17px 勾选徽章；语言 seg 78×31、字体 seg 116×31、滑杆 104×20+34px 数值、预览 330×63.4 虚线；kbd h22 r6 等宽 9.5+30px 修改按钮；开关 38×22 滑块 16（on left18/off2）；数据区 sage 图标 28×28 + 29px 动作按钮；虚线字体预览 |
| P0-9 | 动作栏/菜单视觉 | 关闭（四页内） | `render_action_bar` 按 ctx 采用 30/30/29/30 按钮与 r9/r8，Header/Subhead/Main/Format/Todo 统一 accent-soft 激活、surface-2 more、Format more 虚线；菜单/对话框/快速记录复用 v3 token。菜单与浮层未单独做 380 逐屏截图验收（本轮验收对象为四页） |

## 4. 未纳入对齐 / 无法实现项（证据与替代方案）

1. **字体打包与跨平台字体差异（不打包字体文件）**
   - 证据：本机 `fc-match P052` 命中 URW P052，`Inter` 与 `JetBrains Mono` 未安装（`fc-match` 分别回退到 `Noto Sans CJK SC` / `DejaVu Sans Mono`）。Chrome 原型对西文用 P052、中文逐字回退 Noto Serif CJK；GPUI `font_family` 只接受单一族名，Linux 实现衬线用 `Noto Serif CJK SC`（中文轮廓一致，西文基线由标题/卡片标题 `top(-3~-5px)` 补偿到 ≤1px），品牌 `tips` 用 P052 italic 与原型一致。
   - Windows：实现按平台给 `Segoe UI` / `Palatino Linotype`（衬线，缺失时由系统回退）/ `Palatino Linotype`（品牌）/ `Cascadia Mono`（等宽）。这些字体随 Windows/Office 安装情况不同，可能不产生完全相同的字形宽度；未在真机验证。
   - 替代方案：后续可在 `assets/fonts/` 打包 OFL 授权的 Noto Serif SC/Noto Sans SC/Inter/JetBrains Mono 并通过 GPUI 字体加载 API 注册，实现跨平台一致；本轮未打包以避免引入未获授权字体及增大安装包。
2. **渲染器平台差异**
   - GPUI 的 `BoxShadow::blur_radius` 是高斯 σ，而 CSS `box-shadow` blur 是 2σ：已在 `v3::sh()` 中统一除以 2；`spread` 负值/模糊尾部与 Skia/CSS 仍非逐像素相同（卡片阴影在 1px 级别）。
   - Linux `WindowBorder` 有每侧 21px 阴影内边距，截图按 422×722 外框换算内容区 380×680；Windows `SHADOW_SIZE=0`，380 窗口即 380 内容区，已按同一内容区口径实现（不涉及 CSS 改动）。
   - 字形反锯齿（DirectWrite/Skia）与 Chrome 不同，文字墨迹边界允许 ≤2px（实测均 ≤2px）。
3. **验证数据/功能差异（非视觉结构）**
   - 编辑器正文中图片：原型用超长 base64 data URI 原样显示在 textarea，验证数据用 `images/arch.png` 相对路径以便附件托盘缩略图加载；两处首行/换行位置一致，托盘相对正文位置一致（`attach-tray` mt13/pt10 虚线，thumb 58×43 r8）。
   - 设置页折叠下方：保留应用既有真实功能（`开机自动启动`、`备份计划：启动时备份/每日备份`、`从备份恢复/立即备份/导出笔记`），视觉全部采用 v3 分组/行图标/说明/开关/按钮体系；原型中的 `清空数据`、`恢复演示数据` 属原型演示动作，未在真实产品中新增/删除。对比 380×680 首屏与 v3 一致，滚动后因保留上述真实行而高度不同（已截 `docs/evidence/ui-audit/...` 及共享目录滚动对比说明）。
   - 快捷键默认值：产品既有默认 `Ctrl+Alt+Space`（文档/热键测试依赖）未改；截图种子设为 v3 的 `Ctrl+Shift+Space` 以做同数据像素对比。3 个键帽组件、位置、间距、按钮尺寸与 v3 一致（`Alt` 宽度小于 `Shift` 属数据宽度差异）。
4. **未修改原型**：v3 原型仅复制到 `/tmp/v3proto/` 做只读度量/截图，共享目录中的原型未改动。

## 5. Windows 包

见 `/trae/shared/agv2_ff277019355c7780b9403cf8dd2573e57934abbd/tips-current/BUILD-INFO.txt`（新 zip 大小、SHA-256、构建命令、fxc 原始错误保留位置、未在 Windows 真机验证声明）。

## 6. 独立复核 P1 修复（2026-12-19，在拖拽 P0 之后完成）

| 复核项 | 状态 | 根因 / 修复 | 复验证据 |
|---|---|---|---|
| 笔记卡片 3 缺少 56×44 r8 缩略图、正文通栏 | 关闭 | 验证数据中只有第 1 张 base64 SVG 被转成 `images/arch.png`，第 3 张仍是 data URI（应用只解析本地相对/绝对路径图片）；重建 seed 把两张 SVG 都落成 `data/images/{arch,sage}.png`（rsvg-convert 640×440）并在正文改写为 `images/arch.png` / `images/sage.png`；实现端卡片 3 走缩略图列，文本列 270px，缩略图 56×44 r8 | `v3-final/after-380-notes.png`、`compare-notes.png`（卡片 1/3 缩略图均已加载） |
| 三张卡片摘要保留 Markdown 标记、无省略号 | 关闭 | `v3::strip_markdown` 按原型 `stripMarkdown` 逐条移植：图片→空格、代码围栏→空格、链接仅留文字、行首 `#`/`>`/无序列表（含任务框）/有序列表标记剥离、`* _ ~ \`` 移除、空白折叠；卡片用 `window.text_system().shape_text` 按实际文本列宽（有缩略图 270px / 无 334px）二分裁剪到 ≤2 行并追加 `…`（GPUI `line_clamp` 本身不产生省略号，保留其作为兜底） | `metrics.json` notes：卡片 1/2 末行均以 `…` 结束；卡片 3 全文 47 字恰好 2 行、句号结尾；文字行锚点 dy 0～-1px |
| 设置页字体预览字重 400、实时预览未按首行 baseline | 关闭 | 按原型 `.ext-font-preview b { color: var(--ink); font-weight: 600 }` 将预览正文改为 `ink` + 600；GPUI `items_baseline` 对齐到最后一行基线，改为 `items_start` + 标签 `mt(7px)` 对齐首行基线（标签行高 8.5×1.55） | `compare-settings.png`、`metrics.json` settings：正文行 520–532 / 541–554，标签 524–531 与 v3 完全一致（dy=0） |
| 待办行操作按钮可见性统一 | 关闭（口径：常显） | 采用“常显”口径：今日/明天/稍后/已完成所有行统一显示 30×30 r9 操作按钮（与 v3 在无 hover/触控回退 `@media (hover:none)` 下的 380 截图一致，且触控/键盘可发现）；不做逐行 hover-only 差异 | `compare-todos.png`；全分组每行均显示 |
| 编辑页补同数据截图覆盖托盘/footnote | 关闭 | 与笔记 3 同源数据：正文含 `![](images/arch.png)` 相对路径、托盘缩略图已加载（含移除钮）、脚注 `MARKDOWN · 本地自动保存` 均在 380×680 内可见 | `v3-final/after-380-editor.png`（正文 5 行 + 托盘 + footnote 完整入镜） |

复跑 380×680 对照（v3 | before 8818d21 | after 当前）：`compare-*.png` 全部更新；`metrics.json` 重新生成：notes/editor/settings 最大 dy ≤1px，todos 最大 dy = 2px（明天/稍后组累计）；无新增 >2px 偏差。原型未改动。

## 7. Windows 拖拽 P0 修复（2026-12-19）

### 7.1 调用链（修复前）
- `crates/app/src/view.rs`: `render_header` 中 `#titlebar-drag`（`.flex_1` 的左侧品牌区）绑定 `.on_mouse_down(MouseButton::Left, ...)` → `AppView::begin_window_drag` → `window.start_window_move()`（GPUI `Window::start_window_move`，`gpui-0.3.0/src/window.rs:3696`）。
- `gpui-0.3.0/src/platform.rs:1472`: `PlatformWindow::start_window_move(&self) {}` 默认为空实现；仅 `gpui_platform_linux`（X11 `linux/x11/window.rs:1862`、Wayland `linux/wayland/window.rs:2142`）和 `gpui_platform_macos`（`window.rs:2460`）覆写；`gpui_platform_windows-0.3.0` 无任何 `start_window_move` 实现（grep 0 处）→ **Windows 上是 no-op**，即用户反馈“无法拖动”的根因。

### 7.2 修复（修复后）
- 新增 `crates/app/src/platform/mod.rs:117 start_window_drag(window)`：Linux/macOS 仍调用 `window.start_window_move()`（行为不变）；Windows 调 `platform/windows.rs:132 start_window_drag`。
- Windows 路径：`GetCursorPos` 取物理屏幕像素坐标 → `ReleaseCapture()` → `SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, MAKELPARAM(x, y))`，进入 `DefWindowProcW` 的系统移动循环（自带 Snap、多显示器与 DPI 切换）。`WM_NCLBUTTONDOWN` 的 lParam 本身就是物理屏幕坐标，`GetCursorPos` 同坐标系，因此不需要逻辑→物理 DPI 换算；坐标打包由 `platform::nc_lparam` 处理并单测（含负坐标多屏）。
- 按钮排除：`#titlebar-drag` 仅包含品牌 mark/`tips` 与空白区（`flex_1`）；pin/settings/more 及子页返回/动作按钮均在兄弟 `action_bar` 中，不在拖拽区命中范围内，不会触发拖动。
- `begin_window_drag` 捕获平台错误写入 `report.errors` 与日志；若 `GetCursorPos` 失败会明确记录，不会静默。
- 交叉编译产物证据：`llvm-objdump -p target/x86_64-pc-windows-msvc/release/tips-app.exe` 的 `user32.dll` 导入表包含 `GetCursorPos`、`ReleaseCapture`、`SendMessageW`。
- Linux 回归：Xvfb 下鼠标按下标题栏触发 `begin_window_drag`（日志 `window drag started`，与修复前相同调用 `start_window_move()`），按钮/页面点击流程正常。

### 7.3 Windows 真机验证清单（Linux 无法验证的明确标“缺条件/待真机”）

| # | 验证项 | Linux 本机可验证性 | Windows 状态 |
|---|---|---|---|
| 1 | 标题栏空白处左键拖动 | 无法验证 Win32 路径（Xvfb 只走 X11 `start_window_move`，修复前已验证有效） | **缺条件，待用户真机复验** |
| 2 | pin / 设置 / 更多按钮不触发拖动，点击功能正常 | 仅可验证区域布局不相交；点击设置/返回流程已回归 | **缺条件，待用户真机复验** |
| 3 | 最大化/还原后仍可拖动 | 不可验证 | **缺条件，待用户真机复验** |
| 4 | DPI 125% / 150% 与跨屏拖动 | 不可验证（代码使用物理像素 `GetCursorPos`） | **缺条件，待用户真机复验** |
| 5 | 8 向缩放（边缘/角） | 不可验证（沿用既有 GPUI 缩放路径，本轮未改） | **缺条件，待用户真机复验** |
| 6 | 边缘吸附（Snap） | 不可验证（系统 move loop 行为） | **缺条件，待用户真机复验** |
| 7 | 标题栏双击最大化 | 不可验证；当前 `on_mouse_down` 走 `WM_NCLBUTTONDOWN`，未额外实现双击 | 若产品要求双击最大化，需真机确认或后续改用 `WM_NCHITTEST`/`WindowControlArea::Drag` 方案 |
| 8 | 无边框/透明窗口与置顶下拖动 | 不可验证（Win32 客户区捕获释放逻辑） | **缺条件，待用户真机复验** |

> 说明：以上 Windows 项不得标“通过”；本轮只完成代码、交叉编译、导入表静态证据与 Linux 非回归检查。

## 8. P2 未关闭项（按要求列入关闭表，本轮不改）

| ID | 项目 | 状态 | 说明 / 后续 |
|---|---|---|---|
| P2-1 | 柔光 / 颗粒 | 未关闭 | 原型背景有轻微径向柔光与颗粒纹理；当前为纯底色 `#F4EFE5`（色差 ≤2，但纹理缺失） |
| P2-2 | sage 高光 | 未关闭 | 当前 sage 卡已有 145° 渐变与引号水印，缺少原型顶部高光层 |
| P2-3 | new-note 投影 | 未关闭 | 主体动作按钮投影未完全按原型叠层 |
| P2-4 | 主题卡斜分割 | 未关闭 | 原型主题预览卡的斜向分割/高光细节未逐像素复刻 |
| P2-5 | 字距（letter-spacing） | 未关闭 | CSS 字距未在 GPUI 逐元素复刻，当前依赖字体默认字距 |
| P2-6 | 托盘 8px | 未关闭 | 附件托盘局部 8px 间距/圆角细节待收口（当前 13/10、58×43 r8 主体一致） |
