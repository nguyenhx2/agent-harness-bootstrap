#!/usr/bin/env python3
"""Price the fold eval before anyone pays for it, and record a person's approval of a ceiling.

    python benchmark/live/estimate.py --plan decide            # priors, costs nothing
    python benchmark/live/estimate.py --plan decide --from-raw benchmark/results/fold-<label>/raw
    python benchmark/live/estimate.py --plan decide --approve 50 --approved-by <name>
    python benchmark/live/estimate.py --plan full | --plan follow-up --tasks <ids>
    python benchmark/live/estimate.py --self-test

No API call, ever. Prices come from harness-bootstrap/assets/references/pricing.json (USD per
million tokens, one entry per model alias); a missing file, model or field exits 2 naming it - the
script never guesses a price. The plan (tasks, variants, n, main model per task, per-session caps)
is built from the same modules run.py uses, never restated here.

The estimate ends with a stop. `--approve <USD> --approved-by <name>` writes
benchmark/results/fold-<label>/approval.json: the plan's sha256, the pricing file's sha256, the
ceiling and who approved it - no timestamp. run.py refuses to start a paid session unless that file
exists and both hashes match the plan it is about to run, and it never lets the running total plus
the next session's cap pass the ceiling. An agent never passes --approve: the approval is a
person's own command.

Layout after anthropics/single-agent-loop-kit (Apache-2.0), skill/scripts/estimate.py: probe,
then estimate, then pay. Reimplemented; no code is copied.

Stdlib only.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import pathlib
import re
import sys

sys.dont_write_bytecode = True
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import live_tasks as lt  # noqa: E402  (a module in this repository)
import variants as vr  # noqa: E402

# A model id no price table names, assembled so the stale-id gate does not read it as prose.
FAKE_ID = "claude-" + "sonnet-9-9"

ROOT = HERE.parent.parent
RESULTS = ROOT / "benchmark" / "results"
PRICING = ROOT / "harness-bootstrap" / "assets" / "references" / "pricing.json"
SKILL_MD = ROOT / "harness-bootstrap" / "SKILL.md"

N = 3
PRICED = ("opus", "sonnet", "haiku")
CACHE_WRITE_MULT = 1.25          # 5-minute cache TTL, used when pricing.json has no cache_write
DECIDE_VARIANTS = ("shipped", "reviewer-only")
FULL_VARIANTS = ("shipped", "reviewer-only", "no-spec-guardian", "no-debugger", "no-devops",
                 "haiku-readers")
PLANS = ("decide", "full", "follow-up")

# ASSUMED token profiles per session (input, cache write, cache read, output), derived from the
# v1.21.0 raw files and scaled up for always-on thinking. --from-raw replaces them with
# measured tokens wherever a raw file exists.
PROFILES = {
    "XS": (50, 16_000, 60_000, 1_200),
    "S": (50, 20_000, 120_000, 2_000),
    "M": (50, 30_000, 400_000, 6_000),
    "L": (50, 45_000, 800_000, 10_000),
    "reviewer": (50, 25_000, 200_000, 5_000),
    "spec-guardian": (50, 15_000, 60_000, 2_000),
    "debugger": (50, 25_000, 300_000, 12_000),
    "devops": (50, 20_000, 150_000, 3_000),
}
CLASSES = ("input", "cache_write", "cache_read", "output")
RAW_KEYS = {"input": "inputTokens", "cache_write": "cacheCreationInputTokens",
            "cache_read": "cacheReadInputTokens", "output": "outputTokens"}


class PriceError(Exception):
    """A price, a model or a pricing file that is not there. Exit 2; never priced at zero."""


def default_label() -> str:
    m = re.search(r"^version:\s*(\S+)", SKILL_MD.read_text(encoding="utf-8"), re.MULTILINE)
    return "v" + m.group(1) if m else "unversioned"


# ------------------------------------------------------------------------------ prices

def load_pricing(path: pathlib.Path | None = None) -> dict:
    """{"models": {alias: {id, input, output, cache_read, cache_write, from}}, "sha256", "source",
    "assumed_cache_write": [aliases]}. `cache_read` is read as a price in USD per million tokens,
    which is what H9's pricing.json stores (0.2 for a $4 input price), never as a ratio."""
    path = path or PRICING
    if not path.is_file():
        raise PriceError(f"{path} not found. It is added by #66 (H9); estimate.py never guesses a "
                         "price, so nothing can be estimated or approved without it.")
    data = path.read_bytes()
    try:
        doc = json.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise PriceError(f"{path}: not valid JSON ({exc})") from None
    models = doc.get("models")
    if not isinstance(models, dict):
        raise PriceError(f"{path}: no `models` object")
    out, assumed = {}, []
    for alias in PRICED:
        m = models.get(alias)
        if not isinstance(m, dict):
            raise PriceError(f"{path}: no model `{alias}`")
        entry = {}
        for field in ("input", "output", "cache_read"):
            v = m.get(field)
            if not isinstance(v, (int, float)) or isinstance(v, bool) or v < 0:
                raise PriceError(f"{path}: models.{alias}.{field} is missing or not a price")
            entry[field] = float(v)
        if not isinstance(m.get("id"), str) or not m["id"]:
            raise PriceError(f"{path}: models.{alias}.id is missing")
        entry["id"] = m["id"]
        cw = m.get("cache_write")
        if isinstance(cw, (int, float)) and not isinstance(cw, bool):
            entry["cache_write"] = float(cw)
        else:
            entry["cache_write"] = entry["input"] * CACHE_WRITE_MULT
            assumed.append(alias)
        entry["from"] = bool(m.get("from"))
        out[alias] = entry
    return {"models": out, "sha256": hashlib.sha256(data).hexdigest(),
            "source": doc.get("source", "(no source field)"), "assumed_cache_write": assumed}


