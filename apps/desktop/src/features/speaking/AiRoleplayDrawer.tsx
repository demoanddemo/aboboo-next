import { MessageSquare, Mic, MicOff, Send, Sparkles, Volume2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { askAiRetellingEval, askAiRoleplayTurn, formatAiError } from "../ai/aiClient.js";

interface AiRoleplayDrawerProps {
  contextSentence: string;
}

interface RoleplayTurn {
  id: string;
  role: "ai" | "user";
  text: string;
  coachZh?: string;
}

interface BrowserSpeechRecognition {
  lang: string;
  interimResults: boolean;
  maxAlternatives: number;
  start: () => void;
  stop: () => void;
  onresult: ((ev: { results: { [idx: number]: { [idx: number]: { transcript: string } } } }) => void) | null;
  onerror: ((ev: { error: string }) => void) | null;
  onend: (() => void) | null;
}

function createSpeechRecognition(): BrowserSpeechRecognition | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as Record<string, unknown>;
  const Ctor = (w["SpeechRecognition"] ?? w["webkitSpeechRecognition"]) as
    | (new () => BrowserSpeechRecognition)
    | undefined;
  if (typeof Ctor !== "function") return null;
  const rec = new Ctor();
  rec.lang = "en-US";
  rec.interimResults = false;
  rec.maxAlternatives = 1;
  return rec;
}

function speakEnglish(text: string): void {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
  window.speechSynthesis.cancel();
  const utt = new SpeechSynthesisUtterance(text);
  utt.lang = "en-US";
  utt.rate = 0.96;
  window.speechSynthesis.speak(utt);
}

