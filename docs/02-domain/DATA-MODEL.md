# DATA-MODEL — 数据模型、课件格式、数据库

## 1. 时间与单位

- `Ms(i64)`：毫秒。所有领域类型、IPC、数据库、课件文件中的时间都用它。
- `Frames(u64)`：采样帧，仅 `el-engine`/`el-dsp` 内部使用。
- 换算：`frames = round_half_even(ms * sample_rate / 1000)`；`ms = floor(frames * 1000 / sample_rate)`。换算函数只在 `el-model::time` 中实现一次，禁止各处自写。
- 语言代码用 BCP-47（`en`、`en-US`、`zh-CN`、`ja`）。
- 文本一律 UTF-8，存储前做 NFC 归一化。

## 2. 核心领域类型（`el-model`）

```rust
pub struct Segment {
    pub id: SegmentId,          // ULID，拆分/合并时生成新 id，保留 `origin` 追溯
    pub start: Ms,
    pub end: Ms,                // 不变式：start < end
    pub text: String,           // 原文，可为空
    pub translation: String,
    pub note: String,
    pub speaker: Option<String>,
    pub selected: bool,         // 默认 true
    pub check_text: Option<String>, // None 表示使用 text
    pub words: Vec<WordTiming>, // 可为空
}

pub struct WordTiming { pub token_index: u32, pub start: Ms, pub end: Ms, pub source: TimingSource }
pub enum TimingSource { EnhancedLrc, Asr, ForcedAlign, Estimated }

pub struct SegmentList(Vec<Segment>);
```

`SegmentList` 不变式（由构造函数与所有变更操作保证，`debug_assert` + 单测覆盖）：

1. 按 `start` 严格递增；相邻句段不重叠（`a.end <= b.start`），允许有间隙。
2. 每个句段时长 ≥ 50ms〔自定〕。
3. 全部落在 `[0, media.duration]` 内。

变更操作（全部返回新列表 + 可逆的 `EditOp`，供撤销栈使用）：`split(id, at)`、`merge_prev(id)`、`merge_next(id)`、`delete(id)`、`move_start(id, to)`、`move_end(id, to)`、`insert(range)`、`replace_range(from, to, new_segments)`（局部重断）。

合并规则〔原版〕：原文、译文、注释、校对文本按顺序拼接，中间加一个空格（若任一侧为空则不加）；`words` 拼接并重排 `token_index`；`selected` 取或；`speaker` 取前一句。
拆分规则〔自定〕：若有 `words`，按拆分点把词与对应文本分到两侧；否则文本全部留在前半句，后半句文本为空并标记 `needs_text`。

## 3. 课件文件格式 `.ecw`（v1）

ZIP 容器。媒体文件以 `Stored`（不压缩）方式存放，JSON 用 `Deflate`。

```
course.ecw
├── manifest.json        必需
├── segments.json        必需
├── media/<文件名>        可选（"内嵌"模式）；"链接"模式下省略，按 sha256 + 文件名在本地查找
├── fulltext.md          可选：全文，含锚点 {#s:<segmentId>}
├── words.json           可选：单词表（单词发音训练用）
├── plans.json           可选：推荐复读方案
└── thumbnails/cover.jpg 可选
```

`manifest.json`：

```json
{
  "format": "echoloop-courseware",
  "formatVersion": 1,
  "id": "01J...ULID",
  "title": "TPO 54 Conversation 1",
  "language": "en-US",
  "translationLanguage": "zh-CN",
  "categories": ["托福", "听力"],
  "tags": ["conversation"],
  "description": "",
  "author": { "name": "", "contact": "" },
  "license": "CC-BY-NC-4.0",
  "allowDerivatives": true,
  "createdAt": "2026-12-13T02:45:00+08:00",
  "updatedAt": "2026-12-13T02:45:00+08:00",
  "media": {
    "mode": "embedded",
    "path": "media/tpo54-c1.mp3",
    "fileName": "tpo54-c1.mp3",
    "sha256": "…",
    "durationMs": 312480,
    "kind": "audio"
  },
  "defaults": { "repeatMode": "marked", "planId": null },
  "app": { "name": "EchoLoop", "version": "1.0.0" }
}
```