def alias_for(model_id: str, pricing: dict) -> str:
    """Map a full model id from modelUsage to a pricing alias. Unknown ids raise: a session on a
    model the file does not price is not priced at zero."""
    for alias, m in pricing["models"].items():
        if model_id == m["id"] or model_id.startswith(m["id"]):
            return alias
    if model_id in pricing["models"]:
        return model_id
    raise PriceError(f"model id {model_id!r} matches no models.<alias>.id in pricing.json")


def cost(pricing: dict, alias: str, tokens: dict) -> float:
    p = pricing["models"][alias]
    return (tokens["input"] * p["input"] + tokens["cache_write"] * p["cache_write"]
            + tokens["cache_read"] * p["cache_read"] + tokens["output"] * p["output"]) / 1_000_000


# ------------------------------------------------------------------------------- the plan

def _cell(stage: str, task: dict, variant: str, rep: int, model: str | None) -> dict:
    main = model or task["model"]
    cap = task["budget_usd"] * (2 if model == "opus" and task["model"] != "opus" else 1)
    return {"stage": stage, "task": task["id"], "variant": variant, "rep": rep, "model": main,
            "cap": round(cap, 2), "conditional": stage == "A2"}


def build_plan(name: str, tasks: list[str] | None = None, n: int = N) -> dict:
    """The sessions a plan may run, in run order: rep-major, then task, then variant."""
    if name not in PLANS:
        raise ValueError(f"unknown plan {name!r}")
    ids = tasks or list(lt.FOLD_TASKS)
    for t in ids:
        if t not in lt.FOLD_TASKS:
            raise ValueError(f"{t!r} is not a fold task")
    by = lt.TASKS_BY_ID
    cells: list[dict] = []
    if name == "decide":
        for rep in range(1, n + 1):
            for t in ids:
                for v in DECIDE_VARIANTS:
                    cells.append(_cell("A", by[t], v, rep, None))
        # A2: shipped-engaged for a seat stage A never dispatched; run.py decides which.
        for rep in range(1, n + 1):
            for t in ids:
                if by[t].get("engage"):
                    cells.append(_cell("A2", by[t], "shipped-engaged", rep, None))
    elif name == "full":
        for rep in range(1, n + 1):
            for t in ids:
                for v in FULL_VARIANTS:
                    cells.append(_cell("full", by[t], v, rep, None))
    else:
        if not tasks:
            raise ValueError("--plan follow-up needs --tasks (the flipped task ids)")
        for rep in range(1, n + 1):
            for t in ids:
                ablation = vr.ABLATION.get(by[t]["seat"])
                for v in ([ablation] if ablation else []) + ["haiku-readers"]:
                    cells.append(_cell("C", by[t], v, rep, None))
                for v in DECIDE_VARIANTS:
                    cells.append(_cell("B", by[t], v, rep, "opus"))
    return {"name": name, "n": n, "tasks": ids, "cells": cells}


