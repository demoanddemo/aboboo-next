#!/usr/bin/env python3
"""EchoLoop specification linter per docs/05-plan/POLISH-GUIDE.md §7."""

from __future__ import annotations

import os
import re
import sys
from pathlib import Path

REQ_RE = re.compile(r"(?<!AT-)\b([A-Z]{3,4}-\d{3})\b")
AT_RE = re.compile(r"\b(AT-[A-Z]{3,4}-\d{3})\b")
TASK_RE = re.compile(r"\b(T-\d{3})\b")
Q_RE = re.compile(r"\b(Q-\d{3})\b")
ADR_RE = re.compile(r"\b(ADR-\d{4})\b")
ACTION_RE = re.compile(r"`([a-z][a-z0-9_]*\.[a-zA-Z0-9_.]+)`")
LINK_RE = re.compile(r"\[[^\]]+\]\(([^)#]+)(?:#[^)]*)?\)")
STRIKE_RE = re.compile(r"~~([^~]+)~~")
VAGUE_WORDS = ["合理", "合适", "适当", "快速", "流畅", "良好", "若干", "大概", "尽快", "尽量"]

IGNORE_EXT = {
    "md", "rs", "ts", "tsx", "js", "py", "json", "toml", "yaml", "yml",
    "wav", "mp3", "lrc", "srt", "vtt", "ass", "ecw", "exe", "msi", "db",
    "pcm", "peaks", "png", "jpg", "svg", "css", "html", "lock",
}


def find_md_files(docs_dir: Path) -> list[Path]:
    return sorted(docs_dir.rglob("*.md"))


def main() -> int:
    repo = Path(__file__).resolve().parent.parent
    docs_dir = repo / "docs"
    specs_dir = docs_dir / "03-specs"
    if not docs_dir.exists():
        print("docs/ directory not found", file=sys.stderr)
        return 1

    errors: list[str] = []
    warnings: list[str] = []

    req_defs: dict[str, Path] = {}
    at_defs: dict[str, Path] = {}
    task_defs: set[str] = set()
    q_defs: set[str] = set()
    adr_defs: set[str] = set()
    key_actions: set[str] = set()
    struck_ids: set[str] = set()

    spec_files = sorted(specs_dir.glob("SPEC-*.md")) if specs_dir.exists() else []
    for sp in spec_files:
        text = sp.read_text(encoding="utf-8", errors="replace")
        if "服务于闭环" not in "\n".join(text.splitlines()[:25]):
            warnings.append(f"[loop] {sp.relative_to(repo)}: missing '服务于闭环' header line")

        is_key = "SPEC-KEY" in sp.name
        for lineno, line in enumerate(text.splitlines(), 1):
            for m in STRIKE_RE.finditer(line):
                for rid in REQ_RE.findall(m.group(1)) + AT_RE.findall(m.group(1)):
                    struck_ids.add(rid)
            if line.lstrip().startswith("|"):
                cells = [c.strip() for c in line.strip().strip("|").split("|")]
                if cells:
                    first = cells[0].strip("`* ")
                    if AT_RE.fullmatch(first):
                        if first in at_defs:
                            errors.append(f"[dup-at] {first} in {sp.name}:{lineno} (prev: {at_defs[first].name})")
                        else:
                            at_defs[first] = sp
                    elif REQ_RE.fullmatch(first):
                        if first in req_defs:
                            errors.append(f"[dup-req] {first} in {sp.name}:{lineno} (prev: {req_defs[first].name})")
                        else:
                            req_defs[first] = sp
            if is_key:
                for act in ACTION_RE.findall(line):
                    if act.split(".")[-1] not in IGNORE_EXT:
                        key_actions.add(act)

    all_md = find_md_files(docs_dir)
    for md in all_md:
        text = md.read_text(encoding="utf-8", errors="replace")
        for line in text.splitlines():
            if line.lstrip().startswith("|") or line.lstrip().startswith("#") or line.lstrip().startswith("- "):
                for tid in TASK_RE.findall(line):
                    if "ROADMAP" in md.name or line.lstrip().startswith("|"):
                        task_defs.add(tid)
                for qid in Q_RE.findall(line):
                    if "QUESTIONS" in md.name or line.lstrip().startswith("|") or line.lstrip().startswith("### "):
                        q_defs.add(qid)
        adr_m = ADR_RE.search(md.name)
        if adr_m:
            adr_defs.add(adr_m.group(1))

    vague_hits = 0
    for md in all_md:
        text = md.read_text(encoding="utf-8", errors="replace")
        rel = md.relative_to(repo)
        for lineno, line in enumerate(text.splitlines(), 1):
            for link in LINK_RE.findall(line):
                if link.startswith("http://") or link.startswith("https://") or link.startswith("mailto:"):
                    continue
                target = (md.parent / link).resolve()
                if not target.exists():
                    errors.append(f"[broken-link] {rel}:{lineno} -> {link}")
            for vw in VAGUE_WORDS:
                if vw in line and md.parent == specs_dir:
                    vague_hits += 1
                    warnings.append(f"[vague] {rel}:{lineno} contains '{vw}'")
            if md.parent == specs_dir:
                for act in ACTION_RE.findall(line):
                    ext = act.split(".")[-1]
                    if ext in IGNORE_EXT or act.startswith("e.g"):
                        continue
                    if key_actions and act not in key_actions:
                        warnings.append(f"[action] {rel}:{lineno} '{act}' not found in SPEC-KEY")
                for rid in REQ_RE.findall(line):
                    if rid not in req_defs:
                        errors.append(f"[undef-req] {rel}:{lineno} references undefined {rid}")
                    elif rid in struck_ids and not line.lstrip().startswith("| ~~"):
                        warnings.append(f"[struck-ref] {rel}:{lineno} references struck {rid}")
                for aid in AT_RE.findall(line):
                    if aid not in at_defs:
                        errors.append(f"[undef-at] {rel}:{lineno} references undefined {aid}")

    print(f"spec-lint: {len(spec_files)} specs, {len(req_defs)} reqs, {len(at_defs)} ATs, {len(key_actions)} actions")
    print(f"spec-lint: {len(errors)} errors, {len(warnings)} warnings (vague={vague_hits})")
    for e in errors[:30]:
        print("  ERROR:", e)
    for w in warnings[:20]:
        print("  WARN:", w)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
