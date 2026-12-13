# Aboboo Next (working title)

独立实现的本地优先语言精听工作台。非 Aboboo 官方项目，未使用其专有代码或资源。

## 启动

要求 Node.js 22（建议）。

```sh
npm ci
npm run dev
npm test
npm run build
```

浏览器中导入本地音频或视频。当前版本包含播放、波形、拖动设置复读区间、变速保音调（依赖浏览器支持）、快捷键与临时听写草稿。没有上传文件。此版本是浏览器内核验证，不是完整桌面版。波形采用整文件解码，尚不适合超长音频；循环使用浏览器时钟，非采样级精度。

下一阶段：真实媒体兼容性测试、长音频分块、精确循环、字幕时间轴，然后接入 Tauri 2、SQLite 与本地 ASR。

## 文档
- [开发规约](AGENTS.md)
- [产品与验收计划](docs/ROADMAP.md)

项目暂为私有，许可证待定。外部依赖遵循各自许可证。

## Windows 本地验收

使用 Node.js 22、Git、Chrome 与 PATH 中的 FFmpeg（仅测试夹具生成）。在当前集成候选分支 `feature/acceptance-gate` 上运行：

```powershell
npm.cmd ci
npm.cmd test
npm.cmd run build
npx.cmd playwright install chrome
ffmpeg -version
npm.cmd run test:e2e
npm.cmd run dev -- --host 127.0.0.1 --port 5173 --strictPort
```

端到端测试会自行启动 4173 端口的服务。开发服务默认仅绑定本机。测试使用生成媒体，不上传用户文件。Chrome 通过不代表 WebView2 或 Windows 安装包已验收。参见 [验收证据](docs/ACCEPTANCE.md)。
