# Tips 当前实现（8818d21）vs v3 原型视觉差距清单

> 生成时间：2026-12-18（Asia/Shanghai）
> 对照对象：`feat/mvp` @ `8818d21aac46cc28041a0edda14896afdb288030a3bbc8645bfae2338a5b367`
> 原型：`/trae/shared/agv2_ff277019355c7780b9403cf8dd2573e57934abbd/tips-handoff-v3/tips-prototype.html`
> 本轮只测量与列清单，未改任何业务/UI 代码。

## 0. 结论

当前实现与 v3 的差距**不是零散的 2px 调参**，而是整套视觉系统没有落地：

1. 仍是 gpui-component 默认主题（纯白 `#FFFFFF` + 中性灰 + 黑色 primary），没有 v3 的奶油底色、暖棕文字、赤陶强调色、鼠尾草绿卡片和暖色阴影。
2. 没有衬线标题层级（v3 用 P052/serif 22px、14.5px、24.5px，实际全部是 Noto Sans/SystemUI 无衬线）。
3. 字体行高计算错误：`view.rs` 中 `.line_height(rems(1.3))` 在 GPUI 里是 `1.3 × rem(16px) = 20.8px`，不是字号的 1.3 倍；导致 12px 摘要行高 20.8px（1.73）、14px 标题 19.2px、meta 17.6px，卡片比 v3 更高但信息更少。
4. 布局/组件结构差异：v3 的 tab 带图标+计数且只有 2 个 tab；设置是带返回/版本胶囊的子页；编辑器是独立页（返回行+标签+衬线标题+白色工具条+无边框正文）；待办有进度环卡片、虚线快速添加、日期分组和彩色 chips；设置有三张主题预览卡、分组标题、行图标/说明、分段控件和开关。这些在 8818d21 中均不存在。
5. 旧的 93/93 UI audit 只验证功能/坐标可用，不能作为视觉一致的证据。

证据图见 `docs/evidence/ui-audit/v3-gap/`（同视口左右并排 4 张 + 独立图）。

## 1. 视口校准与测量方法（先看这一节）

- **v3 原型**：复制到 `/tmp/v3proto/tips-prototype.html`，隐藏原型自身的深色导航条 `.proto-bar`（`body.embed` 不会隐藏它），用无头 Chrome CDP 强制视口 `380×680`、DPR=1、`?embed=1&fresh=1&lang=zh&theme=light&screen=notes|todos|editor|settings`，取 `getBoundingClientRect()` + `getComputedStyle()` 权威值，并截图。
- **当前实现**：在 `8818d21` 工作树上重新构建 Linux debug 二进制，在 Xvnc `:99` 以 `--main-bounds 100,100,424,724` 启动。gpui-component `WindowBorder` 在 Linux 会给外窗加 22px 阴影内边距（`SHADOW_SIZE=20 + border`），所以 424×724 外框内实际内容区正好是 **380×680**，截图裁剪 `(122,122,380,680)`。
- **重要发现**：之前提交的 `docs/evidence/ui-audit/final/v2-compact/after-380-*.png` 虽然文件是 `380×680`，但窗口内容只有 `336×636`（四周 22px 是 Linux 阴影边距），实际布局宽度是 336 而不是 380。Windows 上 `SHADOW_SIZE=0`，380 窗口即 380 内容区，所以本轮用新拍的 `actual-380-*.png` 作为与 v3 同口径的 380 对比基准。
- 实际组件尺寸同时用源码 `crates/app/src/view.rs` 与截图像素扫描核对，二者一致。

## 2. 设计 token 对照（P0 根因）

当前实际值来自 gpui-component 默认 Light 主题（`apply_component_theme` 只改了字号，没有覆盖调色板/圆角/字体）；v3 值为 380 light zh 下原型计算样式。