export function AiRoleplayDrawer({ contextSentence }: AiRoleplayDrawerProps) {
  const [turns, setTurns] = useState<RoleplayTurn[]>([]);
  const [draft, setDraft] = useState("");
  const [loading, setLoading] = useState(false);
  const [listening, setListening] = useState(false);
  const [autoSpeak, setAutoSpeak] = useState(true);
  const [errMsg, setErrMsg] = useState<string | null>(null);
  const [drawerTab, setDrawerTab] = useState<"roleplay" | "retell">("roleplay");
  const [retellInput, setRetellInput] = useState("");
  const [retellEval, setRetellEval] = useState<string | null>(null);
  const recRef = useRef<BrowserSpeechRecognition | null>(null);

  useEffect(() => {
    setTurns([]);
    setDraft("");
    setRetellInput("");
    setRetellEval(null);
    setErrMsg(null);
  }, [contextSentence]);

  useEffect(() => {
    return () => {
      recRef.current?.stop();
    };
  }, []);

  const sendMessage = (utterance: string, isOpener = false): void => {
    const trimmed = utterance.trim();
    if (!isOpener && trimmed.length === 0) return;
    setErrMsg(null);
    setLoading(true);
    const nextHistory = isOpener
      ? turns
      : [...turns, { id: `u-${String(Date.now())}`, role: "user" as const, text: trimmed }];
    if (!isOpener) {
      setTurns(nextHistory);
      setDraft("");
    }
    void askAiRoleplayTurn(
      contextSentence,
      nextHistory.map((t) => ({ role: t.role, text: t.text })),
      isOpener ? "Please start a short natural English conversation based on this sentence." : trimmed,
    )
      .then((res) => {
        const aiTurn: RoleplayTurn = {
          id: `a-${String(Date.now())}`,
          role: "ai",
          text: res.replyEn,
          coachZh: res.coachZh,
        };
        setTurns((prev) => [...prev, aiTurn]);
        if (autoSpeak && res.replyEn.length > 0) {
          speakEnglish(res.replyEn);
        }
      })
      .catch((err: unknown) => {
        setErrMsg(formatAiError(err));
      })
      .finally(() => {
        setLoading(false);
      });
  };

  const toggleVoiceInput = (): void => {
    if (listening) {
      recRef.current?.stop();
      setListening(false);
      return;
    }
    const rec = createSpeechRecognition();
    if (rec === null) {
      setErrMsg("当前运行环境不支持浏览器语音识别，请直接键盘输入英文与 AI 对话。");
      return;
    }
    recRef.current = rec;
    setErrMsg(null);
    setListening(true);
    rec.onresult = (ev) => {
      const spoken = ev.results[0]?.[0]?.transcript ?? "";
      setListening(false);
      if (spoken.trim().length > 0) {
        if (drawerTab === "retell") {
          setRetellInput((prev) => (prev.trim().length > 0 ? `${prev} ${spoken}` : spoken));
        } else {
          sendMessage(spoken, false);
        }
      }
    };
    rec.onerror = (ev) => {
      setListening(false);
      setErrMsg(`语音识别未成功 (${ev.error})，可直接输入文字继续对话。`);
    };
    rec.onend = () => {
      setListening(false);
    };
    rec.start();
  };

  return (
    <div className="flex flex-col gap-3 rounded-lg border border-sky-800/60 bg-zinc-950/80 p-3.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <MessageSquare className="h-4 w-4 text-sky-400" />
          <div className="flex items-center gap-1 rounded border border-zinc-800 bg-zinc-900 p-0.5">
            <button
              type="button"
              onClick={() => {
                setDrawerTab("roleplay");
              }}
              className={`rounded px-2 py-0.5 ${
                drawerTab === "roleplay"
                  ? "bg-sky-600 text-white"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              AI 情景对话
            </button>
            <button
              type="button"
              onClick={() => {
                setDrawerTab("retell");
              }}
              className={`rounded px-2 py-0.5 ${
                drawerTab === "retell"
                  ? "bg-sky-600 text-white"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              听后复述评估
            </button>
          </div>
        </div>
        {drawerTab === "roleplay" && (
          <div className="flex items-center gap-2">
            <label className="flex cursor-pointer items-center gap-1 text-zinc-400">
              <input
                type="checkbox"
                checked={autoSpeak}
                onChange={(e) => {
                  setAutoSpeak(e.target.checked);
                }}
              />
              AI 自动朗读
            </label>
            <button
              type="button"
              disabled={loading || contextSentence.trim().length === 0}
              onClick={() => {
                sendMessage("", true);
              }}
              className="el-btn el-btn-sm el-btn-accent-soft disabled:opacity-40"
            >
              <Sparkles className="h-3.5 w-3.5" />
              {turns.length === 0 ? "开始情景对话" : "换个开场"}
            </button>
          </div>
        )}
      </div>

      {errMsg !== null && (
        <p className="rounded border border-rose-800/70 bg-rose-950/30 px-2.5 py-1.5 text-rose-300">
          {errMsg}
        </p>
      )}

      {drawerTab === "retell" ? (
        <div className="flex flex-col gap-2.5">
          <p className="text-zinc-400">
            请用你自己的英文复述刚才听到的内容（可语音录入或手动输入），AI 将从要点覆盖度、语法与地道度三个维度点评：
          </p>
          <textarea
            rows={3}
            value={retellInput}
            onChange={(e) => {
              setRetellInput(e.target.value);
            }}
            placeholder="用自己的英文复述本句或本段要点..."
            className="w-full rounded-md border border-zinc-700 bg-zinc-900 p-2.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-sky-500 focus:outline-none"
          />
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={loading}
              onClick={toggleVoiceInput}
              className={`el-btn el-btn-sm ${listening ? "el-btn-danger" : ""}`}
            >
              {listening ? <MicOff className="h-3.5 w-3.5" /> : <Mic className="h-3.5 w-3.5" />}
              {listening ? "正在聆听..." : "语音复述"}
            </button>
            <button
              type="button"
              disabled={loading || retellInput.trim().length === 0}
              onClick={() => {
                setErrMsg(null);
                setLoading(true);
                void askAiRetellingEval(contextSentence, retellInput)
                  .then(setRetellEval)
                  .catch((err: unknown) => {
                    setErrMsg(formatAiError(err));
                  })
                  .finally(() => {
                    setLoading(false);
                  });
              }}
              className="el-btn el-btn-primary el-btn-sm disabled:opacity-40"
            >
              <Sparkles className="h-3.5 w-3.5" />
              {loading ? "AI 评估中..." : "提交复述并评分"}
            </button>
          </div>
          {retellEval !== null && (
            <div className="rounded-lg border border-emerald-800/60 bg-emerald-950/25 p-3 leading-relaxed whitespace-pre-wrap text-emerald-100">
              <div className="mb-1 font-semibold text-emerald-300">📝 AI 复述评估报告</div>
              {retellEval}
            </div>
          )}
        </div>
      ) : (
        <>

      {turns.length > 0 && (
        <div className="flex max-h-60 flex-col gap-2 overflow-y-auto pr-1">
          {turns.map((turn) => (
            <div
              key={turn.id}
              className={`flex flex-col gap-1 rounded-lg px-3 py-2 ${
                turn.role === "ai"
                  ? "self-start border border-sky-900/60 bg-sky-950/25 text-zinc-100"
                  : "self-end border border-emerald-900/60 bg-emerald-950/25 text-emerald-100"
              } max-w-[90%]`}
            >
              <div className="flex items-start justify-between gap-2">
                <span className="text-sm leading-snug">{turn.text}</span>
                {turn.role === "ai" && (
                  <button
                    type="button"
                    onClick={() => {
                      speakEnglish(turn.text);
                    }}
                    title="重听 AI 朗读"
                    className="shrink-0 rounded p-0.5 text-sky-400 hover:bg-sky-900/40"
                  >
                    <Volume2 className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
              {turn.coachZh !== undefined && turn.coachZh.length > 0 && (
                <p className="border-t border-sky-900/40 pt-1 text-[11px] text-amber-200/90">
                  💡 {turn.coachZh}
                </p>
              )}
            </div>
          ))}
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          disabled={loading}
          onClick={toggleVoiceInput}
          className={`el-btn el-btn-sm ${listening ? "el-btn-danger" : ""}`}
          title="语音说出你的英文回答"
        >
          {listening ? <MicOff className="h-3.5 w-3.5" /> : <Mic className="h-3.5 w-3.5" />}
          {listening ? "正在聆听..." : "语音回答"}
        </button>
        <input
          type="text"
          value={draft}
          onChange={(e) => {
            setDraft(e.target.value);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !loading) {
              e.preventDefault();
              sendMessage(draft, false);
            }
          }}
          placeholder="输入英文回答按 Enter 发送，或点击左侧「语音回答」..."
          className="min-w-48 flex-1 rounded-md border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-sky-500 focus:outline-none"
        />
        <button
          type="button"
          disabled={loading || draft.trim().length === 0}
          onClick={() => {
            sendMessage(draft, false);
          }}
          className="el-btn el-btn-primary el-btn-sm disabled:opacity-40"
        >
          <Send className="h-3.5 w-3.5" />
          {loading ? "思考中..." : "发送"}
        </button>
      </div>
        </>
      )}
    </div>
  );
}
