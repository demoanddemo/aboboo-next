# ROADMAP — 里程碑与任务

状态：`todo` → `doing` → `review` → `done`；`blocked` 需在备注写明原因。
一个任务 = 一个 PR。任务粒度目标：agent 1–2 个工作会话可完成。
里程碑出口条件全部满足才能进入下一个里程碑的 P0 任务（可提前做无依赖的任务）。

## M0 脚手架

出口：三平台 CI 绿；空应用可启动；`bindings.ts` 自动生成；fixture 生成器可用。

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-001 | Cargo workspace + 全部空 crate + workspace lints + rust-toolchain | — | ARCH §3, CODING-RUST §1 | done |
| T-002 | Tauri 2 + React + Vite + Tailwind + i18n 脚手架；`pnpm tauri dev` 可运行 | T-001 | ARCH §1 | done |
| T-003 | tauri-specta 接入，`pnpm gen:bindings`，CI 校验生成文件最新 | T-002 | AGENTS §3.6 | done |
| T-004 | CI：三平台矩阵、fmt/clippy/deny/test/lint/typecheck | T-001 | TESTING §5 | done |
| T-005 | `el-model`：`Ms`/`Frames` 换算、`Segment`、`SegmentList` 及全部变更操作 + 撤销 `EditOp` | T-001 | DATA-MODEL §1–2 | done |
| T-006 | `el-storage`：SQLite、迁移框架、设置 schema（带默认值） | T-001 | DATA-MODEL §4 | done |
| T-007 | `el-tools fixtures`：合成信号生成器 | T-001 | TESTING §3 | done |
| T-008 | `tools/check-at-coverage` 脚本 | T-004 | TESTING §2 | done |

## M1 播放核心

出口：打开 MP3 + 同名 LRC，可用标记式 + `Esc`/`` ` `` 逐句复读，变速不变调，波形可缩放。

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-101 | 解码：symphonia + FFmpeg sidecar 回退；PCM 缓存（mmap、流式写入、LRU） | T-005 | PLY-001, ARCH §4 | done |
| T-102 | 多分辨率峰值生成 + `el://peaks` 协议 | T-101 | ARCH §4 | done |
| T-103 | `el-engine`：cpal 输出、Transport 命令队列、`PlayRange` 采样级执行、淡入淡出、离线渲染后端 | T-101 | PLY-004/005/006/007 | done |
| T-104 | `el-ffi-stretch`：Signalsmith Stretch FFI + 实时变速 | T-103 | PLY-002 | done |
| T-105 | `el-subtitle`：LRC 解析（含增强 LRC、offset）+ 编码识别 | T-005 | SUB-001, SUB-010–012 | done |
| T-106 | `el-repeat`：状态机骨架 + 标记式 + 简单方案 + 遍数 | T-005 | PLY §2.1, §3, §4 | done |
| T-107 | `packages/waveform`：Canvas 渲染、缩放滚动、句段块、播放头插值、语义事件 | T-102 | CODING-FRONTEND §3 | done |
| T-108 | `packages/keymap`：作用域栈、物理键位、`study`/`listen` 默认键位 | T-002 | KEY §1, §2.1–2.2 | done |
| T-109 | 打开文件用例：quickHash、工作区、同名字幕自动加载、断点续学 | T-101,T-105,T-006 | SUB-020, PLY-009 | done |
| T-110 | 学习界面 v0：波形 + 传输栏 + 文本区，串起 M1 全流程 | T-103–T-109 | UI-UX §2 | done |

## M2 断句与字幕

出口：无字幕 MP3 自动断句可用；手工断句全部手势可用并可撤销；四种字幕格式与双语分离可用；视频可播放。

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-201 | `el-dsp::segment` 智能断句算法 + 属性测试 + 基准 | T-007 | SEG §1.1–1.2 | done |
| T-202 | 断句设置面板：参数、试断预览、应用（文本迁移）、局部重断 | T-201,T-110 | SEG-001–006 | done |
| T-203 | 手工断句手势（主/次波形）+ F5/F10/F11 + 撤销栈持久化 | T-107,T-005 | SEG §2 | done |
| T-204 | 制作 `fixtures/speech` 标注集（≥ 20 段，公有领域素材） | T-203 | TESTING §3 | todo |
| T-205 | 8 个内置断句方案在标注集上调优，回写 SEG §1.4，达成 AT-SEG-006 | T-201,T-204 | SEG-004 | todo |
| T-206 | SRT / VTT / ASS 解析与序列化 + 往返属性测试 | T-105 | SUB-002–004, SUB-040–042 | done |
| T-207 | 字幕加载流程：原文/译文/双语、替换或保留断句、IoU 对齐 | T-206,T-109 | SUB-021–023 | done |
| T-208 | 双语分离（分隔符/语言检测）+ 批量分离预览 | T-207 | SUB-030–033 | done |
| T-209 | 视频：代理文件生成、`<video>` 从属同步、全屏与全屏键位 | T-103 | PLY-080–083 | done |
| T-210 | 视频字幕叠加与原文/译文显隐 | T-209 | SUB-050, SUB-052 | done |
| T-209a | 视频逐句练习、盲听揭示、全屏控制及音画校时 | T-209、T-210、T-505a | PLY-080、081、082、SUB-050、LIB-070、ORL §2 | review |