| Token | 当前实际（8818d21） | v3 目标（380 light） | 差距 |
|---|---|---|---|
| 页面底色 | `#FFFFFF`（root 还有 `border_1 #E5E5E5`） | `#F4EFE5`（`--bg`） | 纯白 vs 奶油暖底，明显色差 |
| 卡片/浮层表面 | `#FFFFFF` | `#FFFCF7`（`--surface`） | 明显色差 |
| 次级表面 / tab 轨道 | `#F5F5F5`（`--muted`） | `#F8F3EA`（`--surface-2`） | 明显色差 |
| 三级表面 / 计数胶囊 | 无 | `#EFE8DA`（`--surface-3`） | 缺失 |
| 主文字 | `#0A0A0A`（neutral-950） | `#24211C`（暖棕黑 `--ink`） | 明显色差 |
| 次文字 | `#737373`（neutral-500） | `#5D564A`（`--ink-2`） | 明显色差 |
| 三级文字 | 无独立层级 | `#746C5F`（`--ink-3`）/ `#A79E8E`（`--ink-4`） | 层级不足 |
| 边框/分割线 | `#E5E5E5` | `rgba(56,44,27,.11)`；强线 `rgba(56,44,27,.19)` | 冷灰 vs 暖半透明棕 |
| 主强调色 | `#171717`（黑）；危险 `#EF4444` | `#C44A25`（赤陶 `--accent`）/ `#A83A1A`（`--accent-strong`） | 缺整套强调色 |
| 强调浅底 | 无；选中态用蓝色 `#BFDBFE33` + `#60A5FA` | `#F6DDD1`（`--accent-soft`） | 选中态蓝色与 v3 冲突 |
| 鼠尾草绿 | 无 | `#63765F` / `#E3EADD` / `#3E503B` | 卡片变体缺失 |
| 危险色 | `#EF4444` | `#B63D30` / `#F6DCD7` | 明显色差 |
| 圆角 | `radius=6` / `radius_lg=8` | 卡片 13、tab 轨道 11/按钮 8、设置卡 16、输入 10、工具条 12 | 系统性偏小 3–10px |
| 字体 | Linux `Noto Sans CJK SC`，其他 `.SystemUIFont`；无衬线、无等宽层级 | UI `Inter`；标题衬线 `P052`；等宽 `JetBrains Mono` | 缺衬线/等宽字体体系 |
| 根字号 | 16px rem 基准，正文只能用 14/12 | 13.5px（UI） | 信息密度不同 |

对应 GPUI：
- `crates/app/src/view.rs` `apply_component_theme`（约 L5753）只设置了组件字号；
- `render_component` 根 `div`（L3036–L3080）目前 `.bg(background)`、`.border_1().border_color(border)`、`.font_family(...)`，没有主题 token；
- 所有 `cx.theme().background / foreground / border / muted / muted_foreground / primary / danger / list_active / list_active_border` 调用；
- `Theme`（`gpui_component::Theme`）可通过覆盖 `colors` 与 `radius/radius_lg` 一次性改色，但 v3 需要多级暖色、多种圆角（6/8/9/10/11/12/13/14/15/16/999），建议自定义 token 结构而不是只改 `radius` 两个值。

## 3. P0：结构性 / 整套视觉系统差距（必须成组改）

### P0-1 主题色、字体、圆角、阴影体系
- 现状：默认白/灰/黑主题；无衬线字体；圆角 6/8；`shadow_xs` 为冷灰阴影；无渐变、无暖色边框。
- 目标：落地 §2 token；卡片/设置卡/工具条使用暖色多层阴影（v3：`0 1px 2px rgba(45,34,18,.05), 0 10px 24px -16px rgba(45,34,18,.28)`）；引入衬线标题字体（中文需 `Noto Serif CJK SC`/思源宋体等，拉丁 P052 可选）与等宽字体（计数、版本号、快捷键、数值）。
- 组件：`apply_component_theme`、`render_component` 根 div、全局 `div` 样式与 `gpui_component::Theme`。

### P0-2 顶栏 `render_header`（view.rs L3451）
| 项目 | 实际 | v3 目标 |
|---|---|---|
| 高度 | 44px（含底部 1px `#E5E5E5`） | 42px，无底部整条实线 |
| 左右 padding | 12/12 | 10/10（`0 8px 0 10px` 且含右侧动作组间隙） |
| 品牌块 | 22×22、radius 6、`#171717`、白色 "T" 12px | 23×23、radius 7、`#C44A25` 底、白色星形图标、暖色阴影 |
| 品牌文字 | "Tips" 14px semibold 无衬线、行高 19.2 | "tips" 19px italic 500 衬线（P052），行高 19 |
| 动作按钮 | 32×32、radius 6、gap 4、图标约 16px | 30×30、radius 9、gap 2、图标 16px |
| 置顶按钮 | 实心黑 `#171717` + 白图标（`primary`） | 激活态 `#F6DDD1` 底 + `#A83A1A` 图标 |
| 更多按钮 | `#F5F5F5` 底 | `#F8F3EA` 底、图标 `#5D564A` |
| 额外语言按钮 | 最右有 "EN"/"中文" 文本按钮（约 35×32） | 无；语言在设置页"界面语言" |
| 置顶指示 | 无 | 顶部居中 46×3 赤陶色短条（pinned 时显示） |
| 设置入口 | 顶栏图标 + 第三个 tab 双入口 | 顶栏图标；tab 只有笔记/待办 |

