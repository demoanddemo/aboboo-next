# EchoLoop 接手记录

基于 master 的 `83f6d3f`，本机 macOS arm64。本文记录代码走查和本地验证，任务状态仍以[里程碑](ROADMAP.md)为登记入口。历史的 [docs/ROADMAP.md](../ROADMAP.md) 只有方向摘要。

## 产品与验收

首要场景是用键盘打开本地音频，逐句复读、听写并查看成绩单。[PRD §6](../00-product/PRD.md) 还要求 30 分钟 MP3 在 3 秒内可开始复读、断点 F1 ≥ 0.85（±150 ms）、三平台安装和崩溃率指标。本次未取得这些达标证据。

路线图登记 79 项，56 项 done、23 项 todo。以下按用户能走到的路径复核，不能用任务数推算产品完成率。

## 从界面到数据

| 入口 | 实现与维护边界 |
|---|---|
| 桌面主窗口 | `apps/desktop/src/app/App.tsx` 控制工作区、快捷键、选区、视口和面板切换。快捷键解析在 `packages/keymap`，画布、峰值选层与时间坐标在 `packages/waveform`。主题、键位和学习步骤使用 localStorage。 |
| IPC | `apps/desktop/src-tauri/src/lib.rs` 注册命令、事件和 el 协议，ManagedApp 通过互斥锁持有 AppService。改 DTO 时同步检查 Rust 转换、生成绑定与 React 消费方。全量 Rust 测试中的 export_bindings 会写回文件。 |
| 打开媒体 | `crates/el-app/src/lib.rs` 的 open_media 调 el-engine 解码单声道 PCM，打开 mmap，按 quick hash 查找工作区。已有分句优先，其次同名字幕，再尝试自动断句。el-subtitle 负责字幕，el-dsp 负责峰值和信号处理。 |
| 复读与播放 | el-model 维护整数毫秒、句段和编辑操作。el-repeat 的 step 决定调度，el-engine 的 transport 按帧执行，el-ffi-stretch 提供 WSOLA 变速，cpal 输出。UI 每 50 ms 轮询快照，波形峰值经 el 协议获取。排查越界时分别核对状态机、实际帧边界和画布插值。 |
| 数据恢复 | el-storage 在系统数据目录的 EchoLoop（Linux 为 echoloop）下打开 user.db，启用 SQLite WAL 和迁移。el-app 的 persistence.rs 管理分句、编辑日志和续播数据，m3.rs 管书签、方案和列表，m5.rs 管生词、难句和统计。录音在 recordings，PCM 和峰值在 cache 下。排查时保留数据库和录音。 |
| 练习 | DictationPanel 调用 check_dictation_sentence，el-dictation、el-textkit 和 el-diag 处理校对及归因。SpeakingPanel 经 el-engine 采集，由 el-scoring 进行 B 档韵律比较，指标含语调、流利度、音量和完整度。音素级评分仍列在 T-604/605。 |
| 工具 | ToolsPanel 提供造句、WAV 导出与合并、课件读写。el-export 负责音频导出，el-courseware 负责 ECW 包，el-asr 调用外部 Python 工具。 |

## 优先处理的问题

1. **播放中重开同一文件的缓存生命周期**（T-101/103）。decoder.rs 按同一 quick hash 写固定路径，pcm_cache.rs 的 writer 使用 truncate，reader 持有 mmap。open_media 在解码后才替换旧 session。旧输出仍读取时可能遇到被截断的映射。这是静态分析风险，尚未复现。先用合成音频测试同文件重开、合并包含当前文件、解码失败后旧会话能否继续。建议避免原地覆盖仍被读取的文件。
2. **打开成功却无声**（T-103）。cpal_out.rs 仅处理默认 F32 输出，open_media 用 .ok() 丢弃初始化错误。测试无设备、非 F32 和设备切换时，应分别记录打开结果、播放状态与用户可见提示。
3. **听写闭环**（T-404/407、T-806）。DictationPanel 只声明 sentence/free，草稿在 React 状态中。el-app 有会话存取函数，但桌面命令未暴露完整的保存、恢复和历史接口。先验证切换面板、换文件、重启和纯键盘成绩单路径。T-912 已存在 el-diag，当前 IPC 给诊断传入的是固定空查询和 false，仍需核对词频和语音数据接入。
4. **复读模式迁移**（T-910）。[ADR-0001](../01-architecture/adr/0001-unify-range-mode-and-keymap.md) 已接受三模式，el-repeat/src/types.rs 仍是 Marked、OneKey、TwoKey、Continuous。迁移需同时覆盖存量续播值、IPC、键位、波形选区和所有练习面板。
5. **长音频与断句**（T-204/205、T-801）。打开时会重新解码，ensure_peaks_and_segments 在缺峰值或需自动断句时读取全量 PCM。分别测冷、热打开到首次实际出声的时间、内存峰值和 UI 响应。仓库未含 speech 标注集，合成信号不能证明真实语音 F1。
6. **发布证据**（T-004/803）。当前提交未见 GitHub Actions 工作流或自动更新插件配置。需补查外部 CI、三平台产物、签名、macOS 麦克风权限和干净机器安装记录。视频同步及字幕叠加仍列在 T-209/210。