## M3 复读完整 + 资料库

出口：三种复读方式、方案、书签、进度条 AB 全部可用；播放列表完整。

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-301 | 一键式、两键式（键盘 + 鼠标） | T-106 | PLY §2.2–2.3 | done |
| T-302 | 复读方案：内置 + 自定义、`SegmentRatio` 暂停、`textView`、进度显示 | T-106 | PLY-041–048 | done |
| T-303 | 书签、进度条 AB 区间 | T-301 | PLY-060, PLY-065 | done |
| T-304 | 遥控模式 | T-301 | PLY-070 | done |
| T-305 | 播放列表：三类条目、拖放、去重、排序、播放模式、m3u8 | T-109 | LIB-001–008, LIB-010–011 | done |
| T-306 | 目录同步 | T-305 | LIB-009 | done |
| T-307 | 键位设置界面：改键、冲突检测、导入导出 | T-108 | KEY-006 | done |

## M4 听写

出口：三种听写可纯键盘完成，成绩单与进度档可用。

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-401 | `el-dictation`：分词、归一化、标点等价表、比对（Myers + 锚点）、计分 + 属性测试 | T-005 | DCT §1 | done |
| T-402 | 词级时间估算（字符比例）与来源标识 | T-005 | SEG-043 | done |
| T-403 | 词典最小版：`dict build`（ECDICT 子集）+ 词频排名 + 词形还原 + TTS | T-006 | DIC-001–002, DIC-015 | done |
| T-404 | 抠词听写：空位、乱序归位、词区间循环、错词重听、难度、提示 | T-401–T-403 | DCT §2 | done |
| T-405 | 单句听写：复读设置、校对展示、实时校对 | T-401 | DCT §3 | done |
| T-406 | 自由听写：编辑器、一键连续/间隔复读、整篇比对 | T-401,T-301 | DCT §4 | done |
| T-407 | 会话、进度档（手动 + 自动）、成绩单、历史、校对文本加载 | T-404–T-406 | DCT §1.5, §5 | done |

## M5 词典、词汇与复习

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-501 | 完整词典：六种查询、选项、词条页、正则超时 | T-403 | DIC §2 | done |
| T-502 | 屏幕取词（原文区、字幕、听写结果） | T-501 | DIC §3, SUB-051 | done |
| T-503 | 听音查字：音标类构建、面板、子序列匹配、范围过滤 | T-501 | DIC §4 | done |
| T-504 | 生词本：加入来源、合并上下文、分级、筛选、导出 | T-501 | DIC §5 | done |
| T-505 | 难句库与难句复习模式 | T-407 | LIB §4 | done |
| T-505a | 难句来源筛选、快照校验与原句练习入口 | T-505、T-914 | LIB-070、071、072、074 | review |
| T-505b | 每日强化入口、听写错词和跟读低分词回练 | T-505、T-407、T-605 | DCT-075、ORL-020、LIB-071、072 | review |
| T-506 | 学习时长、"我的"统计页、打卡 | T-006 | LIB §2–3 | done |
| T-506a | 真实学习计时、每日时长目标、连续打卡和周历 | T-506 | LIB-030、031、050、051 | review |
| T-506b | 学习首页、断点续学、七天时长趋势与复习入口 | T-506a、T-505b | LIB-031、050、051、072、PLY-009 | review |
| T-507 | 单词发音训练（不含跟读，跟读在 T-605 接入） | T-501 | DIC §6 | done |

## M6 口语

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-601 | 录音：设备、电平、Opus 存储、录音管理、权限 | T-103 | ORL §1 | done |
| T-602 | 随意读流程 + 三种录音方式 | T-601 | ORL §2 | done |
| T-603 | `el-dsp`：F0（YIN）、MFCC、DTW；档 B 韵律评分 + 对比视图 | T-602 | ORL-021, ORL §4.2 | done |
| T-604 | 档 A：G2P、ONNX 模型下载与校验、CTC 对齐、GOP、校准报告 | T-603 | ORL §4.3 | done |
| T-605 | 逐词/逐音素展示、单词强化练习、儿童模式；接入单词发音训练 | T-604,T-507 | ORL-020, 023, 025 | done |
| T-606 | 全文读 + Pimsleur 模式 | T-604 | ORL §3 | done |

