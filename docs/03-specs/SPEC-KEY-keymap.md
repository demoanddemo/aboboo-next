# SPEC-KEY — 快捷键与鼠标手势（唯一真相源）

服务于闭环：为第 ①–⑤ 步提供全作用域一致的单手快捷键与鼠标手势。
其他 SPEC 只引用动作 id（如 `repeat.key1`）；默认按键只在本文件定义。实现位置：`packages/keymap`（解析、作用域、冲突检测）、默认键位数据 `packages/keymap/defaults.json`（由本表生成，CI 校验二者一致）。

## 1. 机制

| ID | 级别 | 需求 |
|---|---|---|
| KEY-001 | 必须 | 按**物理键位**（`KeyboardEvent.code`）绑定，保证非美式键盘下 `Backquote`（`` ` ``/`~` 键，位于 Esc 下方）等键位置不变；显示名称用当前布局的字符（有 `navigator.keyboard.getLayoutMap` 时）。 |
| KEY-002 | 必须 | `Mod` = Windows/Linux 的 `Ctrl`、macOS 的 `Cmd`。表中写 `Mod`、`Alt`（macOS 为 Option）、`Shift`。 |
| KEY-003 | 必须 | 作用域栈：当前最具体的作用域优先，依次回退到父作用域与 `global`。作用域：`global` › `study` › {`listen`, `segmentEdit`, `dictWord`, `dictSentence`, `dictFree`, `speak`, `build`} ；独立作用域：`videoFullscreen`、`dictionary`、`vocab`、`editorTable`。 |
| KEY-004 | 必须 | 文本输入框获得焦点时，只分发标记为 `inInput: true` 的绑定（带修饰键的组合、`Esc`、`Tab`、`Enter`、F 键及各作用域明确声明的键）；其余按键作为文字输入。 |
| KEY-005 | 必须 | 被应用使用的按键必须 `preventDefault`：尤其 `F10`/单按 `Alt`（Windows 激活菜单）、`Tab`（焦点切换）、`F5`（WebView 刷新）、`F12`（开发者工具，发布版禁用）、`Mod+P`（打印）。全屏作用域内 `Esc` 优先退出全屏；macOS 下 `segment.mergePrev`/`segment.mergeNext` 额外提供 `Alt+[`/`Alt+]` 备选键，并在设置页提示可改键。 |
| KEY-006 | 必须 | 用户可在设置中改键：显示当前绑定与默认值；录入新组合时检测同作用域及其父链冲突并提示；一键恢复默认；键位方案导出/导入 JSON。系统保留组合（`Alt+F4`、`Cmd+Q`、`Cmd+Tab`、`Cmd+H` 等）不可绑定。 |
| KEY-007 | 应当 | 全局热键（应用失焦也生效）默认关闭；开启后可把媒体键与自定义组合映射到 播放/暂停、上一句、下一句。 |
| KEY-008 | 必须 | 按住类动作（`dictation.hint`）以 keydown/keyup 驱动，失焦（blur）时视为松开。 |

## 2. 默认键位

来源列：〔原〕= 原版文档，〔自〕= 本项目定义。

### 2.1 学习通用（`study`，在 listen/dict*/speak 中均有效，除非被覆盖）

| 动作 id | 默认 | inInput | 来源 |
|---|---|---|---|
| `transport.toggle` 暂停/恢复 | `Tab`；`Mod+P` | 是 | 〔原〕 |
| `repeat.cycleMode` 切换复读方式 | `Alt+F` | 是 | 〔原〕 |
| `rate.down` / `rate.up` 调速 ±0.1 | `Mod+←` / `Mod+→` | 是 | 〔原〕 |
| `rate.toggle` 在 1.0x 与上次非 1.0x 速率间切换 | `Mod+N` | 是 | 〔原〕键位、语义〔自〕 |
| `seek.backSmall` / `seek.fwdSmall` | `Mod+-` / `Mod+=` | 是 | 〔原〕 |
| `seek.backLarge` / `seek.fwdLarge` | `Mod+[` / `Mod+]` | 是 | 〔原〕 |
| `bookmark.toggle(n)` | `Mod+Shift+0…9` | 是 | 〔原〕 |
| `bookmark.play(n)` | `Mod+0…9` | 是 | 〔原〕 |
| `text.toggleOriginal` / `text.toggleTranslation` | `F2` / `F3` | 是 | 〔原〕 |
| `segment.star` 加入难句库 | `Mod+B` | 是 | 〔自〕 |
| `dict.open` | `F12` | 是 | 〔原〕 |
| `playlist.toggle` | `Mod+L` | 是 | 〔自〕 |

### 2.2 精听 `listen`

| 动作 id | 默认 | 来源 |
|---|---|---|
| `repeat.key1` | `Esc` | 〔原〕 |
| `repeat.key2` | `` ` `` | 〔原〕 |
| `segment.prev` / `segment.next` | `PgUp` / `PgDn` | 〔原〕 |
| `seek.regionStart` | `Home` | 〔原〕 |
| `seek.back` / `seek.fwd`（小幅） | `←` / `→` | 〔原，视频页〕 |

