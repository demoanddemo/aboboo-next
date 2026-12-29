import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type DictEntryDto } from "../../bindings.js";

interface WordLookupDrawerProps {
  query: string | null;
  contextSentence: string;
  onClose: () => void;
  onQueryChange: (next: string) => void;
}

type SearchMode = "exact" | "prefix" | "contains" | "phonetic";

const IPA_QUICK_KEYS = ["θ", "ð", "ʃ", "ʒ", "ŋ", "ə", "ɪ", "ɒ", "ʌ", "æ"] as const;

export function WordLookupDrawer({
  query,
  contextSentence,
  onClose,
  onQueryChange,
}: WordLookupDrawerProps) {
  const { t } = useTranslation();
  const [mode, setMode] = useState<SearchMode>("exact");
  const [entries, setEntries] = useState<DictEntryDto[]>([]);
  const [addedWord, setAddedWord] = useState<string | null>(null);

  useEffect(() => {
    setAddedWord(null);
    if (query === null || query.trim().length === 0) {
      setEntries([]);
      return;
    }
    let cancelled = false;
    void commands
      .lookupWord(query, mode)
      .then((res) => {
        if (!cancelled) setEntries(res);
      })
      .catch(() => {
        if (!cancelled) setEntries([]);
      });
    return () => {
      cancelled = true;
    };
  }, [query, mode]);

  if (query === null) {
    return null;
  }

  const cleanWord = query.trim();

  const handleAddVocab = (word: string, note: string): void => {
    void commands.addVocabEntry(word, word.toLowerCase(), 1, note).then(() => {
      setAddedWord(word);
    });
  };

  return (
    <section className="flex flex-col gap-3 rounded-lg border border-sky-800/80 bg-zinc-900/95 p-4 shadow-lg">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs font-semibold text-sky-400">{t("dict.title")}</span>
          <input
            type="text"
            value={query}
            onChange={(e) => {
              onQueryChange(e.target.value);
            }}
            placeholder={
              mode === "phonetic"
                ? "输入听到的发音拼写或音标（如 nolij / nɒl）"
                : t("dict.placeholder")
            }
            className="rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1 text-xs text-zinc-100 focus:border-sky-500 focus:outline-none"
          />
          <div className="flex items-center gap-1 rounded border border-zinc-800 bg-zinc-950 p-0.5 text-xs">
            {(["exact", "prefix", "contains", "phonetic"] as const).map((m) => (
              <button
                key={m}
                type="button"
                onClick={() => {
                  setMode(m);
                }}
                className={`rounded px-2 py-0.5 ${
                  mode === m ? "bg-sky-600 text-white" : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                {m === "phonetic" ? "听音查字" : t(`dict.modes.${m}`)}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2">
          {cleanWord.length > 0 && (
            <button
              type="button"
              onClick={() => {
                handleAddVocab(cleanWord, contextSentence);
              }}
              className="rounded bg-emerald-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-emerald-500"
            >
              {addedWord === cleanWord ? t("dict.added") : t("library.addVocab")}
            </button>
          )}
          <button
            type="button"
            onClick={onClose}
            className="rounded border border-zinc-700 px-2 py-1 text-xs text-zinc-300 hover:bg-zinc-800"
          >
            {t("dict.close")}
          </button>
        </div>
      </div>

      {mode === "phonetic" && (
        <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-zinc-400">
          <span>快捷音标：</span>
          {IPA_QUICK_KEYS.map((sym) => (
            <button
              key={sym}
              type="button"
              onClick={() => {
                onQueryChange(`${query}${sym}`);
              }}
              className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 font-mono text-sky-300 hover:border-sky-500 hover:bg-zinc-800"
            >
              {sym}
            </button>
          ))}
        </div>
      )}

      {entries.length === 0 ? (
        <p className="text-xs text-zinc-400">{t("dict.emptyHint", { word: cleanWord })}</p>
      ) : (
        <ul className="flex max-h-48 flex-col gap-2 overflow-y-auto">
          {entries.map((entry) => (
            <li
              key={entry.word}
              className="flex flex-col gap-1 rounded border border-zinc-800 bg-zinc-950/70 p-2.5 text-xs"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="text-sm font-semibold text-zinc-100">{entry.word}</span>
                  {entry.phoneticIpa.length > 0 && (
                    <span className="font-mono text-sky-400">/{entry.phoneticIpa}/</span>
                  )}
                  {entry.pos.length > 0 && (
                    <span className="rounded bg-zinc-800 px-1.5 py-0.5 text-zinc-300">
                      {entry.pos}
                    </span>
                  )}
                  {entry.oxford && (
                    <span className="rounded bg-amber-900/50 px-1.5 py-0.5 text-amber-300">
                      Oxford
                    </span>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => {
                    handleAddVocab(entry.word, entry.translationZh || contextSentence);
                  }}
                  className="rounded border border-emerald-700 px-2 py-0.5 text-emerald-300 hover:bg-emerald-950/40"
                >
                  {addedWord === entry.word ? t("dict.added") : t("library.addVocab")}
                </button>
              </div>
              {entry.translationZh.length > 0 && (
                <p className="text-zinc-200">{entry.translationZh}</p>
              )}
              {entry.definitionEn.length > 0 && (
                <p className="text-zinc-400">{entry.definitionEn}</p>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
