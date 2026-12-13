# SPEC-ORL — 口语：跟读、录音与评分

服务于闭环：第 ④ 步（口语跟读、原声与跟读波形/语调曲线对比及纠音）。
实现位置：`el-engine`（录音）、`el-dsp`（F0、能量、DTW）、`el-scoring`（评分引擎）、`features/speaking`。

## 1. 录音基础

| ID | 级别 | 需求 |
|---|---|---|
| ORL-001 | 必须 | 输入设备可选；面板显示实时输入电平（`RecordingLevel` 事件 ≤ 30Hz）与削波警告。 |
| ORL-002 | 必须 | 采集 48kHz（或设备原生）单声道，评分前重采样到 16kHz；AGC/降噪默认关闭〔自定〕。 |
| ORL-003 | 必须 | 每次跟读保存一条录音〔原版〕：Opus/OGG 存入 `recordings/<workspace>/<segment>/<ulid>.ogg`；录音列表右键可回放、删除、导出（WAV/MP3）。 |
| ORL-004 | 必须 | 首次录音前请求麦克风权限；被拒绝时给出各平台的开启指引。 |
| ORL-005 | 应当 | 录音时若检测到扬声器回声（原音与录音高度相关）提示"建议佩戴耳机"〔新增〕。 |
| ORL-006 | 必须 | 档 B 韵律评分对白噪声/无效输入总分应 < 30（`AT-ORL-006`）。 |
| ORL-007 | 应当 | 档 A 音素 GOP 评分对母语者朗读句分 ≥ 85 且无 `Missing` 词（`AT-ORL-007`）。 |
| ORL-008 | 应当 | 档 A 音素 GOP 漏读词标记 `Missing` 并拉低完整度（`AT-ORL-008`）。 |
| ORL-009 | 必须 | 档 A 模型文件缺失时自动降级档 B 并提示"发音细评不可用"（`AT-ORL-009`）。 |
| ORL-010 | 应当 | 儿童模式非线性分数映射（见 §4.4，`AT-ORL-010`）。 |
| ORL-011 | 必须 | 删除一条录音时同步删除音频文件与 `recording`/`speaking_score` 数据库记录（`AT-ORL-011`）。 |
| ORL-012 | 应当 | Pimsleur 流程编排序列与 §3 规则一致（`AT-ORL-012`）。 |

## 2. 随意读 `FreeReading`〔原版〕

逐句流程：播放原音 →（按录音方式）录音 → 评分 → 显示结果 → 用户决定重读或下一句。

桌面端默认采用「手动/影子按钮触发（按 `R` 或点击「影子跟读 / 自由跟读」开始与停止）」；声控 `VoiceTriggered` 与疯狂跟读 `RapidShadowing` 收进高级录音方式选择：

| 方式 | 开始 | 结束 |
|---|---|---|
| 手动跟读 `ManualRecord`（默认） | 按 `speak.record`（默认 `R`）或点自由跟读按钮 | 再按一次 |
| 影子跟读 `Shadowing`（P0 主力） | 点击「影子跟读」，同时播放原音与录音 | 点击「停止并评分」 |
| 声控跟读 `VoiceTriggered`（高级） | 原音播完后进入待录；输入能量连续 150ms 高于阈值（自动标定：静默 1s 测底噪 + 12dB）即开始，保留 300ms 预录 | 连续静音 ≥ 800ms，或时长达到 `句长 × 2 + 2s` |
| 疯狂跟读 `RapidShadowing`（高级） | 原音结束立即开始 | 固定时长 `句长 × 1.3 + 0.5s` |

