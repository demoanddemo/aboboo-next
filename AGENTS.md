# AGENTS.md — EchoLoop 开发总纲

> 本文件是所有编码 agent（Claude Code / Codex / Cursor 等）进入本仓库后**第一个必读**的文件。
> 它只写"永远成立的规则"和"去哪里找细节"。功能细节在 `docs/03-specs/`，不要在这里找。

## 0. 项目一句话

**EchoLoop**（代号，可全局替换）是一款跨平台桌面外语学习工具：以**句子为单位、波形为中心、键盘优先**，提供复读精听、智能断句、三级听写（抠词/单句/自由）、跟读评分、造句、词典与课件制作。功能行为对标 ABOBOO®（阿波波）的公开文档，采用 **clean-room 方式重新实现**，不是它的克隆品牌。

## 1. 文档地图（按需读取，不要一次全读）

| 你要做的事 | 先读 |
|---|---|
| 理解要做什么、做到哪一步 | `docs/00-product/PRD.md` → `docs/05-plan/ROADMAP.md` |
| 改动跨模块、加依赖、动目录结构 | `docs/01-architecture/ARCHITECTURE.md`（+ 写 ADR） |
| 遇到不认识的业务词 | `docs/02-domain/GLOSSARY.md` |
| 动数据库、课件文件格式、IPC 类型 | `docs/02-domain/DATA-MODEL.md` |
| 实现某个功能 | `docs/03-specs/SPEC-<模块>.md` 中对应的需求 ID |
| 写 Rust | `docs/04-conventions/CODING-RUST.md` |
| 写前端 | `docs/04-conventions/CODING-FRONTEND.md` + `UI-UX.md` |
| 写测试 / 准备测试音频 | `docs/04-conventions/TESTING.md` |
| 提交、分支、PR | `docs/04-conventions/GIT-WORKFLOW.md` |
| 引入第三方库、数据、模型 | `docs/06-legal/CLEAN-ROOM-AND-LICENSES.md` |
| 规格写得不清楚 | `docs/05-plan/QUESTIONS.md`（记录问题，不要自己脑补） |

功能规格清单：

| 前缀 | 文件 | 内容 |
|---|---|---|
| PLY | `SPEC-PLY-player-repeat.md` | 播放引擎、三种复读方式、复读方案、书签、遥控 |
| SEG | `SPEC-SEG-segmentation.md` | 智能断句、手工断句、ASR/对齐断句 |
| SUB | `SPEC-SUB-subtitles.md` | LRC/SRT/VTT/ASS、编码识别、双语分离、视频字幕 |
| DCT | `SPEC-DCT-dictation.md` | 抠词/单句/自由听写、校对算法、成绩单、进度档 |
| ORL | `SPEC-ORL-speaking.md` | 随意读/全文读、录音、发音评分引擎、Pimsleur |
| MKS | `SPEC-MKS-sentence-building.md` | 造句练习 |
| DIC | `SPEC-DIC-dictionary-vocab.md` | 词典、听音查字、生词本、单词发音训练 |
| CWE | `SPEC-CWE-courseware-editor.md` | 课件编辑向导、全文绑定 |
| EXP | `SPEC-EXP-export.md` | 音频导出、合并器、音频工具 |
| LIB | `SPEC-LIB-library-review.md` | 播放列表、学习记录、难句库、打卡 |
| KEY | `SPEC-KEY-keymap.md` | 全部快捷键与鼠标手势（唯一真相源） |
| COM | `SPEC-COM-community.md` | 社区/云同步（后期，可选） |

## 2. 规范用语

- **必须**（MUST）：不满足即为缺陷。
- **应当**（SHOULD）：默认要做；不做需在 PR 描述里说明理由。
- **可以**（MAY）：可选。
- 规格中的来源标记：**〔原版〕**= 来自 Aboboo 公开文档的行为，复刻时保持一致；**〔新增〕**= 本项目的增强；**〔自定〕**= 原版未公开、由本项目确定的数值或细节。〔原版〕行为若要改动，必须先写 ADR。

## 3. 硬规则（违反任何一条，PR 不得合并）

