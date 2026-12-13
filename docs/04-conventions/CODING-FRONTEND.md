# CODING-FRONTEND — 前端编码规约

## 1. 基础

- TypeScript `strict: true`、`noUncheckedIndexedAccess: true`、`exactOptionalPropertyTypes: true`；禁止 `any`（必要时 `unknown` + 类型守卫）。
- 包管理 pnpm；ESLint（typescript-eslint strict + react-hooks）+ Prettier。
- React 函数组件 + Hooks；不使用 class 组件。

## 2. 分层

```
features/<feature>/
  components/     纯展示组件，props 进、回调出，不直接调用 command
  hooks/          useXxx：封装 command 调用与事件订阅
  store.ts        该功能的 Zustand slice（只放 UI 状态）
  index.ts        对外导出
```

- **业务规则不写在前端**：比对、计分、断句、复读调度、字幕解析都通过 command 调 Rust。前端只做展示、输入收集、动画。
- 调用 Rust 只能通过生成的 `bindings.ts`；禁止手写 `invoke('xxx')` 字符串。
- 事件订阅统一用 `useTauriEvent(name, handler)` hook，组件卸载时自动取消。
- 高频事件（`PlaybackTick`、`RecordingLevel`）不进 React state：写入 ref 或外部 store，由 Canvas 绘制循环读取，避免整树重渲染。

## 3. 波形组件（`packages/waveform`）

- Canvas 2D 绘制；按 `devicePixelRatio` 缩放；只绘制可视区域。
- 峰值数据按缩放级别从 `el://peaks/...` 取对应分辨率，缓存为 `Int16Array`。
- 组件把原始鼠标事件识别成**语义事件**再上抛：`onSegmentClick({segmentId, at, button, highlighted})`、`onSplitRequest(at)`、`onBoundaryDrag({segmentId, edge, to, phase})`、`onRegionDrag({from,to})` 等；修饰键解析使用 `packages/keymap` 的 `Mod` 定义。
- 播放头用 `requestAnimationFrame` 插值，tick 到达时校正（见 ARCHITECTURE §2）。
- 必须提供 Storybook（或等价的 playground 页面）展示各交互状态，便于手测。

## 4. 状态管理

- Zustand：每个功能一个 slice；跨功能共享只放在 `stores/session.ts`（当前工作区、当前句、复读方式）。
- 从 Rust 读取的数据视为缓存，以事件（`SegmentsUpdated` 等）为失效信号刷新，不做乐观本地修改（编辑类操作等待 Rust 返回新列表）。

## 5. i18n 与文案

- i18next；键名 `feature.section.item`；`zh-CN` 为源语言，`en` 同步维护。
- 禁止在组件中硬编码可见文字（包括 `title`、`aria-label`、toast）。
- 数字、时间格式用 `Intl`；时长显示统一 `mm:ss.mmm`（编辑场景）或 `mm:ss`（展示场景）。

## 6. 可访问性

- 所有交互可用键盘完成；焦点可见（自定义 focus ring）。
- 图标按钮必须有 `aria-label`；状态颜色必须同时有形状/文字区分。
- 支持系统"减少动态效果"设置。

## 7. 测试

- 组件与 hooks：Vitest + Testing Library；mock `bindings.ts`。
- 键位：`packages/keymap` 的作用域解析、冲突检测必须单测（覆盖 SPEC-KEY 的 AT）。
- E2E 见 TESTING.md。