> ✅ 已统一方向（`ADR-0001`、`Q-001`）：全仓所有作用域统一为 `Esc` = 上一句 / 向左，`` ` `` = 下一句 / 向右。

### 2.3 断句编辑 `segmentEdit`（在 `listen` 中同样可用）

| 动作 id | 默认 | 来源 |
|---|---|---|
| `segment.splitAtPlayhead` | `F5` | 〔原〕 |
| `segment.mergePrev` / `segment.mergeNext` | `F10`（macOS 备选 `Alt+[`）/ `F11`（macOS 备选 `Alt+]`） | 〔原〕+〔自〕 |
| `edit.undo` / `edit.redo` | `Mod+Z` / `Mod+Shift+Z`、`Mod+Y` | 〔自〕 |
| `segment.nudgeStart(±10ms)` | `Alt+←` / `Alt+→` | 〔自〕 |
| `segment.nudgeEnd(±10ms)` | `Alt+Shift+←` / `Alt+Shift+→` | 〔自〕 |

macOS 上 `F10`/`F11` 默认被系统占用，需按 `fn`；设置页对 macOS 用户提示可改键。

### 2.4 抠词听写 `dictWord`（输入框常驻焦点，以下均 inInput）

| 动作 id | 默认 | 来源 |
|---|---|---|
| `dictation.submitOrReplay` | `Enter`、`Space` | 〔原〕 |
| `dictation.playSentence` | `Mod+Enter` | 〔原〕 |
| `dictation.focusFirstEmpty` | `` Mod+` `` | 〔原〕 |
| `dictation.focusPrevEmpty` / `focusNextEmpty` | `↑` / `↓` | 〔原〕 |
| `dictation.narrowClip` / `dictation.widenClip` | `Mod+;` / `Mod+'` | 〔原：Ctrl+" / Ctrl+'〕 |
| `dictation.hint`（按住） | `Alt` | 〔原〕 |
| `sentence.prev` / `sentence.next` | `Esc` / `` ` `` | 〔自，与全仓一致〕 |

### 2.5 单句听写 `dictSentence`（inInput）

| 动作 id | 默认 | 来源 |
|---|---|---|
| `dictation.replay` | `Mod+Enter` | 〔自〕 |
| `dictation.check` | `Mod+Shift+Enter` | 〔自〕 |
| `dictation.realtimeCheck` 开关 | `F1` | 〔原〕 |
| `sentence.prev` / `sentence.next` | `Esc` / `` ` `` | 〔自，与全仓一致〕 |

### 2.6 自由听写 `dictFree`（inInput）

| 动作 id | 默认 | 来源 |
|---|---|---|
| `free.loopContinuous` 一键连续复读 | `Esc` | 〔原〕 |
| `free.loopWithGap` 一键间隔复读 | `` ` `` | 〔原〕 |

### 2.7 跟读 `speak`

| 动作 id | 默认 | 来源 |
|---|---|---|
| `speak.record` 开始/结束（手动方式） | `R` | 〔自〕 |
| `speak.playOriginal` / `speak.playMine` / `speak.playBoth` | `O` / `M` / `B` | 〔自〕 |
| `sentence.prev` / `sentence.next` | `Esc` / `` ` `` | 〔自，与全仓一致〕 |

