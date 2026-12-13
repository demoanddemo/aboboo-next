#!/usr/bin/env python3
"""Local Whisper ASR transcription bridge for EchoLoop (T-901)."""

from __future__ import annotations

import argparse
import json
import sys
import warnings
import wave

import numpy as np
import torch
from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor, pipeline


def load_wav_16k(path: str) -> tuple[np.ndarray, int]:
    with wave.open(path, "rb") as wf:
        sr = wf.getframerate()
        ch = wf.getnchannels()
        frames = wf.readframes(wf.getnframes())
    pcm = np.frombuffer(frames, dtype=np.int16).astype(np.float32) / 32768.0
    if ch > 1:
        pcm = pcm.reshape(-1, ch).mean(axis=1)
    return pcm, sr


def build_pipeline(model_id: str) -> object:
    device = "cuda:0" if torch.cuda.is_available() else "cpu"
    dtype = torch.float32

    try:
        model = AutoModelForSpeechSeq2Seq.from_pretrained(
            model_id,
            dtype=dtype,
            low_cpu_mem_usage=True,
            local_files_only=True,
        )
        processor = AutoProcessor.from_pretrained(model_id, local_files_only=True)
    except Exception:
        model = AutoModelForSpeechSeq2Seq.from_pretrained(
            model_id,
            dtype=dtype,
            low_cpu_mem_usage=True,
        )
        processor = AutoProcessor.from_pretrained(model_id)

    model.generation_config.forced_decoder_ids = None
    model.to(device)
    return pipeline(
        "automatic-speech-recognition",
        model=model,
        tokenizer=processor.tokenizer,
        feature_extractor=processor.feature_extractor,
        dtype=dtype,
        device=device,
        chunk_length_s=30,
        batch_size=16,
        ignore_warning=True,
    )


def transcribe_by_segments(
    asr: object,
    audio: np.ndarray,
    sr: int,
    seg_windows: list[dict[str, int]],
    generate_kwargs: dict[str, object],
) -> list[dict[str, object]]:
    pad = int(0.08 * sr)
    inputs: list[dict[str, object]] = []
    valid_windows: list[dict[str, int]] = []
    n_samples = len(audio)

    for w in seg_windows:
        s_ms = int(w["startMs"])
        e_ms = int(w["endMs"])
        s_idx = max(0, int(s_ms * sr / 1000) - pad)
        e_idx = min(n_samples, int(e_ms * sr / 1000) + pad)
        if e_idx - s_idx < int(0.05 * sr):
            continue
        clip = audio[s_idx:e_idx]
        # Skip pure silence (< -55 dB)
        if float(np.max(np.abs(clip))) < 0.002:
            valid_windows.append({"startMs": s_ms, "endMs": e_ms})
            inputs.append({"array": np.zeros(int(0.1 * sr), dtype=np.float32), "sampling_rate": sr})
            continue
        valid_windows.append({"startMs": s_ms, "endMs": e_ms})
        inputs.append({"array": clip, "sampling_rate": sr})

    if not inputs:
        return []

    results = asr(inputs, generate_kwargs=generate_kwargs)
    if isinstance(results, dict):
        results = [results]

    out: list[dict[str, object]] = []
    for w, res in zip(valid_windows, results):
        text = str(res.get("text", "")).strip() if isinstance(res, dict) else ""
        out.append({
            "startMs": w["startMs"],
            "endMs": w["endMs"],
            "text": text,
        })
    return out


def main() -> int:
    warnings.filterwarnings("ignore")
    parser = argparse.ArgumentParser(description="EchoLoop local Whisper ASR")
    parser.add_argument("--audio", required=True, help="Path to 16kHz mono WAV file")
    parser.add_argument("--segments", default=None, help="Optional JSON file of [{startMs, endMs}]")
    parser.add_argument("--lang", default=None, help="Optional language hint (e.g. en, zh, ja)")
    parser.add_argument(
        "--model",
        default="openai/whisper-small",
        help="HuggingFace model ID or local path",
    )
    args = parser.parse_args()

    audio, sr = load_wav_16k(args.audio)
    asr = build_pipeline(args.model)
    generate_kwargs: dict[str, object] = {"task": "transcribe"}
    if args.lang and args.lang.lower() != "auto":
        generate_kwargs["language"] = args.lang

    segments: list[dict[str, object]] = []
    with torch.inference_mode():
        if args.segments:
            with open(args.segments, "r", encoding="utf-8-sig") as fh:
                seg_windows = json.load(fh)
            if isinstance(seg_windows, list) and seg_windows:
                segments = transcribe_by_segments(asr, audio, sr, seg_windows, generate_kwargs)

        if not segments and not args.segments:
            win_len = 30 * sr
            total_chunks = max(1, (len(audio) + win_len - 1) // win_len)
            print(f"PROGRESS:0/{total_chunks}", file=sys.stderr, flush=True)
            for idx in range(total_chunks):
                offset_ms = int(round((idx * win_len / sr) * 1000.0))
                clip = audio[idx * win_len : (idx + 1) * win_len]
                if len(clip) < int(0.05 * sr):
                    print(f"PROGRESS:{idx + 1}/{total_chunks}", file=sys.stderr, flush=True)
                    continue
                result = asr(
                    {"array": clip, "sampling_rate": sr},
                    return_timestamps=True,
                    generate_kwargs=generate_kwargs,
                )
                chunks = result.get("chunks") if isinstance(result, dict) else None
                if isinstance(chunks, list) and chunks:
                    for ch in chunks:
                        ts = ch.get("timestamp")
                        text = str(ch.get("text", "")).strip()
                        if not text or not isinstance(ts, (list, tuple)) or len(ts) < 2:
                            continue
                        start_s = float(ts[0]) if ts[0] is not None else 0.0
                        end_s = float(ts[1]) if ts[1] is not None else start_s + 1.0
                        start_ms = offset_ms + max(0, int(round(start_s * 1000.0)))
                        end_ms = offset_ms + max(max(0, int(round(start_s * 1000.0))) + 50, int(round(end_s * 1000.0)))
                        segments.append({"startMs": start_ms, "endMs": end_ms, "text": text})
                elif isinstance(result, dict):
                    text = str(result.get("text", "")).strip()
                    if text:
                        clip_ms = max(50, int(round((len(clip) / sr) * 1000.0)))
                        segments.append({"startMs": offset_ms, "endMs": offset_ms + clip_ms, "text": text})
                print(f"PROGRESS:{idx + 1}/{total_chunks}", file=sys.stderr, flush=True)

    sys.stdout.reconfigure(encoding="utf-8")
    print(json.dumps({"segments": segments}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
