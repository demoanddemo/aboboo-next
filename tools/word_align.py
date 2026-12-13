#!/usr/bin/env python3
"""Wav2Vec2 CTC forced word alignment for EchoLoop speaking word practice."""

from __future__ import annotations

import argparse
import json
import re
import warnings
import wave

import numpy as np
import torch
import torchaudio

_ONES = [
    "ZERO", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE",
    "TEN", "ELEVEN", "TWELVE", "THIRTEEN", "FOURTEEN", "FIFTEEN", "SIXTEEN",
    "SEVENTEEN", "EIGHTEEN", "NINETEEN",
]
_TENS = ["", "", "TWENTY", "THIRTY", "FORTY", "FIFTY", "SIXTY", "SEVENTY", "EIGHTY", "NINETY"]

_ABBREV = {
    "DR": "DOCTOR",
    "MR": "MISTER",
    "MRS": "MISSUS",
    "MS": "MISS",
    "ST": "SAINT",
    "VS": "VERSUS",
    "ETC": "ETCETERA",
}


def _int_to_words(n: int) -> str:
    if n < 20:
        return _ONES[n]
    if n < 100:
        return _TENS[n // 10] + ("" if n % 10 == 0 else _ONES[n % 10])
    if n < 1000:
        rem = n % 100
        return _ONES[n // 100] + "HUNDRED" + ("" if rem == 0 else _int_to_words(rem))
    if n < 10000:
        rem = n % 1000
        return _ONES[n // 1000] + "THOUSAND" + ("" if rem == 0 else _int_to_words(rem))
    return "".join(_ONES[int(d)] for d in str(n))


def normalize_word(word: str, dictionary: dict[str, int]) -> list[int]:
    up = word.upper().strip(".,!?;:\"'()[]{}")
    if up in _ABBREV:
        up = _ABBREV[up]
    elif re.fullmatch(r"\d+", up):
        up = _int_to_words(int(up))
    else:
        up = re.sub(r"\d+", lambda m: _int_to_words(int(m.group(0))), up)
    return [dictionary[c] for c in up if c in dictionary]


def load_wav_16k(path: str) -> tuple[np.ndarray, int]:
    with wave.open(path, "rb") as wf:
        sr = wf.getframerate()
        ch = wf.getnchannels()
        frames = wf.readframes(wf.getnframes())
    pcm = np.frombuffer(frames, dtype=np.int16).astype(np.float32) / 32768.0
    if ch > 1:
        pcm = pcm.reshape(-1, ch).mean(axis=1)
    return pcm, sr


def align_words(audio_path: str, words: list[str], offset_ms: int) -> list[dict[str, int]]:
    pcm, sr = load_wav_16k(audio_path)
    if len(pcm) == 0 or not words:
        return []

    dur_ms = int(round(len(pcm) * 1000.0 / sr))
    wav = torch.from_numpy(pcm).unsqueeze(0)
    if sr != 16000:
        wav = torchaudio.functional.resample(wav, sr, 16000)

    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    bundle = torchaudio.pipelines.WAV2VEC2_ASR_BASE_960H
    model = bundle.get_model().to(device).eval()
    dictionary = {c: i for i, c in enumerate(bundle.get_labels())}

    word_tokens: list[list[int]] = [normalize_word(w, dictionary) for w in words]
    flat_tokens = [t for toks in word_tokens for t in toks]
    if not flat_tokens:
        return []

    with torch.inference_mode():
        emission, _ = model(wav.to(device))
        log_probs = torch.log_softmax(emission, dim=-1)
        if log_probs.shape[1] < len(flat_tokens):
            return []
        targets = torch.tensor([flat_tokens], dtype=torch.int32, device=device)
        aligned_tokens, scores = torchaudio.functional.forced_align(log_probs, targets, blank=0)
        token_spans = torchaudio.functional.merge_tokens(aligned_tokens[0].cpu(), scores[0].cpu().exp())

    ratio = dur_ms / max(1, log_probs.shape[1])
    raw_bounds: list[tuple[int, int] | None] = []
    idx = 0
    for toks in word_tokens:
        if not toks:
            raw_bounds.append(None)
            continue
        spans = token_spans[idx : idx + len(toks)]
        idx += len(toks)
        if not spans:
            raw_bounds.append(None)
            continue
        ws = int(round(spans[0].start * ratio))
        we = int(round(spans[-1].end * ratio))
        raw_bounds.append((ws, max(ws + 20, we)))

    # Fill any unmapped symbol tokens by interpolation
    n = len(raw_bounds)
    for i in range(n):
        if raw_bounds[i] is not None:
            continue
        prev_e = next((raw_bounds[j][1] for j in range(i - 1, -1, -1) if raw_bounds[j] is not None), 0)
        next_s = next((raw_bounds[j][0] for j in range(i + 1, n) if raw_bounds[j] is not None), dur_ms)
        raw_bounds[i] = (prev_e, max(prev_e + 60, next_s))

    # Pad each word cleanly without crossing neighbor midpoints
    out: list[dict[str, int]] = []
    for i, b in enumerate(raw_bounds):
        assert b is not None
        s, e = b
        prev_end = raw_bounds[i - 1][1] if i > 0 and raw_bounds[i - 1] is not None else 0
        next_start = raw_bounds[i + 1][0] if i + 1 < n and raw_bounds[i + 1] is not None else dur_ms
        pad_s = max(0, s - 45, (prev_end + s) // 2 if i > 0 else 0)
        pad_e = min(dur_ms, e + 60, (e + next_start) // 2 if i + 1 < n else dur_ms)
        if pad_e - pad_s < 120:
            center = (pad_s + pad_e) // 2
            pad_s = max(0, center - 60)
            pad_e = min(dur_ms, pad_s + 120)
        out.append({"startMs": offset_ms + pad_s, "endMs": offset_ms + max(pad_s + 40, pad_e)})
    return out


def main() -> int:
    warnings.filterwarnings("ignore")
    parser = argparse.ArgumentParser(description="EchoLoop Wav2Vec2 forced word aligner")
    parser.add_argument("--audio", required=True, help="Path to 16kHz mono WAV clip")
    parser.add_argument("--words-json", required=True, help="JSON list of word strings")
    parser.add_argument("--offset-ms", type=int, default=0, help="Segment start offset in ms")
    args = parser.parse_args()

    words = json.loads(args.words_json)
    aligned = align_words(args.audio, words, args.offset_ms)
    print(json.dumps(aligned, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