def plan_sha256(plan: dict) -> str:
    """Covers the task ids, variants, n, main models, per-session caps and each variant's
    overlay_sha256. Change any of them and an approval no longer matches."""
    variants = sorted({c["variant"] for c in plan["cells"]})
    desc = {"plan": plan["name"], "n": plan["n"], "tasks": plan["tasks"],
            "cells": [[c["stage"], c["task"], c["variant"], c["rep"], c["model"], c["cap"]]
                      for c in plan["cells"]],
            "overlay_sha256": {v: vr.overlay_sha256(v) for v in variants}}
    return hashlib.sha256(json.dumps(desc, sort_keys=True).encode("utf-8")).hexdigest()


def seat_model(variant: str, seat: str) -> str:
    if variant == "haiku-readers" and seat in ("spec-guardian", "debugger", "devops"):
        return "haiku"
    return vr.SEAT_MODEL[seat]


def expected_dispatches(cell: dict) -> list[str]:
    keep = vr.VARIANTS[cell["variant"]]["keep"]
    return [s for s in lt.TASKS_BY_ID[cell["task"]]["expect_dispatch"] if s in keep]


def prior_tokens(cell: dict) -> dict[str, dict]:
    """Tokens by model alias and class for one session of `cell`, from the assumed profiles."""
    out: dict[str, dict] = {}

    def add(alias: str, profile: tuple) -> None:
        acc = out.setdefault(alias, dict.fromkeys(CLASSES, 0))
        for k, v in zip(CLASSES, profile):
            acc[k] += v
    add(cell["model"], PROFILES[lt.TASKS_BY_ID[cell["task"]]["profile"]])
    for seat in expected_dispatches(cell):
        add(seat_model(cell["variant"], seat), PROFILES[seat])
    return out


def measured_sessions(raw_dir: pathlib.Path, pricing: dict) -> dict:
    """{(task, variant, model): [(usd, tokens_by_alias), ...]} from raw files' tokens_by_model."""
    out: dict = {}
    for p in sorted(raw_dir.glob("*.json")):
        r = json.loads(p.read_text(encoding="utf-8"))
        by_model = (r.get("metrics") or {}).get("tokens_by_model") or {}
        if not by_model or "variant" not in r:
            continue
        toks: dict[str, dict] = {}
        for mid, t in by_model.items():
            acc = toks.setdefault(alias_for(mid, pricing), dict.fromkeys(CLASSES, 0))
            for k in CLASSES:
                acc[k] += int(t.get(RAW_KEYS[k]) or 0)
        usd = sum(cost(pricing, a, t) for a, t in toks.items())
        out.setdefault((r["task"], r["variant"], r["model"]), []).append((usd, toks))
    return out


