# Changelog

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循语义化版本。

## [Unreleased]

### Added
- T-004：Windows、Linux、macOS 桌面 CI，锁定依赖构建、Windows MSI/NSIS 候选包及 SHA-256 校验、Rust 依赖许可证检查。
- 开发规约与功能规格初版（AGENTS.md、docs/）。
- 功能逐项打磨指导 `docs/05-plan/POLISH-GUIDE.md`、`tools/spec-lint.py` 与 `/polish` 命令。
- 完成全部 7 轮规格打磨（`PLY-KEY`、`SEG`、`DCT-DIAG`、`ORL`、`LIB`、`DIC-CWE-EXP-MKS`、全局收口），新增 `SPEC-DIAG` 与 `ADR-0001`，全仓 `spec-lint.py` 0 错误 0 警告。