组件：`render_header` + `render_action_bar(ActionCtx::Header)` + gpui-component `Button`（compact icon）；建议自定义图标按钮样式（30/radius 9/accent-soft 激活态）并移除顶栏语言按钮（需确认）。

### P0-3 Tab 栏 `render_tabs`（view.rs L3535）
| 项目 | 实际 | v3 目标 |
|---|---|---|
| 数量/内容 | 3 个等宽纯文字 tab：笔记/待办/设置 | 2 个 tab：`笔记`（笔记图标 + 计数徽章）、`待办`（勾选图标 + 计数徽章）；设置不在 tab |
| 位置 | `mx_3 mt_2`：y=52，距 header 8px | y=42，紧贴 titlebar |
| 轨道高度 | 39px | 34px |
| 轨道样式 | radius 8、`#F5F5F5`、无边框、padding 4、gap 4 | radius 11、`#F8F3EA`、1px `rgba(56,44,27,.11)`、padding 2、gap 2 |
| 单个 tab | 高约 31px、radius 6、文字 14px（激活 semibold），无图标/计数 | 高 28px、radius 8、文字 11.5px 650、gap 5、padding 0 8、图标 13px |
| 激活态 | 白底 + `shadow_xs` | `#FFFCF7` + `0 1px 3px rgba(40,30,15,.14), 0 0 0 1px rgba(56,44,27,.11)` |
| 计数 | 无（笔记页标题旁有"2 条笔记"） | 高 15px、最小宽 16、radius 5、等宽 8.5px、padding 0 4；激活 `#F6DDD1/#A83A1A`，非激活 `#EFE8DA/#746C5F` |

组件：`render_tabs` 里的 `div` + `Button`/`Icon`；去掉设置 tab 会改变导航入口，需产品确认。

### P0-4 笔记主页头与搜索 `render_notes`（view.rs L3602 / L3674）
- 标题行：
  - 实际：`我的笔记` 16px semibold 无衬线（行高 19.2）+ `2 条笔记` 12px `#737373`；动作栏高 32；页面内容从 y=99 开始。
  - v3：`page-scroll padding 2px 12px 12px`；`main-head` 高 40（padding 4 2 6）；`main-title` **22px 600 衬线 P052** 行高 24.2（y=84.9）；没有标题旁条数（数字在 tab 徽章）；动作栏 30×30、radius 9、gap 2（y=82–112）。
- 搜索框：
  - 实际：`Input::new(&self.note_search_input).h(px(34.))` 实际渲染为 **32px 高**（gpui-component `input_h(Medium)=h_8=32` 生效），radius 6、白底、`#E5E5E5` 边框、无图标、无右侧计数、placeholder 14px，左侧文字 x=25（padding≈13）；搜索框 y=139–170，卡片 y=179 → 间距 8px。
  - v3：`search-box` 高 **34px**（y=118–152），radius **10**，padding `0 7 0 9`，gap 6，白底 `#FFFCF7`，1px 暖色线 + `0 1px 2px rgba(45,34,18,.04)`；左侧 14px 搜索图标（`#746C5F`）；输入文字 12px；右侧计数胶囊高 20；搜索框底部 y=152 紧接第一张卡片 y=152（间隙约 0px）。
- 组件：`render_notes` 的 head `div`、`Input`（改为自定义 search row 或给 Input 增加 prefix icon/suffix count 并覆盖高度 34/radius 10）、`Icon`。