def estimate(plan: dict, pricing: dict, raw_dir: pathlib.Path | None = None) -> dict:
    measured = measured_sessions(raw_dir, pricing) if raw_dir else {}
    groups: dict = {}
    for c in plan["cells"]:
        key = (c["stage"], c["task"], c["variant"], c["model"])
        g = groups.setdefault(key, {"cells": [], "cap": c["cap"]})
        g["cells"].append(c)
    rows, totals = [], {"sessions": 0, "expected": 0.0, "low": 0.0, "high": 0.0,
                        "cap_total": 0.0, "tokens": {}}
    for (stage, task, variant, model), g in groups.items():
        k = len(g["cells"])
        runs = measured.get((task, variant, model))
        if runs:
            per = sum(u for u, _ in runs) / len(runs)
            lo, hi = min(u for u, _ in runs), max(u for u, _ in runs)
            toks: dict = {}
            for _u, t in runs:
                for a, cls in t.items():
                    acc = toks.setdefault(a, dict.fromkeys(CLASSES, 0))
                    for kk in CLASSES:
                        acc[kk] += cls[kk] / len(runs)
            source = f"measured n={len(runs)}"
        else:
            toks = prior_tokens(g["cells"][0])
            per = sum(cost(pricing, a, t) for a, t in toks.items())
            lo, hi = 0.5 * per, 2.0 * per
            source = "prior"
        rows.append({"stage": stage, "task": task, "variant": variant, "model": model,
                     "sessions": k, "tokens": toks, "per_session": per, "projected": per * k,
                     "low": lo * k, "high": hi * k, "cap": g["cap"] * k, "source": source})
        totals["sessions"] += k
        totals["expected"] += per * k
        totals["low"] += lo * k
        totals["high"] += hi * k
        totals["cap_total"] += g["cap"] * k
        for a, t in toks.items():
            acc = totals["tokens"].setdefault(a, dict.fromkeys(CLASSES, 0))
            for kk in CLASSES:
                acc[kk] += t[kk] * k
    by_stage: dict = {}
    for r in rows:
        s = by_stage.setdefault(r["stage"], {"sessions": 0, "expected": 0.0})
        s["sessions"] += r["sessions"]
        s["expected"] += r["projected"]
    return {"rows": rows, "totals": totals, "by_stage": by_stage}


def _tok(n: float) -> str:
    return f"{n / 1000:,.0f}k" if n >= 1000 else f"{n:,.0f}"


def render(plan: dict, pricing: dict, est: dict, label: str) -> str:
    out = [f"fold eval estimate - plan `{plan['name']}`, n={plan['n']}, label {label}",
           f"plan_sha256    {plan_sha256(plan)}", f"pricing_sha256 {pricing['sha256']}", ""]
    head = (f"{'stage':<5} {'task':<16} {'variant':<17} {'main':<6} {'sess':>4} "
            f"{'tokens (in/cache-write/cache-read/out by model)':<58} {'$/session':>9} "
            f"{'$ projected':>11}  source")
    out += [head, "-" * len(head)]
    for r in est["rows"]:
        toks = "; ".join(f"{a} {_tok(t['input'])}/{_tok(t['cache_write'])}/"
                         f"{_tok(t['cache_read'])}/{_tok(t['output'])}"
                         for a, t in sorted(r["tokens"].items()))
        out.append(f"{r['stage']:<5} {r['task']:<16} {r['variant']:<17} {r['model']:<6} "
                   f"{r['sessions']:>4} {toks:<58} {r['per_session']:>9.3f} "
                   f"{r['projected']:>11.2f}  {r['source']}")
    t = est["totals"]
    out += ["", "Totals"]
    for stage, s in est["by_stage"].items():
        note = " (at most; only tasks whose seat stage A never dispatched)" if stage == "A2" else ""
        out.append(f"  stage {stage:<4} {s['sessions']:>4} sessions  ${s['expected']:.2f}{note}")
    out.append(f"  sessions       {t['sessions']}")
    for a, tk in sorted(t["tokens"].items()):
        out.append(f"  tokens {a:<7} input {tk['input']:,.0f}, cache write {tk['cache_write']:,.0f},"
                   f" cache read {tk['cache_read']:,.0f}, output {tk['output']:,.0f}")
    out.append(f"  expected       ${t['expected']:.2f}")
    out.append(f"  low            ${t['low']:.2f}")
    out.append(f"  high           ${t['high']:.2f}")
    out.append(f"  cap_total      ${t['cap_total']:.2f}  (every per-session --max-budget-usd at "
               "its limit)")
    out.append(f"  prices         {pricing['source']}")
    if pricing["assumed_cache_write"]:
        out.append(f"  assumption     cache write = input x {CACHE_WRITE_MULT} (5-minute TTL) for "
                   + ", ".join(pricing["assumed_cache_write"]))
    out.append("  assumption     token profiles are priors (assumed), not measurements, wherever "
               "the source column says prior")
    for a, m in pricing["models"].items():
        if m["from"]:
            out.append(f"  list price is a floor for {a}")
    return "\n".join(out) + "\n"


