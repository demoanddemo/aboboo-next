# GIT-WORKFLOW — 分支、提交与 PR

## 1. 分支

- 主干开发：`main` 始终可发布；功能分支短命（≤ 3 天）。
- 命名：`feat/T-123-short-desc`、`fix/T-123-...`、`spec/...`（只改规格）、`chore/...`。

## 2. 提交信息（Conventional Commits）

```
<type>(<scope>): <摘要，≤ 72 字符>

<正文：为什么改、怎么改；引用需求 ID 与任务 ID>

Refs: T-123, PLY-041, AT-PLY-004
```

- type：`feat` `fix` `perf` `refactor` `test` `docs` `build` `ci` `chore` `spec`
- scope：crate 名去掉 `el-` 前缀（`repeat`、`dsp`、`dictation`）或前端功能名（`ui-dictation`）。
- 每个提交可编译、测试通过；不提交生成的大文件与模型文件。

## 3. PR 规则

- 一个 PR 对应一个 ROADMAP 任务；标题 `T-123: <摘要>`，改规格的加 `[spec]` 前缀。
- 必须通过 CI；至少一次审阅（人或 `spec-reviewer` 子代理 + 人最终确认）。
- 合并方式：squash merge，合并信息保留 `Refs:` 行。

## 4. PR 描述模板

```markdown
## 任务
T-xxx：<标题>

## 实现的需求
- PLY-041、PLY-042 …

## 验收用例
- [x] AT-PLY-004 — 测试 `at_ply_004_listening_plan_times_two`
- [ ] AT-PLY-013 — 手测（原因：需要真实声卡），结果：…

## 设计说明
（关键取舍；偏离规格之处及对应 QUESTIONS 编号）

## 新增依赖
| 名称 | 版本 | 许可证 | 用途 |

## 自检
- [ ] fmt / clippy / lint / typecheck 零警告
- [ ] 文档、CHANGELOG、ROADMAP 已更新
- [ ] 数据库/课件格式变更有迁移与测试
- [ ] 性能相关改动附基准
```

## 5. 版本与发布

- 语义化版本；`CHANGELOG.md` 使用 Keep a Changelog 格式，PR 合并时写入 `Unreleased`。
- 打 tag `vX.Y.Z` 触发三平台打包与签名；更新器清单由发布流程生成。