### 2.8 其他作用域

| 作用域 | 动作 | 默认 | 来源 |
|---|---|---|---|
| `videoFullscreen` | 退出全屏 | `Esc`、鼠标中键 | 〔原〕 |
| | 上一句 / 下一句 | `PgUp` / `PgDn` | 〔原〕 |
| | 快退 / 快进 | `←` / `→` | 〔原〕 |
| | 调速 | `Mod+Alt+←` / `Mod+Alt+→` | 〔原〕 |
| `vocab`（幻灯片） | 暂停 | `Tab`、`Mod+Alt+P` | 〔原〕 |
| | 上一张 / 下一张 | `Esc`、`Mod+Alt+PgUp` / `` ` ``、`Mod+Alt+PgDn` | 〔自，与全仓一致〕 |
| | 翻页 | `PgDn` / `PgUp` | 〔原〕 |
| `build`（造句） | 移动焦点 / 放入 / 退回 / 提交 | `←→` / `Enter`、`Space` / `Backspace` / `Mod+Enter` | 〔原〕+〔自〕 |
| `dictionary` | 切换听音查字 | `Mod+D` | 〔原〕 |
| `editorTable` | 下一行 / 下一列 / 播放行 / 查找 / 替换 | `Enter` / `Tab` / `Mod+Enter` / `Mod+F` / `Mod+H` | 〔自〕 |

## 3. 鼠标手势汇总

| 区域 | 手势 | 动作 | 规格 |
|---|---|---|---|
| 主波形（标记式） | 左/右键单击句段 | 选句、播放（见 PLY §2.1） | PLY |
| 主波形（框选区间 `Range`） | 左键拖动 / 左键单击 / 右键单击 | 建区间 / 解除并跳转 / 左侧建区间、右侧暂停 | PLY |
| 主波形 | `Mod+左键` | 插入断点 | SEG |
| 主波形 | `Mod+Alt+右键` | 删除整句 | SEG |
| 主波形 | `Mod+右键` 于起始/结束断点 | 合并上句/下句 | SEG |
| 主波形 | 拖动句段边线底部 | 调整起点/终点 | SEG |
| 次波形 | `Mod+Alt+左键` / `Mod+左键` / `Mod+右键` | 插入断点 / 微调起点 / 微调终点 | SEG |
| 进度条（框选区间 `Range`） | 右键拖动 / 拖动 A、B 标记 / 左键单击区间外 | 建区间 / 调整 / 解除并跳转 | PLY |
| 波形区 | `Mod+左键`（遥控开关已启用时） | 锁定进入遥控；之后 左/右/中键 = 上句/下句/暂停；`Mod+右键` 解锁 | PLY-070 |
| 文本/字幕 | `Mod+左键` / `Mod+右键` / `Alt+左键` | 迷你词典 / 完整词典 / 朗读 | DIC |
| 视频 | 中键 | 全屏开关 | PLY |

注：主波形上 `Mod+左键` 同时被"插入断点"与"进入遥控"使用。默认"遥控模式"开关关闭，此时 `Mod+左键` = 插入断点；用户在工具条打开遥控开关后，`Mod+左键` = 锁定遥控。

## 4. 验收用例

| ID | 场景 | 期望 |
|---|---|---|
| AT-KEY-001 | 抠词输入框中输入 `the` | 只输入文字，不触发任何动作 |
| AT-KEY-002 | 抠词输入框中按 `` ` `` | 触发 `sentence.prev`，输入框不出现反引号 |
| AT-KEY-003 | 把 `segment.star` 改为 `Tab`（与 `transport.toggle` 同作用域） | 提示冲突，不保存除非用户确认覆盖 |
| AT-KEY-004 | 德语键盘布局下按 Esc 下方的键 | 触发与美式布局 `` ` `` 相同的动作 |
| AT-KEY-005 | Windows 下按 `F10` | 执行合并上句，窗口菜单不被激活 |
| AT-KEY-006 | 按住 Alt 时切换到其他应用再切回 | 提示状态已结束（视为松开） |
| AT-KEY-007 | `defaults.json` 与本文件表格 | CI 脚本比对一致 |