| ID | 级别 | 需求 |
|---|---|---|
| ORL-020 | 必须 | 结果区优先展示对比视图与原音/录音回放；总分与四维分（发音、语调、流利度、音量）作为辅助信息默认折叠在「详细评分」栏（可在设置设为默认展开）。单词低分（< 60）红色标出〔原版〕，点击单词显示音素得分〔原版〕。 |
| ORL-021 | 必须 | 对比视图置顶：原音与录音的波形支持分轨/叠加对比并显示实时播放指针，叠加两条音高曲线（以半音为单位、各自相对说话人中位数归一化），按 DTW 路径对齐时间轴。 |
| ORL-022 | 必须 | `speak.playOriginal` / `speak.playMine` / `speak.playBoth`（先原音后录音）。 |
| ORL-023 | 必须 | 在波形区原文上点击某个词，进入单词强化练习：只循环播放并可单独录制该词（使用 `SEG-043` 词级时间）〔原版〕。 |
| ORL-024 | 必须 | 影子跟读（P0，原音播放的同时录音，提示佩戴耳机，支持 0.5x–1.5x 变速不变调与暂停/继续），评分时把录音与原音按 DTW 对齐。 |
| ORL-025 | 必须 | 儿童模式〔原版〕：在面板菜单"评分纠错"中开启；使用宽松映射曲线（§4.4），并隐藏音素级细节。 |
| ORL-026 | 必须 | 单词级分数仅供参考，UI 必须标注"单词评分较粗略，整句评分更准确"〔原版说明〕。 |

## 3. 全文读与 Pimsleur（已并入 `SPEC-LIB` 第 5 轮练习流程）

| ID | 级别 | 需求 |
|---|---|---|
| ORL-040 | 应当 | 全文读〔原版，已并入 `SPEC-LIB` 流程模式〕：用户连续朗读或背诵全文（可隐藏原文），一次录完后按句段切分评分（对录音做强制对齐）。可设定达标分数（默认 70〔自定〕）；结束生成成绩单：总分、逐句分、低于达标线的句子列表、可一键加入难句库。 |
| ORL-041 | 应当 | Pimsleur 学习法〔已并入 `SPEC-LIB` 流程模式〕：每句练 4 次，第 1 次 听+看原文+说；第 2 次 听+不看+说；第 3 次 不听+看原文+说；第 4 次在其后第 3 句练完时插入：不听+不看（只显示译文作提示）+说。 |

## 4. 评分引擎

### 4.1 接口

```rust
pub trait PronunciationScorer: Send + Sync {
    fn id(&self) -> &'static str;
    fn capabilities(&self, lang: &LanguageTag) -> Capabilities; // phoneme / word / prosody_only
    fn score(&self, req: &ScoreRequest, cancel: &CancelToken) -> Result<ScoreReport, ScoreError>;
}
pub struct ScoreRequest { pub lang: LanguageTag, pub reference_text: String,
    pub reference_audio: Option<PcmRef>, pub user_audio: PcmRef, pub kid_mode: bool }
pub struct ScoreReport { pub overall: u8, pub pronunciation: Option<u8>, pub intonation: u8,
    pub fluency: u8, pub volume: u8, pub completeness: Option<u8>,
    pub words: Vec<WordScore>, pub engine: String, pub version: String }
pub struct WordScore { pub text: String, pub score: Option<u8>, pub start: Ms, pub end: Ms,
    pub phonemes: Vec<PhonemeScore>, pub issue: Option<WordIssue> } // Missing / Inserted / Mispronounced
```

引擎分三档，按语言能力自动选择，用户可在设置中指定：

| 档 | 引擎 id | 适用 | 优先级 |
|---|---|---|---|
| A | `local-gop` | 英语（v1），音素级 | P1 |
| B | `local-prosody` | 任何语言，只有语调、流利度、音量、时长相似度 | **P0** |
| C | `cloud-*` | 云端评测适配器（如国内语音评测服务），用户自行填写密钥 | P2 |

### 4.2 档 B：韵律评分（`local-prosody`）

需要原音（`reference_audio`）。

1. 两路音频去首尾静音；计算 F0（YIN / pYIN，帧移 10ms，范围 60–500Hz）与 RMS 能量包络。
2. 以 MFCC 特征做 DTW，得到时间对齐路径。
3. **语调**：沿路径比较有声帧的半音归一化 F0 曲线，距离映射到 0–100。
4. **流利度**：语速比（录音有效时长 / 原音有效时长，越接近 1 越好，0.8–1.25 满分区间〔自定〕）+ 句内停顿（> 300ms 的停顿次数与总长）。
5. **音量**：能量包络相关系数 + 绝对电平达标度（过小 < −35dBFS 或削波 ≥ -0.5dBFS 均扣分）。
6. 总分 = 语调 0.4 + 流利度 0.4 + 音量 0.2〔自定〕。