## M7 课件、导出、造句

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-701 | `el-courseware`：`.ecw` 读写、校验、迁移、安全解压 | T-005 | DATA-MODEL §3 | done |
| T-702 | 课件向导五步 + 句子表格 | T-701,T-203 | CWE §1–2 | done |
| T-703 | 全文模板、自动绑定、全文视图联动 | T-702 | CWE §3 | done |
| T-704 | `el-export`：离线渲染、逐句方案、静音、响度、同步字幕 | T-103,T-302 | EXP §1 | done |
| T-705 | 音频合并器 + 音频工具 | T-704 | EXP §2–3 | done |
| T-706 | 造句练习 | T-401 | MKS 全部 | done |

## M8 打磨与发布（v1.0）

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-801 | 性能达标验证（ARCH §6 全部指标）与优化 | M1–M7 | ARCH §6 | todo |
| T-802 | 新手引导与示范素材（自有或公有领域） | M4 | UI-UX §4 | done |
| T-803 | 安装包：MSI/NSIS、dmg（签名公证）、AppImage/deb；自动更新 | M1–M7 | — | done |
| T-804 | 英文 i18n 补全、无障碍检查 | M1–M7 | CODING-FRONTEND §5–6 | todo |
| T-805 | 许可证合规清单、第三方声明页（About › 开源许可） | M1–M7 | LEGAL | done |
| T-806 | E2E 主流程：打开 → 复读 → 单句听写 → 成绩单（纯键盘） | M4 | PRD §6 | todo |

## M9 可选扩展

| ID | 任务 | 规格 | 状态 |
|---|---|---|---|
| T-901 | whisper 转写生成字幕 + 词级时间 | SEG-040 | done |
| T-902 | 文本强制对齐 | SEG-041–042 | done |
| T-903 | 云评分适配器 | ORL §4.1 档 C | todo |
| T-904 | MDict 导入、FSRS 复习、Anki 导出 | DIC-004, 053, 054 | todo |
| T-905 | 移动端（Tauri mobile）可行性 ADR 与原型 | PRD §4 | todo |
| T-906 | 社区与云同步 ADR 与原型 | COM | todo |

## M10 规格打磨增量（来自 7 轮 POLISH-GUIDE）

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-910 | `el-repeat` / `packages/keymap` 收敛为 `Marked`/`Range`/`Continuous` + 4 个用途预设 + 统一 `Esc`/`` ` `` | M1 | PLY, KEY, ADR-0001 | review |
| T-911 | 前台断句面板精简为「句子长短（5 档）」+「嘈杂录音」开关 + `Estimated` 低精度提示 | M2 | SEG-002, SEG-043 | done |
| T-912 | 新增 `el-diag` crate：四类错误归因 + CMUdict 语音现象标注 + 成绩单末尾建议动作 + `5000` 词汇量设置 | M4 | DIAG-001–005, DCT-003 | done |
| T-913 | `SpeakingPanel` 结果区重构：对比曲线与回放置顶，评分数字默认折叠 | M6 | ORL-020–024 | done |
| T-914 | 难句间隔复听（1/3/7/15 天）+ 五步练习流程状态机 + 素材难度评估（WPM/覆盖率） | M5, M9 | LIB-074, LIB-080, LIB-090 | done |
| T-915 | `CWE` 自动生成（ASR+对齐）主路径化 | M7, M9 | CWE §1 | done |

## 播放稳定性回归

| ID | 任务 | 依赖 | 规格 | 状态 |
|---|---|---|---|---|
| T-101a | 重开文件时保护已映射的 PCM 缓存 | T-101 | PLY-001, ARCH §4 | review |
| T-103a | 初始化音频输出失败时保留编辑并提示 | T-103 | PLY-007, ARCH §7 | review |
| T-101b | 复用完整 PCM，检测源文件及缓存内容变化并同步重建波形 | T-101, T-102 | PLY-001, ARCH §4 | review |
| T-302a | 自定义方案编辑器、逐遍参数与工作区方案和轮数恢复 | T-910 | PLY-009, PLY-040–044 | review |
| T-110a | 波形缩放、跟随、边界吸附与区间精调 | T-110, T-203 | SEG-022, PLY-065（区间部分） | review |
| T-203a | 断点试听、快捷编辑、撤销重做恢复 | T-203, T-110a | SEG-020, SEG-024, SEG-025, AT-SEG-009 | review |
| T-702a | 精听列表双语校订、自动保存与当前句定位 | T-702, T-203a | CWE-010、011、013（原文译文与定位）、SEG-020 | review |
| T-203b | 断句时长检查、逐条定位、波形菜单与静音吸附 | T-203a, T-702a | SEG-002、020、022、024、CWE-013 | review |
| T-702b | 字幕全文查找、分列预览、批量替换及撤销 | T-702a | CWE-011, SEG-020 | review |