### P0-5 笔记卡片 `render_notes` 卡片循环（view.rs L3707–L3860）
| 项目 | 实际（380） | v3 目标（380） |
|---|---|---|
| 卡片尺寸/间距 | 356×110，列表 gap 8（匹配） | 356×101.5（含缩略图卡片），gap 8 |
| 圆角 | 6 | 13 |
| padding | 12 横 / 10 纵 | 10 四边（内容 x=23，实际 x=24） |
| 背景 | 未选中 `#FFFFFF`；选中 `#F2F8FF`（`list_active`+蓝边 `#60A5FA`） | 未选中 `#FFFCF7`；sage 变体为暖绿渐变；无蓝色选中态（选中样式需与 v3 确认） |
| 边框/阴影 | 1px `#E5E5E5`；阴影仅 `shadow_xs`（选中为 1px 蓝边） | 1px `rgba(56,44,27,.11)`；双层暖阴影 |
| 标题 | 14px semibold 无衬线，行高 19.2，单行截断 | 14.5px 600 衬线（sage 变体 15px），行高 18.27，单行截断 |
| 摘要 | 12px，行高 **20.8px**（`rems(1.3)` 错误），2 行截断，距标题 3px | 11px，行高 **15.62px**，2 行截断，距标题约 2px（body gap 8 内含） |
| 信息结构 | 只有 标题+摘要+meta(时间/图片数/任务数) | 额外的底部元数据行：顶部 1px 虚线分隔（margin-top 5 / padding-top 4），高 23px：彩色标签胶囊（高 18、radius 999、9.5px 600、padding 0 6、带 4px 圆点；`#F6DDD1/#A83A1A`、`#E3EADD/#3E503B`）+ 时间/图标 meta（10px 500 `#746C5F`，图标 11px，gap 3/7） |
| 缩略图 | 40×40、radius 6、1px `#E5E5E5`（旧 `after-380-notes-thumbnail.png` 实测） | 56.8×45（56×44 + 边框）、radius 8、1px 暖线 + 阴影 |
| 卡片变体 | 仅普通/选中 | 普通、sage 渐变（"慢"类）、quote 大引号等变体（原型的视觉语言） |
| 选中态 | 蓝底蓝边，视觉最突兀 | v3 原型中无蓝色；需明确 v3 选中态目标（建议暖色描边/浅强调底） |

组件：`render_notes` 卡片 `div`、`Icon`、`img`；缺少标签/变体数据，见 §6 决策项。

### P0-6 编辑器 `render_note_editor`（view.rs L3892）
- 结构：实际编辑器与笔记列表同页（列表 `flex_1 .h(relative(0.40)).min_h(128).max_h(260)`，在 380×680 下列表占约 260px，编辑器从 y≈415 开始）；v3 是独立"编辑笔记"页（`sub-head` 高 46：返回箭头 + 12px 650 标题 + 30px 动作按钮，激活态 accent-soft）。
- 缺标签/自动保存行：v3 顶部有分类标签胶囊（高 20，如"工作"）与右侧"已自动保存"10.5px；实际无标签，仅工具栏右侧 `已保存` 12px。
- 标题：实际是 32px 高带边框白底 `Input`（radius 6、1px `#E5E5E5`、14px 无衬线）；v3 是 `textarea` 无边框透明，**24.5px 600 衬线 P052，行高 32.34px**，位置 x=14。
- meta 行：v3 有 `最近编辑 · 54 分钟前 · 84 字`（10.5px `#746C5F`）；实际无。
- 工具条：实际是两行裸按钮：第一行动作栏（32×32，edit 选中 `#E5E5E5`、preview、more `#F5F5F5`）+ 右侧"已保存"；第二行格式栏右对齐（B、列表、more，仅 more 有 `#F5F5F5` 底），两行间 gap 6；v3 用一条 **356×40、radius 12、`#FFFCF7`、1px 暖线、暖阴影、padding 4、gap 2** 的白色工具条，按钮 30×30 radius 9，more 为虚线边框按钮，图片按钮为 accent-soft 强调。
- 正文：实际是带边框白底 `Textarea`（1px `#E5E5E5`、radius 6、内部 padding≈12、文字 x=24，14px 无衬线、行距约 20px，高度被列表挤压到 139px）；v3 是无边框透明正文（x=12，**13px，行高 23.92px**，无内边距、无圆角框），底部有虚线附件区（高 54）和 footnote `Markdown · 本地自动保存` 9.5px 等宽。
- 预览态：实际 `TextView` 放在带边框圆角白盒中；v3 预览同为无边框阅读排版。

组件：`render_note_editor` 的 `title_row`/`toolbar`/`format_bar`/`Textarea`/`TextView`、`render_tabs` 路由（独立编辑页需新增视图状态/返回逻辑，需确认）。

