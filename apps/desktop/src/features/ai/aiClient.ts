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

export interface RoleplayReply {
  replyEn: string;
  coachZh: string;
}

export async function askAiRoleplayTurn(
  contextSentence: string,
  history: { role: "ai" | "user"; text: string }[],
  userUtterance: string,
): Promise<RoleplayReply> {
  const cfg = loadAiConfig();
  const transcript = history
    .slice(-6)
    .map((m) => `${m.role === "ai" ? "Tutor" : "Learner"}: ${m.text}`)
    .join("\n");
  const raw = await commands.aiChatCompletion(
    cfg.baseUrl,
    cfg.apiKey,
    cfg.model,
    `你是友好地道的英语口语陪练老师。请围绕学习者刚精听的句子展开自然简短的英文情景对话。
严格按以下两段格式回复（不要输出多余前缀）：
REPLY: <1-2句自然地道的英文回复并顺势提出一个轻松追问>
COACH: <用1-2句简洁中文点评学习者刚才那句英文，若有语法/用词问题给出更地道的母语替代表达；若这是开场则给出一句简短中文引导>`,
    `精听素材句子：${contextSentence}\n历史对话：\n${transcript || "（刚刚开始）"}\n学习者刚才说：${userUtterance}`,
  );
  const replyMatch = /REPLY:\s*([\s\S]*?)(?:\nCOACH:|$)/i.exec(raw);
  const coachMatch = /COACH:\s*([\s\S]*)$/i.exec(raw);
  return {
    replyEn: (replyMatch?.[1] ?? raw).trim(),
    coachZh: (coachMatch?.[1] ?? "").trim(),
  };
}

export async function askAiRetellingEval(
  referencePassage: string,
  userRetelling: string,
): Promise<string> {
  const cfg = loadAiConfig();
  return commands.aiChatCompletion(
    cfg.baseUrl,
    cfg.apiKey,
    cfg.model,
    "你是英语口语复述考官。请用简洁清晰的中文评估学习者的英文听后复述，输出：1. 评分（要点覆盖度/100 · 语法准确度/100 · 表达地道度/100）2. 遗漏的关键信息 3. 一段更地道自然的 2–3 句母语示范复述。控制在 240 字以内。",
    `精听原文：${referencePassage}\n学习者复述：${userRetelling}`,
  );
}
