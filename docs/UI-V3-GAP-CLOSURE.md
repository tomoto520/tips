# UI v3 对齐关闭表（P0）

> 日期：2026-12-19（Asia/Shanghai；P0/P1/P2 修复与证据更新；含设计侧复核后 P2-4 返修与 P2-8 meta 间距修正）
> 基线：`docs/UI-V3-GAP.md`（8818d21 vs v3 原型）
> 验收标准：v3 原型（`/tmp/v3proto/tips-prototype.html`，未修改）380×680、light、zh、DPR=1
> 实现：`feat/mvp` 工作树（本轮提交）
> 证据目录：`docs/evidence/ui-audit/v3-final/`（`compare-<page>.png` = v3 | before(8818d21) | after；`sbs-<page>.png` = v3 | after；`metrics.json` 为像素锚点量测）

## 1. 验收方式

- 四页各自在 380×680 视口截取：v3 原型用无头 Chrome CDP（`Emulation.setDeviceMetricsOverride` 380×680、DPR=1）截图；实现用 Linux Xvfb `:98` + `--main-bounds 100,100,380,680`（无 WM 下窗口即 380×680，内容图标定 `100,100,380,680`；历史轮次在 Xvnc `:99` 下 `422×722`/裁剪 `121,121`，内容区同为 380×680）。
- 固定时钟：seed 以 `2026-12-19T09:30:00+08:00`（epoch ms `1797643800000`）为唯一 `now`；实现截图时用 `faketime '2026-12-19 09:30:00'`（`TZ=Asia/Shanghai`）启动，原型截图用 CDP `Page.addScriptToEvaluateOnNewDocument` 固定 `Date.now()/new Date()` 为同一时刻，避免“54 分钟前”随等待漂成“1 小时前”。
- v3 原型共享目录文件保持只读未修改；本轮复制到 `/tmp/v3proto/` 仅做两处**验证辅助**改动：(a) 隐藏原型调试条；(b) `sanitizeUrl` 放行相对路径 `images/`，使 v3 编辑页托盘能加载与实现相同的 `images/arch.png`/`images/sage.png` 缩略图（正文仍是短相对路径，托盘/footnote 可同屏对比）。未改动任何 CSS/布局/原型源文件。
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

## 5. Windows 包（P2-8 返修后重新构建，未在真机验证）

- 工作区：`/workspace/tips-xlasy090/dist/tips-windows-x86_64.zip`
- 共享目录：`/trae/shared/agv2_ff277019355c7780b9403cf8dd2573e57934abbd/tips-current/tips-windows-x86_64.zip`
- 大小：11,781,669 bytes（11.78 MB）；SHA-256：`46aa3b213463f379e682377a32ba9d6c7ca8f908db8ceddebad09f96e625abb7`
- exe：`target/x86_64-pc-windows-msvc/release/tips-app.exe`，33,420,800 bytes；SHA-256：`88b8949fb61e5a7e1b2265e924ee34680841a882d93ae69dc006bcd0d427c0a8`
- zip 内容（与 `.github/workflows/release.yml` windows job 一致）：`tips-windows-x86_64/{tips-app.exe,README.md,tips.ico,tips.png,UNVERIFIED-WINDOWS.txt}`
- 构建命令（Linux 交叉，xwin）：先以 vkd3d 2.2（源码构建）`vkd3d-compiler -x hlsl -b dxbc-tpf -p vs_4_1|ps_4_1 -e <module>_vertex|fragment` 编译 `gpui_renderer_d3d11-0.3.0/src/shaders.hlsl` 的 8 模块×2 阶段=16 个 `.cso` 到 `/tmp/gpui-shaders`，再执行
  `PATH=/usr/lib/llvm-19/bin:$PATH GPUI_SHADERS_DIR=/tmp/gpui-shaders XWIN_ACCEPT_LICENSE=1 cargo xwin build --release -p tips-app --target x86_64-pc-windows-msvc`
- 静态证据：`llvm-objdump -p` 显示 PE32+ x86-64 GUI，`user32.dll` 导入 `GetCursorPos`、`ReleaseCapture`、`SendMessageW`（拖拽 P0 代码仍链接）。
- 完整构建日志/命令：共享目录 `build-info/windows-p28-build.log`（此前 `windows-p24-build.log`/`windows-p2-build.log` 保留）、`BUILD-INFO.txt`；此前 fxc 原始阻塞证据保留在 `docs/evidence/release/windows-release-build-error.log` 与 `build-info/`。
- **Windows 真机拖拽/交互仍未验证，不标通过（见 §7.3，待用户真机复验）。**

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