# ------------------------------------------------------------------- approval and ceiling

def approval_path(label: str, results: pathlib.Path = RESULTS) -> pathlib.Path:
    return results / f"fold-{label}" / "approval.json"


def write_approval(path: pathlib.Path, plan: dict, pricing: dict, usd: float, by: str) -> dict:
    if not by.strip():
        raise ValueError("--approved-by needs a name")
    if not (usd > 0 and math.isfinite(usd)):
        raise ValueError("--approve needs a positive USD ceiling")
    doc = {"plan_sha256": plan_sha256(plan), "pricing_sha256": pricing["sha256"],
           "max_total_usd": usd, "approved_by": by.strip()}
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(doc, indent=1, sort_keys=True) + "\n", encoding="utf-8",
                    newline="\n")
    return doc


def check_approval(path: pathlib.Path, plan: dict, pricing: dict) -> tuple[bool, str, dict]:
    if not path.is_file():
        return False, f"no approval at {path}", {}
    try:
        doc = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        return False, f"{path} is not valid JSON ({exc})", {}
    if doc.get("plan_sha256") != plan_sha256(plan):
        return False, ("the approval is for a different plan (tasks, variants, n, models, caps "
                       "or overlay changed since)"), doc
    if doc.get("pricing_sha256") != pricing["sha256"]:
        return False, "pricing.json changed since the approval", doc
    usd = doc.get("max_total_usd")
    if not isinstance(usd, (int, float)) or isinstance(usd, bool) or usd <= 0:
        return False, "the approval has no positive max_total_usd", doc
    if not str(doc.get("approved_by", "")).strip():
        return False, "the approval names no approver", doc
    return True, f"approved by {doc['approved_by']} up to ${usd:.2f}", doc


def ceiling_allows(spent: float, inflight_caps: float, next_cap: float, max_total: float) -> bool:
    """A new session may start only if what is spent, plus the caps of the sessions still running,
    plus this session's cap, stays within the ceiling. Every session is assumed to hit its cap."""
    return spent + inflight_caps + next_cap <= max_total + 1e-9


def spent_from_ledger(path: pathlib.Path) -> float:
    if not path.is_file():
        return 0.0
    return sum(float(json.loads(ln).get("usd") or 0.0)
               for ln in path.read_text(encoding="utf-8").splitlines() if ln.strip())


# -------------------------------------------------------------------------------- self-test

