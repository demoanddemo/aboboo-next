import { commands, type WordScoreViewDto } from "../../bindings.js";

export interface AiConfig {
  baseUrl: string;
  apiKey: string;
  model: string;
}

export interface AiPreset {
  id: string;
  label: string;
  baseUrl: string;
  model: string;
  needsKey: boolean;
}

export const AI_PRESETS: readonly AiPreset[] = [
  {
    id: "deepseek",
    label: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
    needsKey: true,
  },
  {
    id: "ollama",
    label: "本地 Ollama",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "qwen2.5:7b",
    needsKey: false,
  },
  {
    id: "openai",
    label: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o-mini",
    needsKey: true,
  },
  {
    id: "gemini",
    label: "Gemini (OpenAI 兼容)",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    model: "gemini-2.5-flash",
    needsKey: true,
  },
];

const STORAGE_KEY = "echoloop.ai.config";

export function loadAiConfig(): AiConfig {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (raw !== null) {
      const parsed = JSON.parse(raw) as Partial<AiConfig>;
      return {
        baseUrl: typeof parsed.baseUrl === "string" ? parsed.baseUrl : "https://api.deepseek.com/v1",
        apiKey: typeof parsed.apiKey === "string" ? parsed.apiKey : "",
        model: typeof parsed.model === "string" ? parsed.model : "deepseek-chat",
      };
    }
  } catch {
    // ignore storage errors
  }
  return {
    baseUrl: "https://api.deepseek.com/v1",
    apiKey: "",
    model: "deepseek-chat",
  };
}

export function saveAiConfig(cfg: AiConfig): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(cfg));
  } catch {
    // ignore storage errors
  }
}

export function formatAiError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "object" && err !== null) {
    const rec = err as Record<string, unknown>;
    if (typeof rec["detail"] === "string" && rec["detail"].length > 0) {
      return rec["detail"];
    }
  }
  return String(err);
}

export async function testAiConnection(cfg: AiConfig): Promise<string> {
  return commands.aiChatCompletion(
    cfg.baseUrl,
    cfg.apiKey,
    cfg.model,
    "You are a concise connection check assistant.",
    "Reply with OK in one word.",
  );
}

export async function askAiSentenceExplain(
  sentence: string,
  translation: string,
): Promise<string> {
  const cfg = loadAiConfig();
  return commands.aiChatCompletion(
    cfg.baseUrl,
    cfg.apiKey,
    cfg.model,
    "你是资深英语精听与口语教练。请用简洁清晰的中文分点输出：1. 句型结构与核心语法 2. 地道词汇/搭配 3. 听力连读与弱读要点 4. 一个高频替代表达。总字数控制在 220 字以内。",
    `英文原句：${sentence}\n参考译文：${translation || "（无）"}`,
  );
}

export async function askAiProsodyMarks(sentence: string): Promise<string> {
  const cfg = loadAiConfig();
  return commands.aiChatCompletion(
    cfg.baseUrl,
    cfg.apiKey,
    cfg.model,
    "你是英语语音学教练。请把用户给的英文句子标注出：重音词用大写或 **加粗**，词间连读用 ‿ 连接，自然意群停顿用 / 标注。第一行直接输出标注后的英文句子，第二行用 1–2 句中文点出最关键的连读或弱读技巧。",
    sentence,
  );
}

export async function askAiSpeakingCoach(
  sentence: string,
  overall: number,
  intonation: number,
  fluency: number,
  wordScores: WordScoreViewDto[],
): Promise<string> {
  const cfg = loadAiConfig();
  const weakList = [...wordScores]
    .sort((a, b) => (a.score ?? 0) - (b.score ?? 0))
    .slice(0, 4)
    .map((w) => {
      const ph = w.phonemes
        .map((p) => `/${p.phoneme}/:${String(Math.round(p.score ?? 0))}`)
        .join(" ");
      return `${w.word}(${String(Math.round(w.score ?? 0))}分, ${ph})`;
    })
    .join("；");

  return commands.aiChatCompletion(
    cfg.baseUrl,
    cfg.apiKey,
    cfg.model,
    "你是温暖专业的英语口语发音私教。请根据学习者的逐词和音素得分，用简洁中文给出：1. 肯定亮点 2. 针对低分词的具体口型/舌位/连读纠音技巧 3. 下一遍跟读的 1 个聚焦动作。控制在 200 字以内。",
    `原句：${sentence}\n综合得分：${String(Math.round(overall))}（语调 ${String(Math.round(intonation))}，流利度 ${String(Math.round(fluency))}）\n低分词与音素：${weakList || "暂无逐词明细"}`,
  );
}