## 8. P2 实际修复关闭（2026-12-19）

> 本轮不再只列关闭表：P2 全部按原型 CSS/计算样式落代码，重跑 380×680 四页对照（`v3-380-*` 与 `after-380-*` 同数据、同视口，`compare-*`/`sbs-*` 全部重建，`metrics.json` 新增 `p2_closure` 量测）。

| ID | 项目 | 状态 | 根因 / 实现 | 复验证据（`docs/evidence/ui-audit/v3-final/` + `metrics.json`） |
|---|---|---|---|---|
| P2-1 | 全局柔光 / 颗粒 | 关闭 | `render_component` 根容器先叠 `assets/ui/glow-light.png` / `glow-dark.png`（由原型两个 `radial-gradient(120% 62% at 0% 0% / 96% 54% at 100% 100%)` 归一化椭圆生成，`object_fit(Fill)` 随窗口自适应），再在内容之上叠 6×6 平铺 `grain-{light,dark}.png`（原型 `--noise` 180 SVG 经无头 Chrome 按 `background-size:170px` 渲染取真实 170×170 tile；light 按 multiply 0.045 等效为黑色 alpha 叠加，dark 按 soft-light 0.055 近似；根 `overflow_hidden` 裁剪）。已实测平铺层不拦截按钮/卡片点击（四页导航与卡片点击正常） | `metrics.json → p2_closure`：笔记/设置四角与中部底色采样 ΔRGB ≤2；空白区颗粒 R 通道 std：v3 `2.072` / 实现 `2.043` |
| P2-2 | sage 卡右上暖光 | 关闭 | 卡片加 `assets/ui/sage-{light,dark}.png` 绝对铺满（`radial-gradient(110% 130% at 100% 0%, rgba(230,219,180,.55) 0%, transparent 56%)`；dark `rgba(206,168,96,.10)`），置于引号水印与文字之前、受卡片圆角裁剪；同时修正 light 边框色为原型 `rgba(78,98,72,.18)`（原误写 `0x4E62722E`） | `metrics.json → sage_card_samples`：卡片内 8 个非文字背景点 ΔRGB 最大 `2`；`compare-notes.png` 卡片 2 |
| P2-3 | new-note 按钮赤陶投影 | 关闭 | 按原型计算样式（rest 背景透明、`ink-2` 图标、`border-radius 9px`、三层阴影 `0 1px 2px rgba(110,40,18,.28), 0 6px 14px -6px rgba(150,55,25,.5), inset 0 1px 0 rgba(255,255,255,.18)`）：`is_new_note` 应用 `shadow_brand()`；GPUI 不裁剪元素内部阴影，补 `bg(v3::bg())` 避免投影透过透明中心；hover 与其余按钮统一 `surface-2/ink` | `metrics.json → new_note_button`：按钮区域平均绝对差 `2.723`（v3/实现中心底色 243,237,228 / 243,238,228）；`compare-notes.png` 右上 |
| P2-4 | 主题卡 3 斜分割 | 关闭（设计复核返修后见 §8.1） | 系统主题预览背景按 CSS 135° 渐变、bar/body 渐变与 2 点+pill 对齐；**设计复核发现 GPUI 按归一化坐标缩放渐变方向导致 101×54 预览的 135° 实际渲染成 ~62°**，已改为 `v3::gpui_css_gradient_angle(css_deg, w, h)` 按宽高比反解角度并补 1px 边线采样，详见 §8.1 | `metrics.json → theme_system_preview`：返修后斜率 `angle_deg=45.0°`、`slope_dx_dy=-1.0`、逐行首暗 x 与 v3 差全为 0、四边暗线 run 与 v3 完全一致；详情 §8.1 |
| P2-5 | 分组小标题 `letter-spacing: 1.3px` | 关闭 | GPUI 0.3.0 无 tracking API：新增 `spaced_text`/`spaced_text_ex`（逐字 flex + `gap(px(spacing))`，空格可指定宽度）。设置 `.set-label` 10px/700/uppercase + 1.3px；同步待办 `.todo-group__label` 10.5px/uppercase + 1.155px（`.11em`） | `metrics.json → letter_spacing.settings_set_label1_ink_bbox`：v3 与实现均为 `[15,93,45,103]`；待办首个分组标签区域墨水行均为 `[90,104],[131,139]` |
| P2-6 | 编辑页托盘 8px 偏移 | 关闭 | 根因：gpui-component `Textarea` 默认 `Size::Medium` 给多行编辑器加 8px 上下内边距，旧负 margin 只抵消顶部，导致正文容器高 +8px，托盘虚线/缩略图/footnote 整体下移 8px。改为 `with_size(Size::XSmall)`（上下 padding 0、左右 4px）+ `w(364)/ml(-4)` 使文本列宽恢复原型 356px；正文 wrapper `mt(-1)` 校首行基线，托盘 `mt(13)` 保持原型间距 | `metrics.json → editor_tray`：虚线顶 y v3/实现均 `540`；缩略图含阴影 bbox 均 `[80,546,145,597]`；footnote y 均 `[614,624]`；正文首两行 `246-258 / 294-306` 完全一致，后续行 dy ≤1px |
| P2-7 | footnote / 托盘字距 | 关闭 | footnote 9.5px/600/uppercase + `.1em` → `gap 0.95px`；托盘 label 10px/700/uppercase + `.08em` → `gap 0.8px`，空格按原型 DOM Range 实测 2.27px（`spaced_text_ex`）。同时收口托盘细节：remove 按钮 `1.5px` 边、8px 图标、`0 1px 3px rgba(0,0,0,.24)`、hover danger；缩略图阴影 `0 2px 5px rgba(40,28,14,.16)` | `metrics.json → letter_spacing`：footnote 墨水 bbox v3 `[118,614,260,624]` / 实现 `[119,614,260,624]`；托盘标签字符列 v3 `[13-22][28-37][39-47][56-58][67-71]` / 实现 `[13-22][28-37][39-47][56-58][67-72]` |
| P2-8 | 编辑页 meta 第二分隔点间距 | 关闭（1px 亚像素残差已记录，不阻断） | `.editor-meta` 原实现把三段拼成单字符串用空格隔开，第二个 `·` 两侧只有普通空格；改为按原型拆成 lead / `·` / words 三个 flex 子节点并 `gap: 5px`（详见 §8.2） | `metrics.json → p2_closure.editor_meta`：第二分隔点左右间距 11/10px（v3 11/11px，修复前 8/7px）；“84” 起始 x=138 与 v3 一致（修复前 132，左移 6px）；残差 1px 记录见 §8.2 |