`segments.json`：`{ "segments": [Segment…] }`，字段名 camelCase，与 IPC 一致。

兼容性规则：

- 读取时必须支持所有 `formatVersion ≤ 当前版本`，通过 `el-courseware::migrate` 逐级升级。
- 遇到未知字段必须保留并在保存时写回（`#[serde(flatten)] extra: Map`）。
- `formatVersion` 大于当前版本：只读打开并提示升级。
- 打开时校验：JSON schema、`SegmentList` 不变式、媒体 sha256（不一致时提示但允许继续）。
- 解压必须防御路径穿越（拒绝 `..`、绝对路径）与压缩炸弹（单文件解压上限 2GB、总条目 ≤ 10000）。

## 4. 用户数据库 `user.db`

数据目录默认：Windows `%APPDATA%/EchoLoop`，macOS `~/Library/Application Support/EchoLoop`，Linux `$XDG_DATA_HOME/echoloop`。可在设置中迁移（复制 → 校验 → 切换 → 保留旧目录直到用户确认删除）。

主要表（完整 DDL 以 `crates/el-storage/migrations/` 为准，变更必须加新迁移，禁止修改已发布迁移）：

| 表 | 关键列 | 说明 |
|---|---|---|
| `media_file` | id, quick_hash UNIQUE, path, size, duration_ms, kind, last_opened_at | 媒体登记 |
| `workspace` | id, media_id, courseware_path NULL, title, language, updated_at | 工作副本 |
| `segment` | id, workspace_id, idx, start_ms, end_ms, text, translation, note, speaker, selected, check_text, needs_text | 句段 |
| `word_timing` | segment_id, token_index, start_ms, end_ms, source | 词级时间 |
| `segment_edit_log` | id, workspace_id, op_json, created_at | 撤销栈持久化（保留最近 200 步） |
| `repeat_plan` | id, name, builtin, passes_json, loops | 复读方案 |
| `bookmark` | workspace_id, slot(0–9), from_ms, to_ms NULL | 书签 |
| `playback_state` | workspace_id, pos_ms, segment_id, repeat_mode, rate, volume | 断点续学 |
| `dictation_session` | id, workspace_id, mode, settings_json, status(in_progress/completed), started_at, finished_at, report_json | 听写会话；进度档 = in_progress |
| `dictation_item` | session_id, segment_id, input, result_json, hints_json, attempts, elapsed_ms | 逐句结果 |
| `recording` | id, workspace_id, segment_id, path, duration_ms, created_at | 跟读录音（文件存 `recordings/`，Opus/OGG） |
| `speaking_score` | recording_id, engine, overall, pron, intonation, fluency, volume, completeness, detail_json | 评分 |
| `hard_sentence` | id, workspace_id, segment_id, snapshot_text, source(manual/dictation/speaking), created_at | 难句库 |
| `vocab_entry` | id, word, lemma, level(1–5), context_json, added_at, review_json | 生词本 |
| `study_log` | id, date, workspace_id, activity, active_ms | 学习时长 |
| `checkin` | date PRIMARY KEY, goal_json, done_at | 打卡 |
| `playlist_item` | id, kind(courseware/media/folder), path, parent_id, sort_key | 播放列表 |
| `setting` | key PRIMARY KEY, value_json | 设置（schema 见 `el-storage::settings`） |

实现备注（T-302a，PLY-009/044）：沿用 setting 表中的 JSON 键 `repeat.<workspace_id>.plan`（方案 ID）与 `repeat.<workspace_id>.loops`（Loops 枚举）。无历史设置时默认单遍精听、1 轮。选中的方案已删除时回退到单遍精听，保留工作区轮数。临时 A-B 不写入临时模式和无限轮数。与旧版共用原表，无需数据库结构迁移。

设置项必须在 Rust 中以带默认值的结构体定义（`#[serde(default)]`），读取时缺失字段自动补默认值。

## 5. 词典数据库 `dict.db`（只读，构建产物）

由 `el-tools dict build` 从开放数据生成（来源与许可证见 LEGAL）：

