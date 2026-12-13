# ARCHITECTURE — 技术架构

## 1. 技术栈

| 层 | 选型 | 说明 |
|---|---|---|
| 外壳 | **Tauri 2** | 三桌面平台；后续可复用到 iOS/Android |
| 核心语言 | **Rust**（stable，版本钉在 `rust-toolchain.toml`） | 全部领域逻辑与音频引擎 |
| 前端 | **React 19 + TypeScript (strict) + Vite** | 状态 Zustand；样式 Tailwind CSS；无样式组件 Radix UI；i18n i18next |
| IPC 类型 | **tauri-specta** | Rust → `bindings.ts` 自动生成 |
| 解码 | **symphonia**（MP3/AAC/M4A/FLAC/WAV/OGG/Vorbis）+ **FFmpeg sidecar**（其余格式与视频解复用） | FFmpeg 使用 LGPL 构建，作为独立可执行文件调用 |
| 音频 I/O | **cpal** | 播放与录音 |
| 重采样 | **rubato** | |
| 变速不变调 | **Signalsmith Stretch**（MIT，C++，FFI 封装在 `el-ffi-stretch`）；备选自研 WSOLA | 禁止 Rubber Band（GPL） |
| 响度 | **ebur128** crate | 导出时响度统一 |
| 数据库 | **SQLite**（rusqlite，bundled）+ `rusqlite_migration` | 用户库 `user.db`、词典库 `dict.db` 分离 |
| 全文检索 | SQLite FTS5 | 词典、句子文本搜索 |
| ASR/对齐（可选） | **whisper.cpp**（whisper-rs 绑定，MIT） | 模型首次使用时下载 |
| 发音评分（可选） | **ONNX Runtime**（`ort` crate）运行音素级 CTC 声学模型 | 模型按需下载，sha256 校验 |
| TTS | 系统 TTS（`tts` crate：SAPI/WinRT、AVSpeechSynthesizer、speech-dispatcher） | 词典发音兜底 |
| 文件监听 | notify | 播放列表目录同步 |
| 日志 | tracing + tracing-appender（按天滚动，保留 7 天） | |

## 2. 进程与线程模型

```
┌──────────────── Tauri 主进程 (Rust) ─────────────────┐
│  Command 层 (src-tauri)  ←→  AppState (Arc<...>)       │
│     │                                                   │
│     ├── AudioEngine 线程组                              │
│     │     ├── cpal 输出回调（实时，无锁）               │
│     │     ├── cpal 输入回调（录音，实时，无锁）         │
│     │     └── Transport 控制线程（命令队列 → 回调）     │
│     ├── Analysis 线程池 (rayon)：解码缓存、峰值、断句、  │
│     │     F0、评分、对齐                                │
│     ├── DB 线程（单写者，rusqlite 连接 + 读连接池）     │
│     └── Sidecar 管理：ffmpeg / whisper 子进程          │
└───────────────────────────────────────────────────────┘
           ▲ commands (invoke)        │ events (emit)
           │                          ▼
┌──────────── WebView (React) ──────────────────────────┐
│  波形 Canvas · 文本区 · 听写/跟读面板 · <video muted>   │
└───────────────────────────────────────────────────────┘
```

规则：

- **音频时钟是唯一主时钟**。播放位置由引擎以 `PlaybackTick { posMs, segmentId, pass, state }` 事件推送（≤ 30Hz）；前端用 `performance.now()` 在两次 tick 间插值绘制播放头，收到 tick 即校正。
- 视频：`<video>` 元素静音，作为从属画面；前端每次 tick 比较 `video.currentTime` 与 `posMs`，偏差 > 80ms 时 seek 校正，`playbackRate` 与引擎速率同步。WebView 无法播放的容器/编码（如 RMVB、WMV），在导入时用 FFmpeg 生成 H.264/AAC MP4 代理文件存入缓存〔新增〕。
- 前端发出的控制命令（播放、跳句、改速）进入 Transport 命令队列，引擎在下一个回调周期执行；命令必须幂等或带序号。
- 长任务（解码缓存、断句、评分、ASR）一律异步，通过 `TaskProgress { taskId, kind, ratio, message }` 事件报告，可取消。

## 3. Cargo workspace 划分

命名前缀 `el-`。**依赖方向只能自上而下**，下层 crate 不得依赖上层。

```
apps/desktop/src-tauri        (Tauri 胶水：commands、events、AppState 装配)
        │
        ├── el-app            应用服务层：用例编排（打开文件、开始听写会话…），持有仓储与引擎句柄
        │      │
        │      ├── el-storage      SQLite 仓储、迁移、设置
        │      ├── el-courseware   .ecw 课件包读写、版本迁移
        │      ├── el-engine       实时播放/录音、Transport、PCM 缓存（唯一可含实时代码的 crate）
        │      ├── el-export       离线渲染、合并、编码（调用 ffmpeg sidecar）
        │      ├── el-scoring      发音评分（ort、G2P、GOP、韵律）
        │      ├── el-asr          whisper 转写与对齐（feature = "asr"）
        │      └── el-dict         词典查询、听音查字、词形还原
        │
        └── 纯领域层（无 IO、无线程、可在任何平台单测）
               ├── el-model       领域类型：Ms、Segment、Courseware、RepeatPlan…
               ├── el-repeat      复读调度状态机（虚拟时钟驱动）
               ├── el-dsp         峰值、能量/VAD 断句、F0、DTW、重采样封装
               ├── el-subtitle    字幕解析/序列化、编码识别、双语分离
               ├── el-dictation   分词、归一化、对齐比对、计分、提示等级
               ├── el-diag        听写四类错误归因、CMUdict 语音现象标注、建议动作
               └── el-textkit     语言识别、CJK 判断、分句、词形工具
        el-ffi-stretch  Signalsmith Stretch 的 C++ FFI（唯一允许 unsafe 的 crate 之一）
        el-tools        CLI：fixture 生成、词典构建、模型导出校验
```