### 8.1 设计侧复核后 P2-4 返修（2026-12-19）

**根因**：GPUI 0.3.0 `linear_gradient` 着色器会把方向向量的短边分量乘以 `short/long`（如 101×54 盒子中 `direction.y *= h/w`），CSS `135deg` 在宽盒上被压成 `~62°` 斜分割；原型 `linear-gradient(135deg, ... 49.5%, ... 50.5%)` 在像素空间是严格 45°。另原型 `.theme-preview` 的 `background-origin: padding-box` + 默认 `repeat` 会让 1px 边框圈采样到重复渐变的反向边（顶边=底行、左边=右列、底边=顶行、右边=左列），形成原型特有的左/顶 1px 深色边线。

**代码修正**：
- 新增 `v3::gpui_css_gradient_angle(css_deg, width, height)`（`crates/app/src/v3.rs`，含单测）：按 `width/height` 对 GPUI 方向缩放求逆，换算后 101.33×54 系统预览的 CSS 135° 对应 GPUI 约 `151.72°`，渲染像素方向恢复 45°。
- 系统主题预览改为按原型 padding-box 渐变 + 圆角内容层 + 1px 边线采样层（左/顶/底/右的亮暗分段与原型一致），并保留外层 10% 暗色边框叠加；其余主题卡保持原结构。
- 回归单测同步加入角度换算（方盒、宽盒、高盒）与字数口径断言。

**修复前后量测（`metrics.json → p2_closure.theme_system_preview`）**：

| 指标 | v3 原型 | 修复前 after | 修复后 after |
|---|---|---|---|
| body 斜分割角度 | `45.00°` | `61.95°` | `45.00°` |
| 斜率 `dx/dy` | `-1.0000` | `-0.5327` | `-1.0000` |
| 底部边界 y168 首暗 x | `288` | `299`（差 11px） | `288`（差 0） |
| 逐行首暗 x 最大差（27 条干净行） | — | `12px` | `0px`（全部 0） |
| 顶边 y118 暗线 x run | `[286,353]` | `[326,354]` | `[286,353]` |
| 左边 x261 暗线 y run | `[125,163]` | 无 | `[125,163]` |
| 底边 y171 暗线 x run | `[337,353]` | `[297,354]` | `[337,353]` |
| 右边 x361 暗线 y run | 无 | `[125,164]` | 无 |
| 主题卡 3 区域平均绝对差 | — | `7.48` | `3.22` |

