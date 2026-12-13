# CODING-RUST — Rust 编码规约

## 1. 工具链与 lint

- `rust-toolchain.toml` 钉死 stable 版本；升级单独提 PR。edition 2021（全仓统一升级到 2024 时写 ADR）。
- workspace 级 lint（`Cargo.toml [workspace.lints]`）：
  - `rust`: `unsafe_code = "deny"`（`el-ffi-stretch`、`el-engine` 的平台层可在模块级 `#![allow(unsafe_code)]`，每个 `unsafe` 块必须有 `// SAFETY:` 注释）
  - `clippy`: `all = deny`、`pedantic = warn`，并明确放行 `module_name_repetitions`、`must_use_candidate`
  - `clippy::unwrap_used = deny`、`clippy::expect_used = warn`（测试代码除外）
  - `missing_docs = warn`（纯领域 crate 的公共 API）
- `cargo fmt` 默认配置，不加自定义规则。

## 2. 领域建模

- 单位必须用新类型：`Ms(i64)`、`Frames(u64)`、`SampleRate(u32)`、`Db(f32)`、`Semitones(f32)`；禁止裸 `i64`/`f64` 在函数签名中表示时间。
- ID 用新类型包装 ULID：`SegmentId`、`WorkspaceId`…
- 用枚举表达状态，禁止"bool + Option 组合"表示多状态。
- 纯领域 crate（`el-model`、`el-repeat`、`el-dsp`、`el-subtitle`、`el-dictation`、`el-textkit`）禁止：文件/网络 IO、线程、`std::time::Instant::now()`、全局可变状态、日志以外的副作用。时间与随机数由调用方注入（`seed: u64`）。
- 公共结构体对外序列化统一 `#[serde(rename_all = "camelCase")]`；需要导出到前端的类型加 `#[derive(specta::Type)]`。

## 3. 错误处理

- 库：`thiserror` 定义错误枚举，变体带足够上下文（文件路径、行号、字段名）。
- `el-app` 与 `src-tauri`：可用 `anyhow` 组织内部流程，但跨 IPC 边界必须转换为 `AppError { code, message_key, detail }`。
- 禁止吞掉错误（`let _ = result;`）——确实需要忽略时写注释说明。
- 禁止在非测试代码中 `panic!` 处理可预期错误；不变式破坏用 `debug_assert!` + 返回错误。

## 4. 实时音频代码（`el-engine`）

- 回调函数内：不分配（不 `Vec::push`、不 `Box::new`、不 `String`）、不加锁（不 `Mutex`）、不阻塞、不打日志、不 panic。
- 线程间通信：`rtrb` 无锁 SPSC 环形缓冲传命令与事件；共享标量用原子量。
- 预分配：回调使用的缓冲区在启动/改参数时于非实时线程分配好。
- 用 `assert_no_alloc`（debug 构建）包裹回调，CI 中开启以捕捉回归。
- 变速处理在实时线程内进行时，必须满足最坏情况耗时 < 回调周期的 50%（基准测试覆盖）。

## 5. 并发与异步

- Tauri command 中执行超过 16ms 的工作必须放到 `tokio::task::spawn_blocking` 或分析线程池，不得阻塞 IPC 线程。
- 长任务实现 `CancelToken` 检查（至少每 50ms 检查一次）。
- 数据库：单写者模式；写操作经 DB 线程串行执行，读可并发（WAL 模式）。

## 6. 性能

- 热路径（峰值计算、断句、DTW、比对）必须有 `criterion` 基准，放在 `benches/`；PR 若使基准退化 > 10% 需说明。
- 大数组处理优先迭代器与切片，避免逐元素 `clone`；必要时用 `rayon` 并行，但纯领域 crate 默认单线程（并行由上层决定）。

## 7. 测试

- 单测与实现同文件 `#[cfg(test)] mod tests`；集成测试放 `tests/`。
- 测试名包含验收 ID：`fn at_seg_003_noise_bursts_respected()`。
- 解析器、比对、状态机必须有 `proptest` 属性测试。
- 浮点比较用相对/绝对容差辅助函数，禁止 `==`。
- 快照测试用 `insta`（JSON 快照），快照文件随 PR 审阅。

## 8. 依赖

- 新增依赖前检查：许可证（白名单见 AGENTS §3.8）、维护活跃度、是否已有等价依赖。PR 中列出依赖名、版本、许可证。
- 用 `cargo deny` 在 CI 检查许可证与安全公告；`deny.toml` 中的白名单与 LEGAL 文档同步。
- 版本统一在 `[workspace.dependencies]` 声明。

## 9. 日志

- 使用 `tracing`；级别：`error` 用户可见失败、`warn` 可恢复异常、`info` 生命周期事件、`debug` 诊断。
- 日志中不得写入用户输入的听写文本、录音内容、完整文件路径以外的个人信息。