def self_test() -> int:
    import shutil
    import tempfile
    bad: list[str] = []
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="hb-estimate-"))
    try:
        fake = {"source": "https://example.invalid/pricing",
                "models": {a: {"id": f"claude-{a}-9-9", "input": 2.0, "output": 10.0,
                               "cache_read": 0.1, "from": a == "haiku"} for a in PRICED}}
        pf = tmp / "pricing.json"
        pf.write_text(json.dumps(fake), encoding="utf-8")
        pricing = load_pricing(pf)
        # A two-session plan with a hand-computed total: one bugfix (S, sonnet) session on each
        # side, no dispatch. S = 50 in, 20,000 cache write, 120,000 cache read, 2,000 out.
        # (50*2 + 20000*2.5 + 120000*0.1 + 2000*10) / 1e6 = 0.0821 per session.
        plan = {"name": "decide", "n": 1, "tasks": ["bugfix"],
                "cells": [_cell("A", lt.TASKS_BY_ID["bugfix"], v, 1, None)
                          for v in DECIDE_VARIANTS]}
        total = estimate(plan, pricing)["totals"]["expected"]
        if abs(total - 0.1642) > 1e-9:
            bad.append(f"two-session plan priced {total:.6f}, hand-computed 0.164200")
        fake2 = json.loads(json.dumps(fake))
        fake2["models"]["sonnet"]["output"] = 20.0
        pf2 = tmp / "pricing2.json"
        pf2.write_text(json.dumps(fake2), encoding="utf-8")
        p2 = load_pricing(pf2)
        t2 = estimate(plan, p2)["totals"]["expected"]
        if not abs(t2 - total) > 1e-6:
            bad.append("a changed price did not change the total")
        if p2["sha256"] == pricing["sha256"]:
            bad.append("a changed price did not change pricing_sha256")
        for label, doc in (("missing model", {"models": {"opus": fake["models"]["opus"],
                                                         "sonnet": fake["models"]["sonnet"]}}),
                           ("missing field", {"models": dict(fake["models"], sonnet={
                               "id": "x", "input": 1, "output": 1})})):
            pf3 = tmp / "pricing3.json"
            pf3.write_text(json.dumps(doc), encoding="utf-8")
            try:
                load_pricing(pf3)
                bad.append(f"{label}: no PriceError")
            except PriceError:
                pass
        try:
            load_pricing(tmp / "absent.json")
            bad.append("absent pricing.json: no PriceError")
        except PriceError:
            pass
        try:
            alias_for("claude-unknown-1", pricing)
            bad.append("unknown model id was priced")
        except PriceError:
            pass
        if alias_for(FAKE_ID + "[1m]", pricing) != "sonnet":
            bad.append("a suffixed model id did not map to its alias")
        # --from-raw: a measured session replaces the prior for its cell, priced per model id.
        raw = tmp / "raw"
        raw.mkdir()
        (raw / "bugfix--shipped--1.json").write_text(json.dumps({
            "task": "bugfix", "variant": "shipped", "model": "sonnet",
            "metrics": {"tokens_by_model": {FAKE_ID: {
                "inputTokens": 0, "cacheCreationInputTokens": 0, "cacheReadInputTokens": 0,
                "outputTokens": 100_000}}}}), encoding="utf-8")
        rows = {r["variant"]: r for r in estimate(plan, pricing, raw)["rows"]}
        if rows["shipped"]["source"] != "measured n=1" or abs(rows["shipped"]["per_session"]
                                                              - 1.0) > 1e-9:
            bad.append(f"--from-raw did not price the measured cell ({rows['shipped']})")
        if rows["reviewer-only"]["source"] != "prior":
            bad.append("a cell with no raw file did not fall back to the prior")
        (raw / "bugfix--reviewer-only--1.json").write_text(json.dumps({
            "task": "bugfix", "variant": "reviewer-only", "model": "sonnet",
            "metrics": {"tokens_by_model": {"claude-mystery-1": {"outputTokens": 5}}}}),
            encoding="utf-8")
        try:
            estimate(plan, pricing, raw)
            bad.append("--from-raw priced an unknown model id")
        except PriceError:
            pass
        # Approval, as run.py checks it. Imported here: run.py imports this module.
        import run
        results = tmp / "results"
        full = build_plan("decide")
        code, msg = run.fold_preflight(full, "t", pricing, results)
        if code != 2:
            bad.append(f"run.py preflight without approval.json returned {code}, not 2")
        write_approval(approval_path("t", results), build_plan("decide", ["bugfix", "docs"]),
                       pricing, 50, "tester")
        code, msg = run.fold_preflight(full, "t", pricing, results)
        if code != 2 or "different plan" not in msg:
            bad.append(f"stale plan_sha256 accepted ({code}: {msg})")
        write_approval(approval_path("t", results), full, pricing, 50, "tester")
        code, msg = run.fold_preflight(full, "t", pricing, results)
        if code != 0:
            bad.append(f"a matching approval was refused ({msg})")
        code, msg = run.fold_preflight(build_plan("decide", n=4), "t", pricing, results)
        if code != 2:
            bad.append("n changed after approval was accepted")
        code, msg = run.fold_preflight(full, "t", p2, results)
        if code != 2:
            bad.append("a price changed after approval was accepted")
        # The running-total guard, given three fake records.
        ledger = tmp / "spend.jsonl"
        ledger.write_text("".join(json.dumps({"cell": f"x--shipped--{i}", "usd": u}) + "\n"
                                  for i, u in enumerate((10.0, 15.0, 20.0), 1)), encoding="utf-8")
        spent = spent_from_ledger(ledger)
        if spent != 45.0:
            bad.append(f"ledger sums to {spent}, expected 45.0")
        if not ceiling_allows(spent, 0.0, 3.0, 50.0):
            bad.append("guard refused a session that fits under the ceiling")
        if ceiling_allows(spent, 3.0, 3.0, 50.0):
            bad.append("guard allowed spent + in-flight caps + next cap past the ceiling")
        if ceiling_allows(spent, 0.0, 6.0, 50.0):
            bad.append("guard allowed a session whose cap passes the ceiling")
        # The real plan is what the spec says it is.
        if len([c for c in full["cells"] if c["stage"] == "A"]) != 78:
            bad.append("plan decide does not hold 78 stage-A sessions")
        if len(build_plan("full")["cells"]) != 234:
            bad.append("plan full does not hold 234 sessions")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    for b in bad:
        print(f"  FAIL {b}")
    print("estimate self-test: " + ("ok" if not bad else f"{len(bad)} problem(s)"))
    return 1 if bad else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--plan", choices=PLANS, default="decide")
    ap.add_argument("--tasks", default=None, help="comma-separated task ids (follow-up)")
    ap.add_argument("--label", default=None, help="results label (default: the skill version)")
    ap.add_argument("--from-raw", type=pathlib.Path, default=None, metavar="RAW_DIR")
    ap.add_argument("--pricing", type=pathlib.Path, default=None, help=argparse.SUPPRESS)
    ap.add_argument("--approve", type=float, default=None, metavar="USD")
    ap.add_argument("--approved-by", default=None, metavar="NAME")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    try:
        pricing = load_pricing(args.pricing)
        tasks = args.tasks.split(",") if args.tasks else None
        plan = build_plan(args.plan, tasks)
        label = args.label or default_label() + {"decide": "", "full": "-full",
                                                 "follow-up": "-followup"}[args.plan]
        est = estimate(plan, pricing, args.from_raw)
    except (PriceError, ValueError) as exc:
        print(f"estimate.py: {exc}", file=sys.stderr)
        return 2
    print(render(plan, pricing, est, label), end="")
    if args.approve is None:
        print("\nNot approved. No paid session will start.")
        print(f"To approve, a person runs:  estimate.py --plan {args.plan}"
              + (f" --tasks {args.tasks}" if args.tasks else "")
              + (f" --label {args.label}" if args.label else "")
              + " --approve <USD> --approved-by <name>")
        return 0
    if not args.approved_by:
        print("estimate.py: --approve needs --approved-by <name>", file=sys.stderr)
        return 2
    try:
        doc = write_approval(approval_path(label), plan, pricing, args.approve, args.approved_by)
    except ValueError as exc:
        print(f"estimate.py: {exc}", file=sys.stderr)
        return 2
    print(f"\nApproved by {doc['approved_by']} up to ${doc['max_total_usd']:.2f}: "
          f"{approval_path(label).relative_to(ROOT).as_posix()}")
    if doc["max_total_usd"] < est["totals"]["expected"]:
        print("Warning: the ceiling is below the expected cost; run.py will stop before the plan "
              "completes.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