**同步修正的验证口径**：
- **固定 seed `now`**：seed 使用固定 `2026-12-19T09:30:00+08:00`；实现用 `TZ=Asia/Shanghai faketime '2026-12-19 09:30:00'` 启动，原型用 CDP 注入冻结 `Date.now()/new Date()`。修复前 v3 显示“54 分钟前”、after 漂成“1 小时前”；修复后两页均为 `最近编辑 · 54 分钟前 · 84 字` / 卡片时间一致。
- **统一字数口径**：`v3::word_count` 完整移植原型 `wordCount`：`stripMarkdown` → 删除 `assets/\S+` → 统计 CJK `U+3400..U+9FFF` 每字 + 拉丁 `[A-Za-z0-9]+(?:['’-][A-Za-z0-9]+)*` 词；标点、Markdown 标记、图片路径不计。编辑页字数从 `116` 修正为 `84`，与原型一致；新增多组单测。
- **逐行斜率门禁**：新增可执行门禁 [scripts/check-v3-evidence.py](../scripts/check-v3-evidence.py)（直接重算 v3/after 截图逐行首暗 x 与四边暗线，并校验字数/固定时钟；当前 `RESULT PASS (0 failures)`）；`metrics.json` 新增 `theme_system_preview.per_row_first_dark_x`（27 条避开正文线的干净行 y 列表、v3/after 首暗 x、逐行 dx）、`slope_dx_dy`、`angle_deg`、`bottom_boundary_y168`、`edge_dark_runs`、`gate`：要求 `|angle-45°|≤1°`、`slope dx/dy ∈ [-1.10,-0.90]`、逐行 `|dx|≤2px`、四边暗线 run 完全一致；当前 `status=pass`（实测全部 0px）。

### 8.2 设计复验新增 P2：编辑页 meta 第二分隔点间距（2026-12-19）

**根因**：原型 `.editor-meta { display:flex; align-items:center; gap:5px }` 由 `<span id="editorDate">`（`最近编辑 · 54 分钟前`）、`<span aria-hidden="true">·</span>`、`<span id="wordCount">84 字</span>` 三个 flex 子项组成。实现此前把三段拼成 `"{meta} · {words_text}"` 单字符串，第二个 `·` 两侧只有字体空格（约 3px），导致 “84 字” 整体左移 6px。

**修复**：`render_note_editor` 将 meta 拆为 `meta_lead`（`editor.meta`）/ `"·"` / `words_text` 三个子节点，`meta_row` 使用 `.flex().items_center().gap(px(5.0))`（文案、字数口径不变）。

**量测（`metrics.json → p2_closure.editor_meta`；meta 行 y160–176，luma 阈值 200）**：

| 指标 | v3 原型 | 修复前 after | 修复后 after |
|---|---|---|---|
| 第二分隔点墨迹列 | `[126,127]` | `[123,125]` | `[126,128]` |
| 分隔点左侧间距 | `11px` | `8px` | `11px` |
| 分隔点右侧间距 | `11px` | `7px`（用户侧量测 8px） | `10px` |
| “84” 起始 x | `138` | `132`（左移 6px） | `138`（回正 0px） |
| “84 字” 右端 x | `160` | `155` | `161` |
| meta 区域平均绝对差（x10–180,y155–180） | — | `11.72` | `11.11` |

**1px 亚像素残差（记录，不阻断）**：分隔点墨迹宽 after 3px vs v3 2px → 右侧间距 10px vs 11px；“84” 末列 / “字” 末列各宽 1px（149 vs 148、161 vs 160），属字体 hinting/亚像素抗锯齿差异；编辑页其余锚点（工具栏、正文、托盘、footnote）不变，notes/todos/settings 截图与修复前逐像素一致。

**复跑结论（实现方自检，不替代设计复核）**：四页 380×680 对照重跑完成；`metrics.json` 中 notes/editor/settings 文字与元素锚点最大 dy ≤1px（editor 工具条字形 2px，与 P0 一致），todos 最大 dy 2px（明天/稍后组累计，与 P0 一致）；P2-1~P2-7 均有像素/采样量测与并排图证据。**待设计侧独立复核确认后，才可把 P2 视为验收通过。**

## 9. 原型-实现防返工：自动截图对比方案（待接入 CI，先定口径）

