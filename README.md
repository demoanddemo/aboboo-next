# EchoLoop

本地优先的桌面外语学习工作台。围绕音频波形与句子，提供逐句复读、断句编辑、听写校对、录音跟读和课件工具。独立实现，遵循[开发规约](AGENTS.md)和[资源使用约定](docs/06-legal/CLEAN-ROOM-AND-LICENSES.md)。

## 开发运行

从仓库根目录执行。需要 Node.js、pnpm、Rust（见 `rust-toolchain.toml`）和 Tauri 2 的系统构建环境。macOS arm64 上验证前端使用 Node 24.22.3、pnpm 11.25.0。使用能加载 Rollup 原生模块的独立 Node。

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
```

`pnpm dev` 只启动 Vite。文件选择、波形数据、播放与存储依赖 Tauri。可用 `cargo run -p el-tools -- fixtures` 生成测试音频。

- 常规解码使用 Symphonia，失败后尝试 PATH 中的 ffmpeg。
- 查词需要数据目录中的 `dict.db`。转写和词级对齐另需 Python、模型与脚本，见[接手记录](docs/05-plan/HANDOVER.md)。
- `pnpm build` 构建前端。完整桌面打包使用 `pnpm tauri build`。

## 自定义复读

打开带分句的音频，在「标记式」或「框选区间」下选择「新建」，也可选择现有方案后点击「编辑方案」。内置方案只能另存为副本。自定义方案可改名、复制或删除。

例如添加三遍，语速依次填 70、85、100，前两遍隐藏字幕，最后一遍显示原文和译文。停顿可以填固定毫秒数，也可设为句长的倍数。语速和音量留空会沿用工具栏设置，音量 0 表示静音。点击「保存并使用」，再选 2 轮，每句或选区将播放 6 遍。

方案库在本机共用，修改同一方案会影响其他引用它的音频。每份音频分别记住上次选择和轮数。删除方案后，原来使用它的工作区恢复为单遍精听。

## 开发检查

```sh
cargo fmt --all --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets -- -D warnings
pnpm test && pnpm lint && pnpm typecheck && pnpm build
python3 tools/spec-lint.py
node tools/check-at-coverage --strict
```

IPC 以 Rust 定义为准。改动后运行 `pnpm gen:bindings` 并检查生成差异，勿手改 `bindings.ts`。严格验收编号检查存在历史缺口，详见接手记录。

## 项目资料

[产品目标](docs/00-product/PRD.md) · [架构](docs/01-architecture/ARCHITECTURE.md) · [数据模型](docs/02-domain/DATA-MODEL.md) · [功能规格](docs/03-specs/) · [当前路线图](docs/05-plan/ROADMAP.md) · [手测清单](docs/05-plan/manual-tests.md)

项目暂为私有，发布许可待确认。外部依赖遵循各自许可证。
