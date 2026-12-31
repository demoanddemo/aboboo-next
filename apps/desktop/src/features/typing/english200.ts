/**
 * Frequency-ordered English 200 word list adapted from Monkeytype (MIT License).
 */
export const ENGLISH_200_WORDS: readonly string[] = [
  "the", "be", "of", "and", "a", "to", "in", "he", "have", "it",
  "that", "for", "they", "I", "with", "as", "not", "on", "she", "at",
  "by", "this", "we", "you", "do", "but", "from", "or", "which", "one",
  "would", "all", "will", "there", "say", "who", "make", "when", "can", "more",
  "if", "no", "man", "out", "other", "so", "what", "time", "up", "go",
  "about", "than", "into", "could", "state", "only", "new", "year", "some", "take",
  "come", "these", "know", "see", "use", "get", "like", "then", "first", "any",
  "work", "now", "may", "such", "give", "over", "think", "most", "even", "find",
  "day", "also", "after", "way", "many", "must", "look", "before", "great", "back",
  "through", "long", "where", "much", "should", "well", "people", "down", "own", "just",
  "because", "good", "each", "those", "feel", "seem", "how", "high", "too", "place",
  "little", "world", "very", "still", "nation", "hand", "old", "life", "tell", "write",
  "become", "here", "show", "house", "both", "between", "need", "mean", "call", "develop",
  "under", "last", "right", "move", "thing", "general", "school", "never", "same", "another",
  "begin", "while", "number", "part", "turn", "real", "leave", "might", "want", "point",
  "form", "off", "child", "few", "small", "since", "against", "ask", "late", "home",
  "interest", "large", "person", "end", "open", "public", "follow", "during", "present", "without",
  "again", "hold", "govern", "around", "possible", "head", "consider", "word", "program", "problem",
  "however", "lead", "system", "set", "order", "eye", "plan", "run", "keep", "face",
  "fact", "group", "play", "stand", "increase", "early", "course", "change", "help", "line",
];

const PUNCT_ENDINGS = [".", ",", ",", "?", "!", ";"] as const;

export function generateMonkeyWords(
  count: number,
  options: {
    punctuation: boolean;
    numbers: boolean;
    customPool?: readonly string[];
  },
): string[] {
  const pool =
    options.customPool !== undefined && options.customPool.length > 0
      ? options.customPool
      : ENGLISH_200_WORDS;
  const out: string[] = [];
  let prev = "";
  let capNext = options.punctuation;

  for (let i = 0; i < count; i += 1) {
    if (options.numbers && i > 0 && Math.random() < 0.12) {
      const num = String(Math.floor(Math.random() * 990) + 10);
      out.push(num);
      prev = num;
      capNext = false;
      continue;
    }

    let picked = pool[Math.floor(Math.random() * pool.length)] ?? "the";
    if (pool.length > 1 && picked === prev) {
      picked = pool[(pool.indexOf(picked) + 1) % pool.length] ?? picked;
    }
    prev = picked;

    let word = picked;
    if (capNext && word.length > 0) {
      word = `${word.slice(0, 1).toUpperCase()}${word.slice(1)}`;
      capNext = false;
    }
    if (options.punctuation && i > 1 && Math.random() < 0.18) {
      const p = PUNCT_ENDINGS[Math.floor(Math.random() * PUNCT_ENDINGS.length)] ?? ".";
      word = `${word}${p}`;
      if (p === "." || p === "?" || p === "!") {
        capNext = true;
      }
    }
    out.push(word);
  }
  return out;
}

export interface TypingMetrics {
  wpm: number;
  rawWpm: number;
  accuracy: number;
  consistency: number;
  correctChars: number;
  incorrectChars: number;
  extraChars: number;
  missedChars: number;
}

/**
 * Computes Monkeytype-standard WPM, Raw WPM, Accuracy, and Consistency.
 */
export function computeMonkeyMetrics(
  targetWords: readonly string[],
  typedWords: readonly string[],
  elapsedSec: number,
  correctKeystrokes: number,
  totalKeystrokes: number,
  perSecRawWpm: readonly number[],
): TypingMetrics {
  let correctChars = 0;
  let incorrectChars = 0;
  let extraChars = 0;
  let missedChars = 0;
  let rawChars = 0;

  const limit = Math.min(targetWords.length, typedWords.length);
  for (let i = 0; i < limit; i += 1) {
    const target = targetWords[i] ?? "";
    const typed = typedWords[i] ?? "";
    if (i < limit - 1 && typed.length === 0) continue;

    rawChars += typed.length + (i < limit - 1 ? 1 : 0);
    let wordAllCorrect = typed.length === target.length;

    const maxLen = Math.max(target.length, typed.length);
    for (let c = 0; c < maxLen; c += 1) {
      const tc = target[c];
      const uc = typed[c];
      if (tc !== undefined && uc !== undefined) {
        if (tc === uc) {
          correctChars += 1;
        } else {
          incorrectChars += 1;
          wordAllCorrect = false;
        }
      } else if (uc !== undefined) {
        extraChars += 1;
        wordAllCorrect = false;
      } else if (tc !== undefined && i < limit - 1) {
        missedChars += 1;
        wordAllCorrect = false;
      }
    }
    if (wordAllCorrect && i < limit - 1) {
      correctChars += 1; // space after correctly typed word
    }
  }

  const mins = Math.max(1 / 60, elapsedSec / 60);
  const wpm = Math.max(0, Math.round(correctChars / 5 / mins));
  const rawWpm = Math.max(0, Math.round(rawChars / 5 / mins));
  const accuracy =
    totalKeystrokes > 0
      ? Math.max(0, Math.min(100, Math.round((correctKeystrokes / totalKeystrokes) * 100)))
      : 100;

  let consistency = 100;
  if (perSecRawWpm.length >= 2) {
    const mean = perSecRawWpm.reduce((a, b) => a + b, 0) / perSecRawWpm.length;
    if (mean > 0) {
      const variance =
        perSecRawWpm.reduce((acc, v) => acc + (v - mean) ** 2, 0) / perSecRawWpm.length;
      const cv = Math.sqrt(variance) / mean;
      consistency = Math.max(0, Math.min(100, Math.round(100 * (1 - Math.min(1, cv)))));
    }
  }

  return {
    wpm,
    rawWpm,
    accuracy,
    consistency,
    correctChars,
    incorrectChars,
    extraChars,
    missedChars,
  };
}