1. **固定输入**：视口 380×680、DPR=1、light、zh-CN、`Ctrl+Shift+Space`；固定时钟 `2026-12-19T09:30:00+08:00`（实现 `faketime` + 原型 CDP 冻结 Date）；种子固定为原型 zh 种子（笔记 3/待办 7 含 1 完成/设置默认/笔记 1 含相对路径图片并落盘 `data/images/*.png`）。原型与实现各用同一份 seed 数据，不允许临时手改状态。
2. **固定采集**：原型用无头 Chrome CDP 强制 380×680 截图；实现用 Xvfb（固定 ASAN 分辨率、无 WM 或固定 WM 几何）+ `--main-bounds 100,100,380,680` 裁剪内容区 380×680；字体环境固定（同一 fontconfig/字体包），否则西文/字形差异会污染像素对比。
3. **固定产物**：每次输出 `v3-380-*`、`after-380-*`、`sbs-*`（v3|after）、`compare-*`（v3|before|after）与 `metrics.json`，文件命名与目录固定为 `docs/evidence/ui-audit/v3-final/`，历史基线只追加不覆盖。
4. **门禁阈值（建议硬门禁）**：
   - 文字/块锚点 dy ≤ 2px；关键块宽高/边界差 ≤ 2px；
   - 主题卡 3 斜分割（`theme_system_preview`）：避开正文线的 27 行逐行首暗 x，要求 `|angle-45°|≤1°`、斜率 `dx/dy∈[-1.10,-0.90]`、逐行 `|dx|≤2px`、上下左右 1px 暗线 run 与原型一致；
   - 实色/渐变/柔光采样点 ΔRGB ≤ 4；纹理类（颗粒）单独统计：空白区亮度 std 比值在 0.7–1.3；
   - 结构存在性：缩略图已加载、托盘虚线/缩略图/footnote 同屏、摘要 2 行省略号、主题卡 2 点+pill、字体预览 600 等逐项布尔检查；
   - `cargo test -p tips-core`、`cargo test -p tips-app` 全绿。
5. **流程门禁**：修改 `crates/app` 的 PR 自动跑上述脚本；任一硬门禁失败即阻断合并；门禁通过仅代表“可提交设计复核”，**最终视觉验收必须由设计侧独立签核**（实现方不得以自测/门禁通过代替视觉验收）；golden 图片仅设计复核人确认后更新。Windows 真机项（拖拽/DPI/缩放/吸附）单独维护真机清单，缺条件一律标“待真机复验”，不得标通过。

## 10. CheckPoint：v0.1.2 验收交互修复（2026-12-20）

### 10.1 待办标题点击口径（v3 原型证据）

- v3 原型 `tips-prototype.html` 的 `todoItemHTML`（L3905–3915）只给 `.todo-check` 按钮绑定 `data-act="toggle-todo"`；`.todo-text` / `.todo-main` 无点击处理，`.todo-item` 上也没有 `data-act`。
- 原型点击分发（L5226–5237）仅处理 `[data-act]` 上的 `toggle-todo`；待办右侧动作栏另有 `toggle-todo`（L6153–6155）作为键盘/菜单入口。
- 结论：**“标题区域点击切换完成”不是 v3 目标行为**；标题保持只读，仅勾选框与待办动作菜单切换完成。
- 验收脚本更新：`s2 todo title click stays non-interactive in v3` 断言点击标题后 `completed=0`；`s2 todo checkbox click toggles completion` 断言点击勾选框后 `completed=1`（原完成切换断言保留，未弱化）。

### 10.2 键盘焦点与激活

- Tab：`render_tabs` 的 Notes/Todos tab 使用独立 `FocusHandle`（`tab_stop(true)`）并 `.track_focus` 加入 Tab 顺序；Enter/Space 经 GPUI 焦点元素激活路径触发 `on_click`，同时恢复焦点到对应 tab；键盘聚焦时叠加 `v3::ring_shadow(v3::accent(), 2.0)` 焦点环。
- 笔记卡片：按 note id 维护 `FocusHandle` 并 `.track_focus`；Tab 可聚焦，Up/Left、Down/Right、Home/End 通过 `move_note_card_focus` 在当前搜索过滤后的卡片间移动焦点并同步选中笔记；Enter/Space 打开对应笔记编辑器；键盘聚焦时卡片边框与 2px 赤陶焦点环可见。
- 编辑器打开后焦点落在正文，Tab 循环回到标题输入；s5 通过键盘写入标题验证选中的是第二张 `Welcome to Tips` 卡片。
- 验收结果（Linux Xvfb `:99` + xfwm4）：`s5 keyboard activates Todos tab`、`s5 keyboard Space activates Notes tab`、`s5 keyboard selects second note card` 全部 PASS；审计总结果 `95 PASS / 0 FAIL`。Windows 真机键盘/焦点环仍未验证。