### P0-7 待办页 `render_todos`（view.rs L4030）
| 模块 | 实际 | v3 目标 |
|---|---|---|
| 顶部进度 | 无（只有标题旁"已完成 0/2" 12px） | 356×60 进度卡：radius 15、padding 10 12 10 11、gap 11、暖线+暖阴影；38px 进度环 "1/5"；标题 12.5px 650；副标题 10.5px；右侧百分比胶囊 40×25.8、radius 999、`#F8F3EA`、10.5px 600 |
| 快速添加 | 普通 32px 输入框（聚焦有 3px 灰聚焦环，外扩后约 38px）+ 黑色"添加"按钮约 44×32、radius 6，gap 8 | 356×44 虚线卡片：radius 14、1.5px 虚线 `rgba(56,44,27,.19)`、`#FFFCF7` 底、padding 0 6 0 9、gap 8；左侧 24×24 accent-soft 加号（radius 8）；右侧 30×30 上箭头发送按钮（radius 9；空态灰色 `#A79E8E`，有内容时 accent）；无独立"添加"文字 |
| 分组 | 无，平铺 | 按日期分组 "今天 / 明天 / 稍后"：头部高 21.8、padding 0 2 6、gap 7；标签 10.5px 700 `#746C5F`；1px 横线；末尾等宽计数 10px；组间距约 13 |
| 行容器 | 每行独立白卡：356×50、radius 6、padding 10/8、1px `#E5E5E5`，行 gap 8 | 外层列表容器 `#FFFCF7`、radius 16、1px 暖线、padding 4、暖阴影（组内连续），行 `todo-item`：padding 9 6 9 8、radius 12、gap 9，单行内容高约 43.8 / 带 meta 61.8 |
| 复选框 | gpui `Checkbox` 方形（约 16–18px） | 20×20 圆形、1.6px `#A79E8E` 边框、勾选填充 accent |
| 标题 | 14px 无衬线，行高 22.4px | 13px 500，行高 19.76px |
| 元信息 chips | 无 | 到期时间 `18:00`（accent-soft 底/`#A83A1A`）、优先级 `高`（`#F6DCD7`/`#B63D30`）、来源笔记 `周五的产品评审`（虚线边框）——均高 19、radius 6、padding 0 6、10px 600 |
| 行操作 | 始终可见 3 个 32×32 按钮（复制/红色 `#EF4444` 删除/more `#F5F5F5`），gap 4 | 24×24、radius 8、图标 12px，低对比 ghost，hover 才显现（桌面），gap 约 1 |
| 空态 | 居中 `暂无待办` 12/14px `#737373` | v3 有进度/快速添加/分组骨架；空态文案在列表容器内（需补设计值） |

组件：`render_todos` 的 top/add_row/list/行 card、`Input`、`Button`、`Checkbox`、`render_action_bar(Todo)`；进度可由 `completed/total` 计算，但日期分组/到期/优先级/来源需要新数据字段（见 §6）。

### P0-8 设置页 `render_settings`（view.rs L4196）
| 模块 | 实际 | v3 目标 |
|---|---|---|
| 页面头 | "设置" 16px semibold 无衬线，在内容区顶部（y≈99），右侧 30–32px 动作按钮 | `sub-head` 46px：返回箭头 + "设置" 12px 650 + 动作按钮 30×30 radius 9 + `v0.1` 胶囊（40.9×22、radius 999、等宽 9.5px、`#F8F3EA` 底、暖线） |
| 分组标题 | 无；只有卡片内 14px semibold 标题（外观/偏好设置/…） | 卡片外分组小标题：10px 700 `#746C5F`，前有 4px accent 圆点，间距 6 |
| 外观/语言 | 卡片 356×343、radius 8、padding 12、gap 8、1px `#E5E5E5`、白底；语言是 2 个 32px 高按钮（选中黑底白字）；主题是 3 个 32px 小按钮；字号 4 个 32px 按钮；字体 3 个 32px 按钮 + 12px 灰提示；透明度 gpui `Slider` + 100% 文字 | 主题是 3 张预览卡（每张 113.3×85.5、radius 13、padding 5 5 7；迷你预览 101.3×54、radius 9；选中：1px accent 边框 + 3px accent-soft 外环 + 右上角勾选徽章；标签 10.5px 650）；语言为 `mini-seg` 78.3×31、radius 9、`#F8F3EA` 底、1px 暖线、padding 2、gap 1（内部选中胶囊白底）；字体为 `ext-seg` 116×31 同款；字号/透明度为 104×20 滑杆（accent 轨道 + 圆形 thumb）+ 等宽数值 9.5px 700；字体预览框 330×63.4、radius 10、`#F8F3EA` 底、1px 虚线、14px/21.7 文字 |
| 设置行结构 | 标签 12px `#737373` + 控件；无图标、无说明（仅字体/调试有说明） | 行 padding 11 0，gap 10；左侧 28×28 图标块（radius 9、`#F8F3EA` 底、1px 暖线）；标题 12.5px 650 + 说明 10.5px `#746C5F`；卡片 radius 16、padding 2 12（行间 1px 分隔线） |
| 偏好设置 | gpui `Checkbox` 方形 + 12px 文字；调试说明 12px 灰文字换行；卡片 radius 8 padding 12 | 分组卡片 + 行图标/标题/说明 + 右侧 `switch` 38×22（radius 999，开=accent 底）对应"始终置顶/自动启动/调试"等；说明 10.5px `#746C5F` |
| 快捷键 | 普通 Input + 应用按钮 | `kbd` 键帽（高 22、radius 6、9.5px 等宽、`#FFFDF8` 底、1px 暖线、底部 1.5px 立体阴影）+ "修改" 30px 描边按钮（radius 9、11.5px 600） |
| 数据/备份 | 普通按钮/checkbox（未截到，源码结构同卡片） | 同样走分组/行图标/说明/按钮体系（详见原型的"数据"分组） |

