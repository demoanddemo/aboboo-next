# TESTING — 测试规约

## 1. 测试金字塔

| 层 | 工具 | 覆盖对象 | 要求 |
|---|---|---|---|
| 单元 | `cargo test`、Vitest | 纯领域 crate、前端 hooks/组件 | 纯领域 crate 行覆盖率 ≥ 85%（`cargo llvm-cov`） |
| 属性 | proptest | 解析器、比对、SegmentList 操作、复读状态机 | 每个模块至少一个不变式测试 |
| 基准 | criterion | 断句、峰值、比对、DTW、评分 | 预算见 ARCHITECTURE §6 |
| 集成 | `tests/` | el-app 用例、课件读写、数据库迁移、离线渲染 | 不依赖真实音频设备 |
| 端到端 | WebdriverIO + tauri-driver（Windows、Linux） | 关键用户流程 | 每个里程碑末至少 1 条主流程 |
| 手测 | 清单 | 真实设备音频、录音、视频同步、macOS | PR 中勾选 |

## 2. 验收用例映射

- 每个 SPEC 中的 `AT-xxx` 必须在代码中有对应测试，测试名包含小写 ID（`at_ply_004_...`）；无法自动化的写入 `docs/05-plan/manual-tests.md` 并注明原因。
- CI 运行 `tools/check-at-coverage`：扫描 SPEC 中所有 AT ID 与测试名，输出未覆盖列表；里程碑结束时未覆盖列表必须为空（手测项除外）。

## 3. 测试音频 fixtures

`fixtures/` 目录：

```
fixtures/
  synthetic/     由 el-tools 生成，不入库（CI 中生成），确定性种子
  speech/        真人语音短片段（≤ 60s）+ 金标准断句 *.gold.json + 文本
  subtitles/     各格式与各编码的字幕样例（含损坏样例）
  courseware/    合法/非法 .ecw 样例
  LICENSES.md    每个非合成文件的来源与许可证
```

- 合成信号（`el-tools fixtures`）：正弦、白/粉噪声爆发、指定间隔静音、带杂音的停顿、阶梯音量、扫频；参数写在文件名或旁边的 JSON 中。
- 真人语音只使用**公有领域或 CC0/CC-BY** 素材（如 LibriVox 公有领域录音），或项目成员自录并声明授权；**禁止**使用考试真题音频、影视片段等受版权保护内容。
- 金标准断句由人工在本应用中标注后导出，标注规范：断点放在停顿中点，句内停顿 < 250ms 不断。

## 4. 音频相关测试技巧

- 复读与引擎时序：`el-repeat` 用虚拟时钟驱动；`el-engine` 提供离线渲染后端（不打开声卡，把输出写入缓冲区），用它验证 PLY-004 的采样级精度。
- 变速不变调：对正弦输入做 FFT 或自相关测基频。
- 评分：用"原音对原音""原音变调""原音变速""白噪声"等构造输入，验证分数单调性，而不是写死具体分值（档 A 的真人 fixture 除外）。

## 5. CI

- 平台矩阵：`windows-latest`、`macos-latest`、`ubuntu-22.04`。
- 步骤：fmt → clippy → cargo deny → 单测/属性/集成 → 前端 lint/typecheck/test → AT 覆盖检查 → 打包（仅 main 分支与 tag）。
- 基准只在打 `perf` 标签的 PR 和每晚任务中运行，结果存档对比。
- 测试不得访问网络；需要模型的测试在模型缺失时 `#[ignore]` 并在每晚任务中下载后运行。