### 4.3 档 A：音素 GOP 评分（`local-gop`）

1. **G2P**：参考文本 → 音素序列。优先查 CMUdict（ARPAbet → 内部音素集）；词典外词用小型 ONNX G2P 模型。**禁止**链接 eSpeak NG（GPL）。
2. **声学模型**：音素级 CTC 模型（候选：wav2vec2 系音素识别模型，导出 ONNX、int8 量化），通过 `ort` 运行，首次使用时下载并校验 sha256；模型与许可证登记在 `docs/06-legal`。
3. **强制对齐**：在 CTC 后验上对期望音素序列做 Viterbi，得到每个音素的起止。
4. **GOP**：每个音素 = 对齐段内期望音素平均对数后验 − 段内最强竞争音素平均对数后验；经校准的 sigmoid 映射为 0–100。
5. **词分** = 音素分按时长加权平均；后验整体过低的词标记 `Missing`，无法对齐的额外语音标记 `Inserted`。
6. **完整度** = 非 Missing 词数 / 总词数。
7. 语调、流利度、音量沿用档 B（有原音时）；无原音时语调只评估句末升降调与目标句式重音分布匹配度（P2）。
8. 总分 = 发音 0.5 + 流利度 0.2 + 语调 0.15 + 完整度 0.1 + 音量 0.05〔自定〕，权重放在配置中。

**校准与质量门槛**：用公开的带人工评分的非母语朗读数据集（如 speechocean762，使用前复核许可证）拟合映射参数；句级总分与人工评分的皮尔逊相关系数目标 ≥ 0.6，结果写入 `docs/06-legal/models.md` 的模型卡。

### 4.4 儿童模式映射

`kid(s) = 100 × (s/100)^0.6`，且最低显示 30 分〔自定〕。

### 4.5 性能与资源

- ≤ 15s 录音单句评分本地 < 1.5s（4 核 CPU）。
- 模型常驻内存 ≤ 400MB；空闲 5 分钟后卸载。
- 评分在分析线程池执行，可取消；UI 先显示"评分中"，失败时降级到档 B 并提示。

## 5. 验收用例

| ID | 场景 | 期望 |
|---|---|---|
| AT-ORL-001 | 声控：静默 2s 后说话 1.5s 再静默 1s（合成/录制 fixture） | 录音起点在语音前 300ms 内，终点在语音结束后 800–900ms |
| AT-ORL-002 | 疯狂跟读，句长 2000ms | 录音时长 = 3100ms ± 20ms |
| AT-ORL-003 | 档 B：录音 = 原音本身 | 语调、流利度、音量均 ≥ 95 |
| AT-ORL-004 | 档 B：录音 = 原音变调 +4 半音 | 语调分仍 ≥ 90（半音归一化后形状一致） |
| AT-ORL-005 | 档 B：录音 = 原音 0.5x 慢放 | 流利度明显下降（< 70） |
| AT-ORL-006 | 档 B：录音为白噪声 | 总分 < 30 |
| AT-ORL-007 | 档 A：母语者朗读 fixture | 句分 ≥ 85，且无 Missing 词 |
| AT-ORL-008 | 档 A：漏读一个词 | 该词 issue = Missing，完整度 < 100 |
| AT-ORL-009 | 档 A 模型文件缺失 | 自动降级档 B，界面提示"发音细评不可用" |
| AT-ORL-010 | 儿童模式下原始分 50 | 显示约 66 |
| AT-ORL-011 | 删除一条录音 | 文件与 `recording`、`speaking_score` 记录同时删除 |
| AT-ORL-012 | Pimsleur 模式练 5 句 | 练习序列与 §3 编排一致（单测断言序列） |