组件：`render_settings` 的 `card`/`row_label`/`Button`/`Checkbox`/`Input`/`Slider`；主题预览卡需要新增预览组件，开关需要替换 `Checkbox` 为 switch 组件。

### P0-9 可钉选动作栏/菜单视觉体系（v2 功能已实现，视觉仍是默认主题）
- 实际：按钮 32×32、radius 6，ghost/secondary（`#E5E5E5`）/primary（`#171717`）/danger（`#EF4444`）体系；more 按钮 `#F5F5F5`；更多菜单为白底、灰边框、中性阴影、图标+标题+说明+图钉。
- v3：按钮 30×30、radius 9、gap 2；激活/强调用 `accent-soft` 底 + `accent-strong` 图标（无纯黑实心按钮，新增笔记按钮靠暖色阴影/浅色浮起）；more 按钮 `surface-2`；菜单应为 `surface` 底、暖色线、radius 13–16、暖阴影。
- 组件：`render_action_bar`（L3102）、`render_action_menu`、`Button` compact；需在 P0-1 token 完成后统一样式。

## 4. P1：逐项数值差异（>2px 或明显色差）

> 只列可量化项；括号内为「实际 → v3 目标（差值）」。未注明的纵向间距为 380 截图实测。

**全局**
- 根背景 `#FFFFFF` → `#F4EFE5`；主文字 `#0A0A0A` → `#24211C`；次文字 `#737373` → `#5D564A`；边框 `#E5E5E5` → `rgba(56,44,27,.11)`；primary `#171717` → `#C44A25`；danger `#EF4444` → `#B63D30`。
- 圆角：卡片 6→13（+7）、tab 轨道 8→11（+3）、tab 6→8（+2）、设置卡 8→16（+8）、按钮 6→9（+3）、输入 6→10（+4）、工具条无→12。
- 行高：卡片摘要 20.8→15.62（-5.18/行，两行 -10.36）；卡片标题 19.2→18.27（-0.93）；待办标题 22.4→19.76（-2.64）；tab 文字 14px 行高约 21→17.25（-3.75）；页标题 19.2→24.2（衬线 22px，+5）；编辑器正文 20→23.92（+3.92）。

**Header / Tabs（两页共有）**
- Header 高 44→42（-2，边界）；左右 padding 12→10/8（-2/-4）；logo 22→23（+1）、radius 6→7；品牌字 14→19（+5）且非斜体衬线。
- 动作按钮 32→30（-2）；radius 6→9（+3）；gap 4→2（-2）；置顶按钮底色 `#171717`→`#F6DDD1`；更多 `#F5F5F5`→`#F8F3EA`；顶栏多出 EN 按钮约 35px 宽。
- Tab 轨道 y 52→42（上移 10；`mt 8` + header 高 2）；高度 39→34（-5）；padding 4→2（-2）；gap 4→2（-2）；radius 8→11（+3）；背景/边框色差；文字 14→11.5（-2.5）；激活 tab 圆角 6→8；缺图标 13px、计数 15–16px。
- 标题行：实际 y≈99 起 / 高 32；v3 `main-head` y=78 起 / 高 40（页面滚动区从 y=76 开始；标题字形 y≈85–109，实际约 y≈107–122，整体上移约 17–22px，但 v3 tab 占 34 而实际 39，整体节奏不同）；标题 16→22（+6）+衬线；动作按钮 32→30、radius 6→9、gap 4→2。

