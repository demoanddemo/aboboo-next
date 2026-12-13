---
description: 按 POLISH-GUIDE 打磨一个功能单元的规格
argument-hint: <单元，如 PLY-KEY、SEG、DCT-DIAG>
---

读 `AGENTS.md` 与 `docs/05-plan/POLISH-GUIDE.md`，然后打磨单元：$ARGUMENTS

- 若 `docs/05-plan/polish/$ARGUMENTS.md` 不存在或状态为"待决策"：执行工作流第 1–3 步（盘点 → 写决策单 → 向我提问），然后停下等待我的回答。在我回答前不要修改任何需求条目、默认值或验收用例。
- 若决策单状态为"已决策"：从第 4 步继续，执行到第 7 步收尾。
- 若 `tools/spec-lint.py` 不存在，先按 POLISH-GUIDE §7 实现它。