| 表 | 列 |
|---|---|
| `entry` | id, word, phonetic_ipa, definition_en, translation_zh, pos, tags, frq_rank, bnc_rank, collins, oxford |
| `inflection` | word, lemma, kind |
| `pron` | word, arpabet, phone_classes |
| `entry_fts` | FTS5(word, definition_en, translation_zh) |

`frq_rank` 用于抠词难度等级与听音查字的过滤范围。

## 6. IPC 约定

- Command 命名：`snake_case` 动词开头（`open_media`、`split_segment`、`start_dictation`）。
- 返回 `Result<T, AppError>`；不得返回裸字符串错误。
- Event 命名：`PascalCase` 名词（`PlaybackTick`、`SegmentsUpdated`、`TaskProgress`、`RecordingLevel`）。
- 大数据（峰值、PCM）不走 JSON：峰值通过自定义协议 `el://peaks/<hash>/<level>` 以二进制返回。

实现备注（T-203a，SEG-020/024）：沿用 setting 表。app_settings.playback.boundaryAudition 缺省为 true，旧 JSON 通过 serde 默认值补齐。segment.redo.<workspace_id> 是 segment_edit_log 末尾已撤销的记录数，旧工作区默认 0。编辑、撤销和重做时与句段快照在同一事务提交。撤销后的新编辑会替换已撤销的分支，保留最近 200 步。

实现备注（T-702a，CWE-010）：精听校订的 edit_subtitle 请求包含句段 ID、原文和译文的前值与新值。服务检查前值，防止过期草稿覆盖新内容。校订写入 segment 与 segment_edit_log 的同一事务。仅译文变化保留逐词时间，原文改变时清除该句旧的逐词时间。word_timing.source 保留 enhanced_lrc、asr、estimated、forced_align，未识别值沿用旧的 forced_align 读取行为。无表结构变更。

实现备注（T-203b、T-702b）：review_segments 返回按时间排列的句段 ID 和 short/long 提示。pause_centers 返回毫秒数组。search_subtitles 的 expected 为空值时仅返回匹配句的变更预览。确认时传入按顺序排列的原始 ID、原文和译文，服务端重新匹配并核对前值，整批只产生一个可逆 EditOp。不变更数据库结构。

### T-505a 实现备注（LIB-070–072）
`star_hard_sentence` 接受 manual、dictation、speaking 来源。难句列表增加 source、path、day（本地收藏日期）、changed。调用 `open_media` 时传入可空的 reviewId，有值时以数据库中的路径和句段为准，普通打开传 null。未改存储结构。

### T-506a 实现备注（LIB-030、050、051）
- general.dailyGoalMs 缺失时由 serde 填充 1800000 毫秒。用户输入 1 至 1440 整分钟。
- study_tick 只接收可空活动类型。新增 study_log 行按日期、工作区和活动使用稳定文本主键，原 ULID 行继续参与汇总。checkin.goal_json 记录首次达成时的 goalMs。
- get_study_stats 接受可空目标分钟数和打卡请求。累计毫秒数跨 IPC 使用十进制整数字符串，避免长期累计超出 u32。日期由 Rust 通过 SQLite 的本地时间计算。

### T-209a 实现备注
播放快照的 effectiveRate 为当前遍实际速度，rate 保留工具栏值。dispatch_repeat_action 增加 seek.back、seek.fwd 与 video.practice，时间边界和暂停动作由 Rust 调度器处理。

### T-505b 实现备注
- 新单句听写的 dictation_item.result_json 增加 focus。新整句跟读的 speaking_score.detail_json 包含 wordScores 和 focus，旧数组与局部录音保留原格式。缺少 focus 时不作为强化来源。
- focus 保存提交标识 id、文本快照 text、参考错词或低分词 words，以及是否有多写词 extra。focus_review 返回可回练的最新未纠正条目，open_media 的 reviewId 兼容原有收藏标识及带 focus- 前缀的提交标识。

### T-506b 学习首页统计快照（实现备注）
`StudyStatsViewDto.days` 为按日期升序的七个三元组（本地学习日、是否打卡、有效毫秒），没有记录时为零。最近学习的 `recent` 最多三项，每项包含 path、quickHash、positionMs、durationMs。保存位置来自 playback_state，缺失时为零，限制在媒体时长内。均为只读投影，无数据库变更。
