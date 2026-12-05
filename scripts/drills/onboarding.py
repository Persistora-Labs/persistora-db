#!/usr/bin/env python3
"""Run the canonical quickstart (docs/QUICKSTART.md) exactly as written, and keep the
website's copy of it in sync.

    python3 scripts/drills/onboarding.py run --workdir DIR --out DIR [--repo-url URL]
    python3 scripts/drills/onboarding.py check-sync

`run` executes, in order and in ONE bash session (so `cd` and variables carry over as
they do for a reader typing them), every ```bash block of docs/QUICKSTART.md that is
preceded by a marker line

    <!-- step: NAME -->              the block must end with exit status 0
    <!-- step: NAME exit=any -->     the block's exit status is not checked

and checks the block's output against the ```text block marked `<!-- expect: NAME -->`
(each non-empty line must appear in the output, in order; `<…>` matches anything). It
records how long each block took and when it finished, counted from the start of the
first block, and writes summary.md and summary.json to --out. Nothing else is assumed:
a block that needs an earlier one's state gets it only from the reader's shell session.

The one substitution is `--repo-url`: CI clones the commit under test instead of the
published repository's default branch. It is recorded in the summary.

Output is redacted before it is printed or stored: agent keys (`cvx_…`) and any
`*_PASSWORD=` / `*_TOKEN=` value. The documented steps never print a credential; the
quickstart's seed prints the demo keys once, and those are redacted here.

`check-sync` fails if a ```bash block of the website's quickstart page is not, verbatim
(after removing indentation), a block of docs/QUICKSTART.md.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CANONICAL = ROOT / "docs" / "QUICKSTART.md"
WEBSITE = ROOT / "website" / "src" / "content" / "docs" / "quickstart.mdx"
PUBLISHED_URL = "https://github.com/Persistora-Labs/persistora-db"

FENCE = re.compile(r"^(?P<indent>[ \t]*)```(?P<lang>[A-Za-z0-9_-]*)[ \t]*$")
STEP = re.compile(r"^\s*<!--\s*step:\s*(?P<name>[a-z0-9-]+)(?P<opts>(?:\s+[a-z]+=\S+)*)\s*-->\s*$")
EXPECT = re.compile(r"^\s*<!--\s*expect:\s*(?P<name>[a-z0-9-]+)\s*-->\s*$")
SECRET_LINE = re.compile(r"\b([A-Z0-9_]*(?:PASSWORD|TOKEN))=\S+")
KEY = re.compile(r"cvx_[A-Za-z0-9_-]{8,}")


def redact(line: str) -> str:
    return SECRET_LINE.sub(r"\1=<redacted>", KEY.sub("cvx_<redacted>", line))


def blocks(path: Path) -> list[dict]:
    """Every fenced block: its language, dedented text, and the marker line before it."""
    lines = path.read_text(encoding="utf-8").splitlines()
    out, i = [], 0
    while i < len(lines):
        m = FENCE.match(lines[i])
        if not m or not m.group("lang"):
            i += 1
            continue
        indent, lang = m.group("indent"), m.group("lang")
        j = i + 1
        body = []
        while j < len(lines) and lines[j].strip() != "```":
            line = lines[j]
            body.append(line[len(indent):] if line.startswith(indent) else line.lstrip())
            j += 1
        # The marker is the closest non-empty line above the fence.
        k = i - 1
        while k >= 0 and not lines[k].strip():
            k -= 1
        marker = lines[k] if k >= 0 else ""
        out.append({"lang": lang, "text": "\n".join(body), "marker": marker, "line": i + 1})
        i = j + 1
    return out


def steps_of(path: Path) -> tuple[list[dict], dict[str, list[str]]]:
    steps, expects = [], {}
    for b in blocks(path):
        s = STEP.match(b["marker"])
        if s and b["lang"] == "bash":
            opts = dict(o.split("=", 1) for o in s.group("opts").split())
            steps.append({"name": s.group("name"), "code": b["text"], "exit": opts.get("exit", "0"), "line": b["line"]})
        e = EXPECT.match(b["marker"])
        if e and b["lang"] == "text":
            expects[e.group("name")] = [ln for ln in b["text"].splitlines() if ln.strip()]
    names = [s["name"] for s in steps]
    dup = {n for n in names if names.count(n) > 1}
    if dup:
        sys.exit(f"duplicate step names in {path}: {sorted(dup)}")
    unknown = set(expects) - set(names)
    if unknown:
        sys.exit(f"expect blocks without a step in {path}: {sorted(unknown)}")
    return steps, expects


def pattern(expected: str) -> re.Pattern:
    parts = re.split(r"(<[^<>]*>|…)", expected.strip())
    return re.compile("".join(".*?" if p.startswith("<") or p == "…" else re.escape(p) for p in parts if p))


def check_expected(output: list[str], expected: list[str]) -> str | None:
    """Each expected line must match some output line, in order. Returns the first miss."""
    pos = 0
    for exp in expected:
        rx = pattern(exp)
        while pos < len(output) and not rx.search(output[pos]):
            pos += 1
        if pos == len(output):
            return exp
        pos += 1
    return None


def run(args: argparse.Namespace) -> int:
    steps, expects = steps_of(CANONICAL)
    if not steps:
        sys.exit(f"no <!-- step: … --> blocks in {CANONICAL}")
    work, out_dir = Path(args.workdir).resolve(), Path(args.out).resolve()
    work.mkdir(parents=True, exist_ok=True)
    out_dir.mkdir(parents=True, exist_ok=True)
    substitutions = []
    script = ["# generated from docs/QUICKSTART.md by scripts/drills/onboarding.py"]
    for s in steps:
        code = s["code"]
        if args.repo_url and PUBLISHED_URL in code:
            code = code.replace(PUBLISHED_URL, args.repo_url)
            substitutions.append(f"{s['name']}: {PUBLISHED_URL} -> {args.repo_url}")
        script += [
            f"printf '\\n@@BEGIN {s['name']} %s\\n' \"$(date +%s%N)\"",
            "{",
            code,
            "}",
            f"printf '\\n@@END {s['name']} %s %s\\n' \"$?\" \"$(date +%s%N)\"",
        ]
    script_path = out_dir / "quickstart-steps.sh"
    script_path.write_text("\n".join(script) + "\n", encoding="utf-8")

    env = {k: v for k, v in os.environ.items() if not k.startswith(("PERSISTORA_", "COGNIVEX_"))}
    env["TERM"] = "dumb"
    t0 = time.time_ns()
    per_step: dict[str, dict] = {s["name"]: {"output": []} for s in steps}
    current = None
    proc = subprocess.Popen(["bash", str(script_path)], cwd=work, env=env, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    assert proc.stdout is not None
    for raw in proc.stdout:
        line = redact(raw.rstrip("\n"))
        m = re.match(r"^@@(BEGIN|END) (\S+) (\S+)(?: (\S+))?$", line)
        if m and m.group(2) in per_step:
            kind, name = m.group(1), m.group(2)
            if kind == "BEGIN":
                current = name
                per_step[name]["start_ns"] = int(m.group(3))
                print(f"\n=== step {name}", flush=True)
            else:
                per_step[name]["rc"] = int(m.group(3))
                per_step[name]["end_ns"] = int(m.group(4))
                current = None
            continue
        if current:
            per_step[current]["output"].append(line)
        print(line, flush=True)
    proc.wait(timeout=args.timeout)

    results, failed = [], False
    for s in steps:
        r = per_step[s["name"]]
        rc = r.get("rc")
        problem = None
        if rc is None:
            problem = "did not run to the end"
        elif s["exit"] != "any" and rc != int(s["exit"]):
            problem = f"exit {rc}, documented {s['exit']}"
        else:
            miss = check_expected(r["output"], expects.get(s["name"], []))
            if miss is not None:
                problem = f"expected output not found: {miss!r}"
        failed |= problem is not None
        results.append({
            "step": s["name"], "doc_line": s["line"], "exit": rc,
            "seconds": round((r.get("end_ns", 0) - r.get("start_ns", 0)) / 1e9, 1) if rc is not None else None,
            "finished_after_s": round((r["end_ns"] - t0) / 1e9, 1) if rc is not None else None,
            "checked_lines": len(expects.get(s["name"], [])),
            "problem": problem,
        })
    summary = {"document": "docs/QUICKSTART.md", "substitutions": substitutions, "steps": results,
               "passed": not failed}
    (out_dir / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    md = ["| step | doc line | exit | seconds | done after (s) | expected lines | result |", "|---|---|---|---|---|---|---|"]
    for r in results:
        md.append(f"| {r['step']} | {r['doc_line']} | {r['exit']} | {r['seconds']} | {r['finished_after_s']} | "
                  f"{r['checked_lines']} | {'ok' if not r['problem'] else 'FAIL: ' + r['problem']} |")
    md += ["", "Substitutions: " + ("; ".join(substitutions) or "none")]
    (out_dir / "summary.md").write_text("\n".join(md) + "\n", encoding="utf-8")
    for name, r in per_step.items():
        (out_dir / f"step-{name}.log").write_text("\n".join(r["output"]) + "\n", encoding="utf-8")
    print("\n" + "\n".join(md))
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as f:
            f.write("### docs/QUICKSTART.md, executed\n\n" + "\n".join(md) + "\n")
    return 1 if failed else 0


def check_sync(_: argparse.Namespace) -> int:
    canonical = {b["text"].strip() for b in blocks(CANONICAL) if b["lang"] == "bash"}
    steps_of(CANONICAL)  # markers well-formed
    bad = [b for b in blocks(WEBSITE) if b["lang"] == "bash" and b["text"].strip() not in canonical]
    for b in bad:
        print(f"{WEBSITE.relative_to(ROOT)}:{b['line']}: bash block is not in docs/QUICKSTART.md:\n{b['text']}\n")
    if bad:
        print("The website's quickstart must use the canonical commands (docs/QUICKSTART.md) verbatim.")
        return 1
    print(f"ok: every bash block of {WEBSITE.relative_to(ROOT)} is in docs/QUICKSTART.md")
    return 0


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--workdir", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--repo-url")
    r.add_argument("--timeout", type=int, default=3600)
    sub.add_parser("check-sync")
    args = p.parse_args()
    return run(args) if args.cmd == "run" else check_sync(args)


if __name__ == "__main__":
    sys.exit(main())
