import regexLicense from "./regex-license.json";
import { version } from "../../../package.json";
import {
  detectConflicts,
  eventToKeyStroke,
  getDefaultBindings,
  type KeyBinding,
  type KeyStroke,
} from "@echoloop/keymap";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AI_PRESETS,
  formatAiError,
  loadAiConfig,
  saveAiConfig,
  testAiConnection,
  type AiConfig,
} from "../ai/aiClient.js";

interface SettingsPanelProps {
  bindings: KeyBinding[];
  onChangeBindings: (next: KeyBinding[]) => void;
}

function formatStroke(s: KeyStroke): string {
  const parts: string[] = [];
  if (s.mod) parts.push("Mod");
  if (s.alt) parts.push("Alt");
  if (s.shift) parts.push("Shift");
  parts.push(s.code);
  return parts.join("+");
}

const THIRD_PARTY_LICENSES = [
  { name: "Tauri 2", license: "MIT OR Apache-2.0", purpose: "Desktop shell & IPC" },
  { name: "React 19", license: "MIT", purpose: "UI rendering" },
  { name: "Symphonia", license: "MPL-2.0", purpose: "Audio decoding (MP3/FLAC/OGG/AAC)" },
  { name: "Signalsmith Stretch", license: "MIT", purpose: "Pitch-preserving time-stretch" },
  { name: "cpal / rtrb", license: "Apache-2.0 / MIT", purpose: "Cross-platform audio I/O & lock-free ring buffer" },
  { name: "rusqlite (SQLite)", license: "MIT (Public Domain)", purpose: "Local persistence & dictionary DB" },
  { name: "Tailwind CSS / Vite", license: "MIT", purpose: "Styling & frontend bundler" },
];