1. **Clean-room。** 不得反编译、反汇编、抓包、hook Aboboo 程序；不得复制其名称、商标、Logo、图标、界面图片、文案、词典数据、`.q99` 课件或任何资源文件。只能依据公开文档描述的**行为**独立实现。产品名、包名、窗口标题中不得出现 "Aboboo / 阿波波"。
2. **规格先行。** 实现前必须定位到 SPEC 需求 ID，并在代码注释或测试名中引用（如 `// PLY-041`、`fn at_dct_014_...`）。实现与规格冲突、或规格缺失时：停下，在 `docs/05-plan/QUESTIONS.md` 追加问题，选最保守的实现并用 `TODO(Q-xxx)` 标出，**不得擅自发明产品行为**。
3. **时间统一用整数毫秒。** 领域层与 IPC 中一切时间点/时长用 `i64` 毫秒（Rust 新类型 `Ms`，TS `type Ms = number` 且必须为整数）。浮点秒只允许出现在 DSP 内部和 UI 绘制层。引擎内部用采样帧，换算规则见 `DATA-MODEL.md §1`。
4. **业务逻辑在 Rust，UI 只做展示与交互。** 断句、复读调度、校对比对、评分、字幕解析、词典查询全部在 Rust crate 中以**纯函数/确定性状态机**实现并单测。前端不做 DSP、不做比对、不直接读写数据库。
5. **实时音频回调里禁止**：分配内存、加锁、阻塞 IO、日志、panic。只用无锁环形缓冲与原子量通信。
6. **IPC 类型单一真相源。** Tauri command 与 event 的类型在 Rust 中定义，用 `tauri-specta` 生成 `apps/desktop/src/bindings.ts`。生成文件禁止手改。
7. **本地优先、离线可用。** 除可选的云评分、模型下载、社区功能外，所有功能断网可用。用户数据只写入数据目录（可在设置中更改），不得写入安装目录。
8. **依赖许可证白名单**：MIT / Apache-2.0 / BSD / ISC / Zlib / MPL-2.0 / Unicode。LGPL 只能以独立进程（sidecar）或动态库形式使用；GPL/AGPL（如 Rubber Band、eSpeak NG）**禁止**进入主程序，例外需 ADR。新增依赖必须在 PR 中写明许可证。
9. **不留破窗。** `cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`pnpm lint`、`pnpm typecheck`、全部测试必须通过。不得用 `#[allow]`/`eslint-disable`/`@ts-ignore` 绕过，除非附一行理由注释。
10. **不改别人的规格。** agent 可以修 `docs/` 中的错别字、补充实现备注；但修改需求条目（MUST/SHOULD 内容、默认值、验收用例）必须在 PR 标题加 `[spec]` 并说明原因。

## 4. 标准工作流（每个任务）

1. 在 `docs/05-plan/ROADMAP.md` 找到任务 `T-xxx`，确认依赖已完成，把状态改为 `doing`。
2. 读该任务引用的 SPEC 条目与验收用例 `AT-xxx`，读 `GLOSSARY` 中相关术语。
3. **先写测试**：每个 `AT-xxx` 至少对应一个自动化测试（无法自动化的写入 PR 的手测清单）。
4. 实现。小步提交，每次提交可编译。
5. 自检（见 §6 完成定义），更新相关文档与 `CHANGELOG.md`（Unreleased 段）。
6. ROADMAP 状态改为 `review`，PR 描述使用模板（`GIT-WORKFLOW.md §4`）。

单个 PR 应当只完成一个任务；diff 超过约 600 行（不含生成文件、fixtures）应当拆分。

## 5. 仓库结构与常用命令

```
.
├── AGENTS.md / CLAUDE.md / CHANGELOG.md
├── Cargo.toml                 # workspace
├── rust-toolchain.toml
├── crates/                    # 纯 Rust 领域与引擎（见 ARCHITECTURE §3）
├── apps/desktop/
│   ├── src-tauri/             # Tauri 外壳：commands/events 胶水层，无业务逻辑
│   └── src/                   # React + TS 前端
├── packages/                  # 前端共享包（waveform 组件、keymap 等）
├── tools/                     # fixture 生成器、词典构建器、模型导出脚本
├── fixtures/                  # 测试音频与字幕（含 LICENSES.md）
└── docs/
```

```bash
pnpm install                         # 安装前端依赖
pnpm tauri dev                       # 开发运行
cargo test --workspace               # Rust 全部测试
cargo test -p el-repeat              # 单个 crate
cargo clippy --all-targets -- -D warnings
pnpm test && pnpm lint && pnpm typecheck
pnpm gen:bindings                    # 重新生成 IPC 类型
cargo run -p el-tools -- fixtures    # 生成合成测试音频
```

（M0 阶段建好脚手架后，若命令有变，必须同步更新本节。）

## 6. 完成定义（Definition of Done）

- [ ] 对应 `AT-xxx` 全部有测试且通过；新增公共函数有单测。
- [ ] lint / fmt / typecheck / clippy 零警告；CI 三平台（Windows、macOS、Linux）通过。
- [ ] UI 文案全部走 i18n（`zh-CN` 必填，`en` 应当同步）。
- [ ] 新增设置项写入设置 schema，并有默认值与迁移。
- [ ] 数据库/课件格式变更附迁移与向后兼容测试。
- [ ] 触及性能预算（`ARCHITECTURE §6`）的改动附基准数据。
- [ ] 文档与 `CHANGELOG.md` 已更新；ROADMAP 状态已更新。

## 7. 不确定时

- 行为问题 → 查 SPEC → 查 GLOSSARY → 写 `QUESTIONS.md`。
- 技术选型问题 → 查 ARCHITECTURE 的关键决策表 → 需要新决策就写 ADR（`docs/01-architecture/adr/`，模板 `0000-template.md`），状态 `proposed`，等人确认。
- 不要为了"让测试通过"而修改验收用例；不要删除失败的测试。
