#!/usr/bin/env python3
"""Local Wav2Vec2 CTC-GOP pronunciation scoring & ASR transcript verification for EchoLoop."""

from __future__ import annotations

import argparse
import json
import math
import re
import warnings
import wave

import numpy as np
import torch
import torchaudio


def load_wav_16k(path: str) -> tuple[np.ndarray, int]:
    with wave.open(path, "rb") as wf:
        sr = wf.getframerate()
        ch = wf.getnchannels()
        frames = wf.readframes(wf.getnframes())
    pcm = np.frombuffer(frames, dtype=np.int16).astype(np.float32) / 32768.0
    if ch > 1:
        pcm = pcm.reshape(-1, ch).mean(axis=1)
    return pcm, sr


def greedy_decode(emission: torch.Tensor, labels: tuple[str, ...]) -> str:
    indices = torch.argmax(emission, dim=-1).tolist()
    prev = -1
    chars: list[str] = []
    for idx in indices:
        if idx != prev and idx != 0 and idx < len(labels):
            chars.append(labels[idx])
        prev = idx
    return "".join(chars).replace("|", " ").strip().lower()


def score_ctc_gop(audio_path: str, reference_text: str) -> dict:
    pcm, sr = load_wav_16k(audio_path)
    if len(pcm) == 0:
        return {"overall": 0.0, "recognizedText": "", "device": "cpu", "words": []}

    wav = torch.from_numpy(pcm).unsqueeze(0)
    if sr != 16000:
        wav = torchaudio.functional.resample(wav, sr, 16000)

    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    bundle = torchaudio.pipelines.WAV2VEC2_ASR_BASE_960H
    labels = bundle.get_labels()
    dictionary = {c: i for i, c in enumerate(labels)}

    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        model = bundle.get_model().to(device)
        model.eval()
        with torch.inference_mode():
            emissions, _ = model(wav.to(device))
            log_probs = torch.log_softmax(emissions, dim=-1)[0].cpu()

    recognized = greedy_decode(log_probs, labels)

    raw_words = [w for w in reference_text.strip().split() if w]
    token_groups: list[tuple[str, list[int], list[str]]] = []
    flat_tokens: list[int] = []
    for w in raw_words:
        clean = re.sub(r"[^A-Z']", "", w.upper())
        toks = [dictionary[c] for c in clean if c in dictionary]
        chars = [c for c in clean if c in dictionary]
        if toks:
            token_groups.append((w, toks, chars))
            flat_tokens.extend(toks)

    if not flat_tokens or log_probs.shape[0] < len(flat_tokens):
        return {
            "overall": 0.0,
            "recognizedText": recognized,
            "device": str(device),
            "words": [],
        }

    targets = torch.tensor([flat_tokens], dtype=torch.int32)
    aligned, scores = torchaudio.functional.forced_align(
        log_probs.unsqueeze(0), targets, blank=0
    )
    aligned_ids = aligned[0].tolist()
    frame_scores = scores[0].exp().tolist()

    # Aggregate frame-level posterior probabilities per token via CTC span matching
    spans: list[tuple[int, float]] = []
    i = 0
    n_frames = len(aligned_ids)
    while i < n_frames:
        tok = aligned_ids[i]
        if tok == 0:
            i += 1
            continue
        j = i
        probs: list[float] = []
        while j < n_frames and aligned_ids[j] == tok:
            probs.append(frame_scores[j])
            j += 1
        avg_p = sum(probs) / max(1, len(probs))
        # Map posterior probability to 0..100 GOP-calibrated score
        gop_score = max(0.0, min(100.0, 100.0 * (avg_p ** 0.45)))
        spans.append((tok, gop_score))
        i = j

    word_results = []
    cursor = 0
    for word_text, toks, chars in token_groups:
        phones = []
        for idx, ch in enumerate(chars):
            sc = spans[cursor][1] if cursor < len(spans) else 35.0
            cursor += 1
            phones.append({"label": ch.lower(), "score": round(sc, 1)})
        w_score = sum(p["score"] for p in phones) / max(1, len(phones))
        word_results.append(
            {"word": word_text, "score": round(w_score, 1), "phones": phones}
        )

    overall = sum(w["score"] for w in word_results) / max(1, len(word_results))
    if math.isnan(overall):
        overall = 0.0
    return {
        "overall": round(overall, 1),
        "recognizedText": recognized,
        "device": str(device),
        "words": word_results,
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--audio", required=True)
    parser.add_argument("--text", required=True)
    args = parser.parse_args()
    result = score_ctc_gop(args.audio, args.text)
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