export function SettingsPanel({ bindings, onChangeBindings }: SettingsPanelProps) {
  const { t } = useTranslation();
  const [capturingId, setCapturingId] = useState<string | null>(null);
  const [conflictMsg, setConflictMsg] = useState<string | null>(null);
  const [ioStatus, setIoStatus] = useState<string | null>(null);
  const [aiCfg, setAiCfg] = useState<AiConfig>(() => loadAiConfig());
  const [showApiKey, setShowApiKey] = useState(false);
  const [aiStatus, setAiStatus] = useState<string | null>(null);
  const [aiTesting, setAiTesting] = useState(false);
  const [azureKey, setAzureKey] = useState<string>(() => {
    try {
      return window.localStorage.getItem("echoloop.azure.key") ?? "";
    } catch {
      return "";
    }
  });
  const [azureRegion, setAzureRegion] = useState<string>(() => {
    try {
      return window.localStorage.getItem("echoloop.azure.region") ?? "eastus";
    } catch {
      return "eastus";
    }
  });
  const [azureStatus, setAzureStatus] = useState<string | null>(null);

  const isMac =
    typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.userAgent);

  const handleCaptureKeyDown = (
    e: React.KeyboardEvent<HTMLButtonElement>,
    target: KeyBinding,
  ): void => {
    e.preventDefault();
    e.stopPropagation();
    if (["ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight"].includes(e.code)) {
      return;
    }
    if (e.code === "Escape") {
      setCapturingId(null);
      setConflictMsg(null);
      return;
    }

    const stroke = eventToKeyStroke(
      {
        code: e.code,
        ctrlKey: e.ctrlKey,
        metaKey: e.metaKey,
        altKey: e.altKey,
        shiftKey: e.shiftKey,
      },
      isMac,
    );
    const conflicts = detectConflicts(target.scope, stroke, bindings, target.id);
    if (conflicts.length > 0) {
      const first = conflicts[0];
      setConflictMsg(
        t("settings.conflictWarn", {
          stroke: formatStroke(stroke),
          other: first?.bindingId ?? "",
          scope: first?.scope ?? "",
        }),
      );
      return;
    }

    setConflictMsg(null);
    setCapturingId(null);
    onChangeBindings(
      bindings.map((b) => (b.id === target.id ? { ...b, keys: [stroke] } : b)),
    );
  };

  const handleExportJson = (): void => {
    const json = JSON.stringify(bindings, null, 2);
    void navigator.clipboard.writeText(json);
    setIoStatus(t("settings.exportedClipboard"));
  };

  const handleImportJson = (): void => {
    const raw = window.prompt(t("settings.importPrompt"));
    if (raw === null || raw.trim().length === 0) return;
    try {
      const parsed = JSON.parse(raw) as KeyBinding[];
      if (!Array.isArray(parsed)) throw new Error("invalid");
      onChangeBindings(parsed);
      setIoStatus(t("settings.importedOk"));
    } catch {
      setIoStatus(t("settings.importFailed"));
    }
  };

  const handleReset = (): void => {
    onChangeBindings(getDefaultBindings());
    setConflictMsg(null);
    setIoStatus(t("settings.resetDone"));
  };

  return (
    <div className="flex flex-col gap-4">
      {/* Unified AI Model Config (v0.3.0) */}
      <section className="flex flex-col gap-3 rounded-lg border border-sky-900/50 bg-zinc-900/70 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-sm font-semibold text-zinc-100">AI 模型配置中心（OpenAI 兼容 / 本地 Ollama）</h2>
            <p className="text-xs text-zinc-400">
              一次配置即可在「句乐部 AI 句子精讲」「口语 AI 发音私教」「AI 重音连读标注」中通用。
            </p>
          </div>
          <div className="flex flex-wrap gap-1.5 text-xs">
            {AI_PRESETS.map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => {
                  const next: AiConfig = {
                    baseUrl: p.baseUrl,
                    apiKey: p.needsKey ? aiCfg.apiKey : "",
                    model: p.model,
                  };
                  setAiCfg(next);
                  saveAiConfig(next);
                  setAiStatus(`已切换预设：${p.label}`);
                }}
                className="rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-zinc-300 hover:border-sky-500 hover:text-sky-300"
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>

        <div className="grid gap-3 text-xs sm:grid-cols-3">
          <label className="flex flex-col gap-1 text-zinc-300">
            <span>API Base URL</span>
            <input
              type="text"
              value={aiCfg.baseUrl}
              onChange={(e) => {
                setAiCfg({ ...aiCfg, baseUrl: e.target.value });
              }}
              placeholder="https://api.deepseek.com/v1"
              className="rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 text-zinc-100 focus:border-sky-500 focus:outline-none"
            />
          </label>
          <label className="flex flex-col gap-1 text-zinc-300">
            <span>模型名称（Model）</span>
            <input
              type="text"
              value={aiCfg.model}
              onChange={(e) => {
                setAiCfg({ ...aiCfg, model: e.target.value });
              }}
              placeholder="deepseek-chat / qwen2.5:7b"
              className="rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 text-zinc-100 focus:border-sky-500 focus:outline-none"
            />
          </label>
          <label className="flex flex-col gap-1 text-zinc-300">
            <span>API Key（本地 Ollama 可留空）</span>
            <div className="flex gap-1">
              <input
                type={showApiKey ? "text" : "password"}
                value={aiCfg.apiKey}
                onChange={(e) => {
                  setAiCfg({ ...aiCfg, apiKey: e.target.value });
                }}
                placeholder="sk-..."
                className="flex-1 rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 text-zinc-100 focus:border-sky-500 focus:outline-none"
              />
              <button
                type="button"
                onClick={() => {
                  setShowApiKey((v) => !v);
                }}
                className="rounded border border-zinc-700 px-2 text-zinc-400 hover:bg-zinc-800"
              >
                {showApiKey ? "隐藏" : "显示"}
              </button>
            </div>
          </label>
        </div>

        <div className="flex flex-wrap items-center gap-2 text-xs">
          <button
            type="button"
            onClick={() => {
              saveAiConfig(aiCfg);
              setAiStatus("AI 配置已保存到本地。");
            }}
            className="rounded bg-sky-600 px-3 py-1.5 font-medium text-white hover:bg-sky-500"
          >
            保存配置
          </button>
          <button
            type="button"
            disabled={aiTesting}
            onClick={() => {
              saveAiConfig(aiCfg);
              setAiTesting(true);
              setAiStatus("正在测试连接...");
              void testAiConnection(aiCfg)
                .then((reply) => {
                  setAiStatus(`✓ 连接成功，模型响应：${reply}`);
                })
                .catch((err: unknown) => {
                  setAiStatus(`× 连接失败：${formatAiError(err)}`);
                })
                .finally(() => {
                  setAiTesting(false);
                });
            }}
            className="rounded border border-emerald-700 px-3 py-1.5 text-emerald-300 hover:bg-emerald-950/40 disabled:opacity-40"
          >
            {aiTesting ? "测试中..." : "测试连接"}
          </button>
          {aiStatus !== null && <span className="text-zinc-300">{aiStatus}</span>}
        </div>

        <div className="mt-2 border-t border-zinc-800 pt-3">
          <div className="mb-2 text-xs font-semibold text-zinc-200">
            Azure 口语云评测配置（可选档 C · Pronunciation Assessment）
          </div>
          <div className="grid gap-2 text-xs sm:grid-cols-3">
            <label className="flex flex-col gap-1 text-zinc-400">
              <span>Azure Speech Key</span>
              <input
                type={showApiKey ? "text" : "password"}
                value={azureKey}
                onChange={(e) => {
                  setAzureKey(e.target.value);
                }}
                placeholder="可选：填入 Azure 语音密钥"
                className="rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 text-zinc-100"
              />
            </label>
            <label className="flex flex-col gap-1 text-zinc-400">
              <span>Region（区域）</span>
              <input
                type="text"
                value={azureRegion}
                onChange={(e) => {
                  setAzureRegion(e.target.value);
                }}
                placeholder="eastus / eastasia"
                className="rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 text-zinc-100"
              />
            </label>
            <div className="flex items-end gap-2">
              <button
                type="button"
                onClick={() => {
                  try {
                    window.localStorage.setItem("echoloop.azure.key", azureKey.trim());
                    window.localStorage.setItem("echoloop.azure.region", azureRegion.trim());
                  } catch {
                    // ignore
                  }
                  setAzureStatus("Azure 语音配置已保存。");
                }}
                className="rounded bg-emerald-600 px-3 py-1.5 font-medium text-white hover:bg-emerald-500"
              >
                保存 Azure 配置
              </button>
              {azureStatus !== null && <span className="text-emerald-400">{azureStatus}</span>}
            </div>
          </div>
        </div>
      </section>

      {/* Keymap Settings (T-307) */}
      <section className="flex flex-col gap-3 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-zinc-200">{t("settings.keymapTitle")}</h2>
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <button
              type="button"
              onClick={handleExportJson}
              className="rounded border border-zinc-700 px-2.5 py-1 text-zinc-200 hover:bg-zinc-800"
            >
              {t("settings.exportKeymap")}
            </button>
            <button
              type="button"
              onClick={handleImportJson}
              className="rounded border border-zinc-700 px-2.5 py-1 text-zinc-200 hover:bg-zinc-800"
            >
              {t("settings.importKeymap")}
            </button>
            <button
              type="button"
              onClick={handleReset}
              className="rounded border border-amber-700/70 px-2.5 py-1 text-amber-300 hover:bg-amber-950/40"
            >
              {t("settings.resetKeymap")}
            </button>
          </div>
        </div>

        {conflictMsg !== null && (
          <p className="rounded border border-amber-700 bg-amber-950/40 px-3 py-1.5 text-xs text-amber-300">
            {conflictMsg}
          </p>
        )}
        {ioStatus !== null && <p className="text-xs text-emerald-400">{ioStatus}</p>}

        <div className="max-h-72 overflow-y-auto rounded border border-zinc-800">
          <table className="w-full text-left text-xs">
            <thead className="sticky top-0 bg-zinc-950 text-zinc-400">
              <tr>
                <th className="px-3 py-2">{t("settings.colAction")}</th>
                <th className="px-3 py-2">{t("settings.colScope")}</th>
                <th className="px-3 py-2">{t("settings.colShortcut")}</th>
                <th className="px-3 py-2 text-right">{t("settings.colEdit")}</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-zinc-800/70">
              {bindings.map((b) => {
                const isCap = capturingId === b.id;
                return (
                  <tr key={`${b.scope}-${b.id}`} className="hover:bg-zinc-800/40">
                    <td className="px-3 py-2 font-mono text-zinc-200">{b.id}</td>
                    <td className="px-3 py-2 text-zinc-400">{b.scope}</td>
                    <td className="px-3 py-2 font-mono text-sky-300">
                      {b.keys.map(formatStroke).join(", ")}
                    </td>
                    <td className="px-3 py-2 text-right">
                      <button
                        type="button"
                        onClick={() => {
                          setCapturingId(isCap ? null : b.id);
                          setConflictMsg(null);
                        }}
                        onKeyDown={(e) => {
                          if (isCap) handleCaptureKeyDown(e, b);
                        }}
                        className={`rounded px-2.5 py-1 text-xs ${
                          isCap
                            ? "bg-rose-600 text-white"
                            : "border border-zinc-700 text-zinc-300 hover:bg-zinc-800"
                        }`}
                      >
                        {isCap ? t("settings.pressKey") : t("settings.rebind")}
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </section>

      {/* About & Open Source Licenses (T-805) */}
      <section className="flex flex-col gap-3 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold text-zinc-200">{t("settings.aboutTitle")}</h2>
          <span className="font-mono text-xs text-zinc-400">EchoLoop v{version}</span>
        </div>
        <p className="text-xs text-zinc-400">{t("settings.aboutDesc")}</p>
        <div className="overflow-x-auto rounded border border-zinc-800">
          <table className="w-full text-left text-xs">
            <thead className="bg-zinc-950 text-zinc-400">
              <tr>
                <th className="px-3 py-2">{t("settings.pkgName")}</th>
                <th className="px-3 py-2">{t("settings.pkgLicense")}</th>
                <th className="px-3 py-2">{t("settings.pkgPurpose")}</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-zinc-800/70">
              <tr>
                <td className="px-3 py-1.5">regex 1.13.2</td>
                <td className="px-3 py-1.5 text-emerald-400">
                  <details><summary className="cursor-pointer">MIT</summary>
                    <pre className="whitespace-pre-wrap text-xs">{regexLicense.join("\n")}</pre>
                  </details>
                </td>
                <td className="px-3 py-1.5">{t("search.title")}</td>
              </tr>
              {THIRD_PARTY_LICENSES.map((item) => (
                <tr key={item.name}>
                  <td className="px-3 py-1.5 font-medium text-zinc-200">{item.name}</td>
                  <td className="px-3 py-1.5 font-mono text-emerald-400">{item.license}</td>
                  <td className="px-3 py-1.5 text-zinc-400">{item.purpose}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