## 运行依赖

- 默认词典路径为数据目录下的 dict.db。文件缺失时 lookup_word 返回空列表，当前 IPC 分支为前缀、包含和普通查词。el-tools 的 CLI 仅注册 fixtures，启动前须另行准备授权词库。
- 本机 PATH 未发现 ffmpeg，Symphonia 解码失败时的回退尚未验证。
- 转写需将 ECHOLOOP_ASR_PYTHON 指向实际解释器，代码中的备用路径是特定 Windows 机器路径。ECHOLOOP_ASR_MODEL 默认 openai/whisper-small。可用 ECHOLOOP_ASR_SCRIPT 和 ECHOLOOP_WORD_ALIGN_SCRIPT 指定 tools 下两份脚本。按脚本准备 NumPy、PyTorch、Transformers、torchaudio 和模型缓存。未下载模型或验证离线推理。

## 本地检查

- Node 24.22.3、pnpm 11.25.0。pnpm 11 首次安装提示 esbuild 构建脚本未获批准，工作区明确禁用该安装脚本，使用平台二进制。锁文件安装、8 项 Vitest、lint、typecheck 和 Vite 生产构建通过。用其他平台打包时复核原生依赖。
- Python 规格检查通过，13 份规格、224 条需求、117 个验收编号。严格编号扫描失败，仅匹配 18 个，另 99 个未匹配。扫描包含代码文本和手测登记，不衡量代码覆盖率或实际执行结果。优先补 PLY（14）、ORL（11）、DCT/SEG/SUB（各 10）的对应关系。
- **扫描器有漏报**。tools/check-at-coverage 在编号结尾用了单词边界，数字与下划线之间没有该边界。例如 Rust 测试 `at_dct_001_tokenizes_contractions_dashes_numbers_and_abbreviations` 实际通过，AT-DCT-001 仍在未匹配列表。对同一提交的已跟踪源文件做只读对照，将末尾边界改为负向前瞻 `(?![a-z0-9])` 后可匹配 48/117。组合编号仍可能漏报，注释也可能误报。建议先给扫描器补样例，再按需求逐条核对断言。以上分模块数字仅描述原脚本输出。
- Rust 使用本机 stable（rustc 1.100.1，与仓库指定版本一致）。fmt 通过，工作区测试 76 项通过、0 失败、0 忽略，生成的 bindings.ts 无差异。已覆盖 WAV + LRC、峰值、分句操作、复读、听写会话恢复、跟读结果落库、课件往返等。实际声卡和麦克风仍需按[手测清单](manual-tests.md)验证。
- Clippy 全工作区全目标（-D warnings）通过，cargo build -p echoloop-desktop 开发构建成功。未运行桌面交互、安装包或跨平台测试。

## T-101b 缓存复用复测

T-101a、T-103a 已分别处理缓存原地覆盖和设备初始化错误提示。T-101b 增加 PCM 与峰值复用校验。初次导入、旧缓存升级或检出损坏时仍会解码或重新计算波形。见 [ADR-0002](../01-architecture/adr/0002-verified-pcm-reuse.md)。

在仓库根目录执行以下命令。默认使用 30 分钟单声道 WAV，另有 30 和 60 分钟的静音 MP3，均带每三秒一句的合成 LRC。也可将参数换成本地媒体路径。每次运行使用临时数据库和空缓存，退出后自动清理。

```sh
cargo build --workspace --example open_media_bench --locked
target/debug/examples/open_media_bench
target/debug/examples/open_media_bench --mp3-30
target/debug/examples/open_media_bench --mp3-60
```

macOS arm64，开发构建，记录 AppService::open_media 返回耗时。第 0 轮为空应用缓存，第 1 至 5 轮为同一进程重新打开，不清理 OS 文件缓存。未计入声卡、WebView、生成样本的时间。不能据此推断真实语音自动断句或首次出声速度。

| 样本 | 初次打开 ms | 重开 5 次 ms | 重开中位数 ms |
|---|---:|---|---:|
| WAV 30 分钟 | 3153 | 163 / 157 / 154 / 154 / 154 | 154 |
| MP3 30 分钟 | 2728 | 102 / 101 / 100 / 100 / 99 | 100 |
| MP3 60 分钟 | 5760 | 194 / 193 / 194 / 195 / 196 | 194 |

以上数据在桌面构建结束后单独测量。60 分钟 MP3 首次打开仍超过 ARCH §6 的 1 秒预算。后续应将首段解码和可播放状态提前，峰值及分句按需在后台完成。
