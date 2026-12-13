# GLOSSARY — 术语表

代码命名必须使用"代码名"列；UI 文案使用"中文"列（经 i18n）。新增术语先加到这里。

## 媒体与句子

| 中文 | 代码名 | 定义 |
|---|---|---|
| 媒体文件 | `MediaFile` | 一个音频或视频文件，用 quickHash 标识 |
| 课件 | `Courseware` | 媒体 + 句段 + 文本 + 元数据的打包，文件扩展名 `.ecw` |
| 工作区 | `Workspace` | 打开普通媒体时在数据库中自动建立的工作副本，可"另存为课件" |
| 句段 / 句子 | `Segment` | 一段 `[startMs, endMs)` 区间及其文本，所有训练的最小单元 |
| 断点 | `Breakpoint` | 句段边界的时间点 |
| 原文 / 参照文本 | `text` | 句段的原语言文本〔原版称"参照文本"〕 |
| 译文 | `translation` | 句段的翻译 |
| 注释 | `note` | 句段备注 |
| 对话角色 | `speaker` | 说话人标签 |
| 选中播放 | `selected` | 句段是否参与自动顺序播放；`false` 时跳过 |
| 校对文本 | `checkText` | 听写校对用的标准答案；默认等于原文（规则见 DCT） |
| 词级时间 | `WordTiming` | 句段内每个词的起止时间（来自增强 LRC、ASR 或对齐） |
| 全文 | `FullText` | 课件的整篇文章，可带句段锚点 |

## 播放与复读

| 中文 | 代码名 | 定义 |
|---|---|---|
| 复读区间 | `LoopRegion` | 当前被反复播放的 `[from, to)` |
| 复读方式 | `RepeatMode` | `Marked`（标记式）/ `OneKey`（一键式）/ `TwoKey`（两键式） |
| 标记式 | `Marked` | 以句段为区间的精听方式（默认） |
| 一键式 | `OneKey` | 连续播放，按键时动态圈出区间复读，适合泛听 |
| 两键式 | `TwoKey` | 两次按键定义区间起止，适合手动截取 |
| 复读遍数 | `repeatCount` | `Forever` 或 `N`（1–99） |
| 复读方案 | `RepeatPlan` | 一组"遍"（`Pass`）的序列，每遍可设速度、音量、读后暂停 |
| 遍 | `Pass` | 方案中的一次播放 |
| 循环次数 | `planLoops` | 整个方案重复的次数 |
| 读后暂停 | `postPause` | 每遍播放完后的静默时长 |
| 书签 | `Bookmark` | 0–9 号快捷位置/区间 |
| 遥控模式 | `RemoteMode` | 鼠标被锁定在控制区，左/右/中键 = 上句/下句/暂停 |
| 复读键1 / 复读键2 | `RepeatKey1` / `RepeatKey2` | 默认 `Esc` / `` ` ``（`~` 键），语义随复读方式变化 |

## 断句

| 中文 | 代码名 | 定义 |
|---|---|---|
| 智能断句 | `AutoSegmentation` | 基于能量的停顿检测自动切分 |
| 背景噪音 | `noiseThreshold` | 低于该幅度（int16 刻度）的帧视为静音 |
| 句间停顿 | `minPauseMs` | 静音持续超过该值才断开 |
| 最短句长 | `minSegmentMs` | 短于该值的句段并入下一句 |
| 允许杂音数 | `allowedNoiseBursts` | 停顿中可容忍的短促非静音次数 |
| 静音去除 | `trimSilence` | 去掉句段首尾多余静音 |
| 断句方案 | `SegmentationPreset` | 一组断句参数 |
| 试断 | `TrialRun` | 预览断句结果，不覆盖已保存断点 |

## 听写

| 中文 | 代码名 | 定义 |
|---|---|---|
| 抠词听写 | `WordDictation` | 逐词填空，乱序输入自动归位 |
| 单句听写 | `SentenceDictation` | 以整句为单位输入 |
| 自由听写 | `FreeDictation` | 通篇自由输入 |
| 空位 | `Slot` | 抠词听写中待填的词 |
| 提示等级 | `HintLevel` | 1 句子读音 / 2 词典读音 / 3 简释 / 4 拼写 |
| 难度等级 | `DifficultyLevel` | 0–5，决定哪些词需要听写 |
| 校对 | `Check` | 将输入与校对文本比对 |
| 成绩单 | `Report` | 一次听写/跟读会话的结果汇总 |
| 进度档 | `ProgressSave` | 未完成会话的存档 |
| 标点等价表 | `PunctuationEquivalence` | 校对时视为相同的字符组 |

## 口语

| 中文 | 代码名 | 定义 |
|---|---|---|
| 随意读 | `FreeReading` | 逐句听原音 → 录音 → 评分 |
| 全文读 | `FullTextReading` | 连续朗读/复述全文并评分 |
| 声控跟读 | `VoiceTriggered` | 检测到人声自动开始/结束录音 |
| 手动跟读 | `ManualRecord` | 手动开始/结束录音 |
| 疯狂跟读 | `RapidShadowing` | 原音结束后立即开始录音 |
| 达标分数 | `passScore` | 全文读的合格线 |
| 儿童模式 | `KidMode` | 宽松评分曲线 |
| 发音评分器 | `PronunciationScorer` | 评分引擎接口 |

## 其他

| 中文 | 代码名 | 定义 |
|---|---|---|
| 造句 | `SentenceBuilding` | 打乱单词后重组句子 |
| 听音查字 | `PhoneticSearch` | 按音标子序列查单词 |
| 生词本 | `VocabBook` | 收集的生词，带分级 |
| 难句库 | `HardSentenceBank` | 收集的难句（引用句段） |
| 学习时长 | `StudyTime` | 有效学习时间统计 |
| 打卡 | `CheckIn` | 每日完成目标后的签到 |
| 播放列表 | `Playlist` | 课件、媒体、历史三类条目 |
| `Mod` 键 | `Mod` | Windows/Linux 为 `Ctrl`，macOS 为 `Cmd` |