前端：

```
apps/desktop/src/
  bindings.ts            # 生成，禁止手改
  app/                   # 路由、布局、全局 Provider
  features/<feature>/    # player, segment-editor, dictation, speaking, dictionary, courseware, library...
  stores/                # Zustand slices（只放 UI 状态与命令结果缓存）
  i18n/zh-CN.json, en.json
packages/
  waveform/              # Canvas 波形组件（多分辨率峰值、句块叠加、手势识别 → 语义事件）
  keymap/                # 键位解析、作用域、冲突检测（规则数据来自 SPEC-KEY）
```

## 4. 关键数据流

**打开媒体文件**

1. `open_media(path)` → `el-app` 计算 quickHash（文件大小 + 头尾各 1MB 的 xxh3）查 `media_file` 表。
2. 未命中：后台任务 A 解码 → PCM 缓存文件；任务 B 生成多分辨率峰值；任务 C 智能断句（使用默认预设）。查找同名字幕（SUB-010），找到则以字幕时间轴作为断点并跳过任务 C。
3. 引擎在 PCM 缓存前 N 秒就绪时即可播放（流式写入，读写分区）。
4. 结果写入 `workspace`（媒体 + 断句 + 文本的工作副本），前端收到 `MediaReady` / `SegmentsUpdated` 事件。

**PCM 缓存**〔自定〕

- 播放缓存：原采样率（上限 48kHz），默认单声道（设置可选立体声），`i16` 交错，存于 `cache/pcm/<quickHash>.pcm`，内存映射读取。
- 分析缓存：16kHz 单声道 `f32`，按需从播放缓存派生，不长期保存。
- 峰值：`cache/peaks/<quickHash>.peaks`，每 256 / 2048 / 16384 样本一级，min/max 各 `i16`。
- 缓存总量上限默认 5GB，LRU 淘汰；正在使用的文件不淘汰。

**复读调度**

`el-repeat` 是纯状态机：输入 `(当前状态, 事件)`，输出 `(新状态, 引擎指令列表)`。引擎指令如 `PlayRange{from,to,rate,volume}`、`Pause{ms}`、`Stop`。`el-engine` 只负责精确执行指令并回报 `RangeFinished`。这样复读逻辑可以用虚拟时钟完整测试，不需要真实音频设备。

## 5. 关键技术决策

| # | 决策 | 理由 | 状态 |
|---|---|---|---|
| D1 | Tauri 2 + Rust + React | 安装包小、Rust 适合 DSP 与实时音频、可扩展到移动端 | 已定 |
| D2 | 音频为主时钟，视频从属 | 复读区间要求毫秒级精度，`<video>` 做不到 | 已定 |
| D3 | 自有开放课件格式 `.ecw`，不兼容 `.q99` | clean-room；格式可审查 | 已定 |
| D4 | 解码先 symphonia，失败再 FFmpeg sidecar | 常见格式零外部依赖；冷门格式靠 FFmpeg 兜底 | 已定 |
| D5 | 变速用 Signalsmith Stretch | 音质好、MIT；GPL 方案排除 | 已定 |
| D6 | 评分引擎可插拔：本地 CTC-GOP / 仅韵律 / 云端适配器 | 本地优先，同时保留接入商用评测的余地 | 已定 |
| D7 | 词典数据用开放数据自建（ECDICT、CMUdict 等），构建时生成 `dict.db` | 不使用任何原版词典 | 已定（许可证需复核，见 LEGAL） |
| D8 | 复读逻辑与引擎分离，状态机纯函数化 | 可测试性 | 已定 |

新决策写 ADR：`docs/01-architecture/adr/NNNN-<slug>.md`。

## 6. 性能预算（中端笔记本：4 核、8GB、无独显）

| 指标 | 预算 |
|---|---|
| 打开 60 分钟 MP3 到可播放 | < 1.0s |
| 60 分钟音频：峰值 + 智能断句完成 | < 10s（后台） |
| seek / 跳句响应（按键到出声） | < 50ms |
| 复读区间边界精度 | ±5ms（采样级调度 + 5ms 淡入淡出） |
| 变速范围 | 0.3x – 3.0x，0.5x–2.0x 内无明显音质劣化 |
| 波形缩放/滚动 | 60fps，不掉帧 |
| 单句评分（≤ 15s 录音） | 本地 < 1.5s |
| 词典查询（含前缀/包含） | < 30ms；听音查字 < 100ms |
| 应用空闲内存 | < 250MB（不含 WebView） |

性能相关 PR 必须附 `criterion` 基准或实测数据。

## 7. 错误处理与可观测性

- 库 crate 用 `thiserror` 定义错误枚举；`el-app` 将错误映射为面向用户的 `AppError { code, messageKey, detail }`，前端按 `messageKey` 走 i18n。
- 解码失败、设备丢失（耳机拔出）、磁盘满必须有明确提示与恢复路径；音频设备变更时自动切换到新默认设备。
- 崩溃报告与使用统计默认**关闭**，首次启动询问。