**笔记页**
- 搜索框：高度 32→34（+2）；radius 6→10（+4）；左内边距约 13→9（图标前）+14 图标+6 gap；字体 14→12（-2）；无图标→14px 图标；无右侧计数→20px 高计数胶囊；无阴影→1px 2px 暖阴影；搜索到首卡间距 8→0（-8）。
- 卡片：padding 横 12→10（-2）；标题 x=24→23（-1）；卡片高度 110→101.5（-8.5，但实际信息更少）；body 内 gap 3→8；缺底部虚线分隔（+5 margin +4 padding）与 23px 高 footer；时间/meta 12→10（-2），行高 17.6→15（-2.6）；缩略图 40×40/radius 6 → 56.8×45/radius 8（宽 +16.8，高 +5）；选中态蓝底 `#F2F8FF` + 蓝边 `#60A5FA` → 无蓝色（需定义暖色选中）。
- 编辑器（内联）：标题输入 32px 带框/radius 6/14px 无衬线 → 32.34px 行高无框/24.5px 衬线；标题字号 -10.5（实际小）；工具条两行 32px 裸按钮 → 单条 40px 白色圆角工具条（radius 12，按钮 30）；格式条 B/列表/more y≈491–522 与正文间距 7 → 工具条与正文间距 12（toolbar y187.8–227.8 → workspace y239.8）；正文带 1px 边框+padding 12 → 无边框无 padding；正文文字 x=24→12/14；正文行高 20→23.92（+3.92）；输入框/工具条/正文之间 gap 6→不同（doc/工具条 12）。
- 编辑器按钮图标：实际更多为 `#F5F5F5` 填充、edit 为 `#E5E5E5` 填充、delete 为红色 `#EF4444`；v3 30×30 radius 9、激活 `#F6DDD1`、danger 用 `#B63D30`/`#F6DCD7`。

**待办页**
- 输入行：高 32（聚焦环外扩 38）→ 快速添加卡片 44（+12/+6）；圆角 6→14（+8）；固定黑"添加" 44×32→30×30 圆形发送按钮（+图标 24 加号）；边框实线→1.5px 虚线；额外左右 padding/布局差异。
- 列表：行高 50→43.8（无 meta）/61.8（有 meta）；radius 6→12（+6）；padding 10/8→9/6/9/8；列表 gap 8→容器内连续（外层 radius 16、padding 4）；行间无分隔线→容器包裹。
- 复选框：方形约 16px→20px 圆形（+4）；标题 14→13（-1）。
- 行内操作按钮：32→24（-8）；图标 16→12（-4）；always visible→hover 显示。

**设置页**
- 页面头：没有 46px sub-head；标题字号 16→12（-4）；缺版本胶囊 40.9×22。
- 分组：缺 10px 700 分组标签 + 4px 圆点；卡片 radius 8→16（+8）；padding 12→2 12；行高/间距：卡片标题行与控件之间 gap 8→行 padding 11。
- 行标签 12px 灰 → 标题 12.5px 650 + 说明 10.5px（缺图标 28×28）；所有按钮 32px→分段控件外高 31 / 内胶囊 25；主题 3 小按钮→3 张 113×85.5 预览卡；字号切换→104×20 滑杆；透明度滑杆实际黑色→accent；Checkbox 方形→switch 38×22；缺字体预览 330×63.4 虚线框。

## 5. P2：视觉打磨项（不改变结构，但决定"像不像"）

