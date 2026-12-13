# 任务卡模板

> 给 agent 派发任务时复制此模板。ROADMAP 中的一行即可视为简版任务卡；复杂任务按此展开。

```markdown
## T-xxx：<标题>

**目标**：一句话说明完成后用户/开发者能做什么。

**规格**：SPEC-xxx 的 <ID 列表>；相关术语见 GLOSSARY。

**验收**：
- AT-xxx-001 …
- AT-xxx-002 …
- 手测：…

**范围内**：
- …

**范围外**（不要做）：
- …

**涉及位置**：crates/el-xxx、apps/desktop/src/features/xxx

**依赖**：T-yyy（已完成）

**注意事项**：
- 性能预算 / 许可证 / 平台差异 / 已知坑

**完成后**：更新 ROADMAP 状态、CHANGELOG、相关文档。
```