- 暖色阴影层级：卡片、搜索框、激活 tab、设置 card、主题 tile、工具条、动作菜单（实际多为无阴影或冷灰 `shadow_xs`）。
- 渐变/纹理：v3 卡片有 radial/linear 暖色渐变（sage 卡片）、噪点质感、quote 变体；实际纯色。
- 细节装饰：置顶短条、品牌星形图标、分组圆点、计数等宽字体、版本胶囊、kbd 键帽底部立体阴影。
- 悬停/选中/焦点态：v3 卡片 hover 上浮/阴影、tab hover、按钮 hover 暖色底、输入 focus 用 accent 而非灰环；实际 focus 为灰色 `#A3A3A3` 环（待办输入聚焦环 3px `#D1D1D1`）。
- 图标体系：v3 统一 12–17px 线性图标，颜色随层级；实际 `Button`/`Icon` 16px 左右但颜色为中性灰/黑/红，缺 10–13px 的小尺寸层级。
- 间距节奏：v3 以 2/4/6/8/10/12/14/16 递进并区分 `surface` 层级；实际 6/8/12 较粗。
- 深色主题：本轮只测了 v3 light；落地 token 后需按原型 dark 变量再出一版深色对照（当前实际是 gpui-component 默认深色中性板，同样缺暖色体系）。
- 空态/边界态：v3 空待办仍保留进度卡+快速添加+分组骨架；实际是居中文字。

## 6. 需要你确认的产品/数据模型决策（暂不改代码）

1. **待办 meta 数据**：`tips_core::db::Todo` 目前只有 `id/title/completed`（`crates/core/src/db.rs` L134）。v3 的 `今天/明天/稍后` 分组、`18:00` 到期、`高` 优先级、来源笔记 chip 需要新增字段或推导规则（新增字段需迁移脚本+回滚方案）。建议一期先做进度环、虚线快速添加、日期分组（按创建时间/固定"今天"）和行样式；截止/优先级/来源等你确认是否进数据模型。
2. **笔记标签/卡片变体**：`Note` 只有 `id/title/body/pinned/updated_at`（db.rs L125），没有标签/分类列。v3 的 `工作/随想/生活` 标签、sage/quote 变体需要决定来源（正文首行？独立列？固定映射？），否则只能做视觉占位（不建议）。
3. **导航结构**：v3 只有 2 个 tab（笔记/待办），设置在顶栏齿轮进入子页，编辑笔记也是独立子页（带返回）。改为子页需要新增路由/返回状态；也可保留 3 tab 但按 v3 样式重排（会与原型不完全一致）。请确认走哪种。
4. **顶栏语言按钮**：v3 顶栏没有 `EN` 按钮（设置页有"界面语言"分段）。是否移除顶栏快捷切语言？
5. **字体资源**：v3 用 Inter + P052 + JetBrains Mono，中文衬线需思源宋体/Noto Serif CJK。需要确认是否打包字体文件（体积/许可证）或按系统回退（Windows 用宋体/SimSun，Linux Noto Serif CJK，macOS Songti）。
6. **选中态配色**：v3 原型笔记页截图没有蓝色选中框（不确定是原型未画选中态还是由其它方式表达）。需定选中卡片的视觉（accent 边框/浅 accent 底/仅左侧短条）。
7. **待办操作按钮**：v3 桌面 hover 才显示 24px 图标；Windows 触屏/键盘可达性是否接受？可保留 focus-within 显示。
8. **深色主题**：是否与 light 同批按 v3 dark 变量落地？

## 7. 证据与复现

- 并排对比图（808×742，左 v3 / 右实际，均 380×680 内容区）：
  - `docs/evidence/ui-audit/v3-gap/side-by-side-380-notes.png`
  - `docs/evidence/ui-audit/v3-gap/side-by-side-380-todos.png`
  - `docs/evidence/ui-audit/v3-gap/side-by-side-380-settings.png`
  - `docs/evidence/ui-audit/v3-gap/side-by-side-380-editor.png`（实际为笔记页内联编辑器）
- 单独截图：`v3-380-*.png`（原型）、`actual-380-*.png`（实际，8818d21 本地构建）。
- 共享盘交付：`/trae/shared/agv2_ff277019355c7780b9403cf8dd2573e57934abbd/tips-current/`（含 `UI-V3-GAP.md`、`screenshots/`、Windows 包与 `BUILD-INFO.txt`）。
- v3 复现：复制 `tips-prototype.html` 到 `/tmp` 并隐藏 `.proto-bar`，用 CDP 在 380×680 下访问 `?embed=1&fresh=1&lang=zh&theme=light&screen=notes|todos|editor|settings` 取计算样式。
- 实际复现：`cargo build -p tips-app`；在 Xvnc 上以 `--main-bounds 100,100,424,724 --no-tray --no-hotkey --no-single-instance` 启动后裁剪内容区 `(122,122,380,680)`。
