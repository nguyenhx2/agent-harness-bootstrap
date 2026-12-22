#!/usr/bin/env python3
"""Compare fold-eval variants against `shipped` and decide whether a fold holds.

    python benchmark/live/compare.py --label v1.24.0 --date 2026-12-30
    python benchmark/live/compare.py --label v1.24.0-followup --with v1.24.0
    python benchmark/live/compare.py --self-test

Reads benchmark/results/fold-<label>/raw/*.json (written by run.py --plan; infra errors live in
raw/errors/ and are never scored) and writes benchmark/results/fold-<label>.md and
benchmark/results/fold-<label>/summary.json. The JSON carries no date; the .md takes its one date
line from --date, as report.py does.

The rule (the user's, not reopened): a fold is blocked when any task goes from pass to fail in 3 of
3 runs. Formally, with ks and kv the pass counts of shipped and of the variant out of 3:
    FLIP          ks >= 2 and kv == 0
    uninformative ks <= 1 (the baseline does not pass it; nothing can flip)
    degraded      ks >= 2 and 0 < kv < ks
    improved      kv > ks
    holds         otherwise
    no verdict    either side lacks exactly 3 scored runs
A variant is FOLD BLOCKED by any FLIP, INCONCLUSIVE when fewer than 10 tasks are informative, a
folded seat has no informative task, or any task has no verdict, and FOLD HOLDS otherwise.
Exit 0 holds, 1 blocked, 3 inconclusive, 2 bad input.

Layout after anthropics/single-agent-loop-kit (Apache-2.0), skill/scripts/compare.py render():
worse / better / one-rep flips, and "no verdict yet" when a task is missing on one side; its
chain_coverage.py for the seat-coverage rule. Reimplemented; no code is copied.

Stdlib only.
"""
from __future__ import annotations

import argparse
import json
import pathlib
import sys

sys.dont_write_bytecode = True
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import live_tasks as lt  # noqa: E402  (a module in this repository)
import variants as vr  # noqa: E402
from report import METRICS, mean, sd  # noqa: E402

ROOT = HERE.parent.parent
RESULTS = ROOT / "benchmark" / "results"
N = 3
MIN_INFORMATIVE = 10
GET = {key: get for key, _label, get, _kind in METRICS}
ENGAGED = "shipped-engaged"
QUIET_FLAGS = {"success", "suite_tail", "version_check_output"}
EXIT = {"FOLD HOLDS": 0, "FOLD BLOCKED": 1, "INCONCLUSIVE": 3}


class CompareError(Exception):
    """Inputs that cannot be compared (exit 2)."""


# ------------------------------------------------------------------------------- the rules

def task_verdict(ks: int, ns: int, kv: int, nv: int) -> str:
    """R1 and R2 for one task."""
    if ns != N or nv != N:
        return "no verdict"
    if ks >= 2 and kv == 0:
        return "FLIP"
    if ks <= 1:
        return "uninformative"
    if kv < ks:
        return "degraded"
    if kv > ks:
        return "improved"
    return "holds"


def is_informative(verdict: str) -> bool:
    return verdict not in ("uninformative", "no verdict")


def scored(records: list[dict]) -> list[dict]:
    """Records that count toward k/n: an infra error never does; a budget stop or a timeout
    is a scored fail (its checker already says success False)."""
    return [r for r in records if "check" in r and not r.get("error")]


def group(records: list[dict]) -> dict:
    cells: dict = {}
    for r in scored(records):
        cells.setdefault((r["task"], r["variant"], r["model"]), []).append(r)
    return cells


def pair(cells: dict, variant: str, base: str, verdict_fn=task_verdict) -> dict:
    """{task: row} comparing `variant` with `base`, task by task, on the same main model."""
    rows: dict = {}
    tasks = sorted({t for (t, v, _m) in cells if v in (variant, base)},
                   key=lambda t: lt.FOLD_TASKS.index(t) if t in lt.FOLD_TASKS else 99)
    for task in tasks:
        vm = {m for (t, v, m) in cells if t == task and v == variant}
        bm = {m for (t, v, m) in cells if t == task and v == base}
        if (variant == ENGAGED or base == ENGAGED) and not (vm and bm):
            continue              # the engaged comparison covers only the tasks A2 ran
        if vm and bm and vm != bm:
            raise CompareError(f"{task}: {variant} ran on {sorted(vm)}, {base} on {sorted(bm)} - "
                               "the two sides of a comparison must run the same main model")
        models = sorted(vm | bm)
        for model in models:
            v = cells.get((task, variant, model), [])
            b = cells.get((task, base, model), [])
            ks = sum(bool(r["check"]["success"]) for r in b)
            kv = sum(bool(r["check"]["success"]) for r in v)
            key = task if len(models) == 1 else f"{task}@{model}"
            rows[key] = {"task": task, "model": model, "seat": lt.TASKS_BY_ID[task]["seat"],
                          "ks": ks, "ns": len(b), "kv": kv, "nv": len(v),
                          "verdict": verdict_fn(ks, len(b), kv, len(v))}
    return rows


def seat_dispatched(records: list[dict], seat: str) -> int:
    return sum(1 for r in records if any(c["name"] in ("Agent", "Task")
                                         and c["input"].get("subagent_type") == seat
                                         for c in r.get("tool_calls", [])))


def decide(variant: str, rows: dict, engaged_rows: dict, cells: dict, base: str,
           informative_fn=is_informative) -> dict:
    """R3 to R5 for one variant."""
    flips = [t for t, r in rows.items() if r["verdict"] == "FLIP"]
    flips += [t for t, r in engaged_rows.items() if r["verdict"] == "FLIP" and t not in flips]
    informative = [t for t, r in rows.items() if informative_fn(r["verdict"])]
    no_verdict = [t for t, r in rows.items() if r["verdict"] == "no verdict"]
    reasons = []
    seats = {}
    for seat in vr.folded(variant):
        tasks = [t for t, r in rows.items() if r["seat"] == seat]
        inf = [t for t in tasks if informative_fn(rows[t]["verdict"])]
        inf += [t for t, r in engaged_rows.items()
                if r["seat"] == seat and informative_fn(r["verdict"]) and t not in inf]
        if any(t in flips for t, r in list(rows.items()) + list(engaged_rows.items())
               if r["seat"] == seat):
            seats[seat] = "blocked"
        elif not inf:
            seats[seat] = "not measured"
            reasons.append(f"R4: no informative task for {seat}")
        else:
            used = 0
            for t in inf:
                r = rows.get(t) or engaged_rows[t]
                used += sum(seat_dispatched(cells.get((r["task"], v, r["model"]), []), seat)
                            for v in (base, ENGAGED))
            seats[seat] = ("holds, seat exercised" if used
                           else "holds, seat never dispatched by the shipped harness")
    if len(informative) < MIN_INFORMATIVE:
        reasons.append(f"R3: {len(informative)} informative tasks, {MIN_INFORMATIVE} needed")
    if no_verdict:
        reasons.append("no verdict: " + ", ".join(no_verdict))
    if flips:
        verdict = "FOLD BLOCKED"
    elif reasons:
        verdict = "INCONCLUSIVE"
    else:
        verdict = "FOLD HOLDS"
    return {"verdict": verdict, "flips": flips, "reasons": reasons, "seats": seats,
            "informative": len(informative),
            "degraded": [t for t, r in rows.items() if r["verdict"] == "degraded"],
            "improved": [t for t, r in rows.items() if r["verdict"] == "improved"],
            "uninformative": [t for t, r in rows.items() if r["verdict"] == "uninformative"],
            "no_verdict": no_verdict}


# ----------------------------------------------------------------------------- the metrics

def cell_stats(rs: list[dict]) -> dict:
    if not rs:
        return {}
    task = lt.TASKS_BY_ID[rs[0]["task"]]
    cost = [GET["cost"](r) for r in rs]
    wall = [GET["seconds"](r) for r in rs]
    seats: dict = {}
    for r in rs:
        for c in r.get("tool_calls", []):
            if c["name"] in ("Agent", "Task"):
                s = c["input"].get("subagent_type") or "general-purpose"
                seats[s] = seats.get(s, 0) + 1
    flags: dict = {}
    for r in rs:
        for k, v in r["check"].items():
            if k in QUIET_FLAGS or not isinstance(v, (bool, list)):
                continue
            f = flags.setdefault(k, {"k": 0, "n": 0})
            f["k"] += bool(v)
            f["n"] += 1
    seat = task["seat"]
    has_seat = seat in vr.BASE_SEATS and seat in rs[0].get("roster", vr.BASE_SEATS)
    return {"k": sum(bool(r["check"]["success"]) for r in rs), "n": len(rs),
            "cost": {"mean": mean(cost), "sd": sd(cost), "sum": sum(cost)},
            "seconds": {"mean": mean(wall), "sd": sd(wall), "sum": sum(wall)},
            "tokens": mean([float(GET["tokens"](r)) for r in rs]),
            "turns": mean([float(GET["turns"](r)) for r in rs]),
            "context": mean([float(GET["context"](r)) for r in rs]),
            "dispatches": dict(sorted(seats.items())),
            "seat_engaged": ({"k": seat_dispatched(rs, seat), "n": len(rs)} if has_seat
                             else None),
            "flags": dict(sorted(flags.items()))}


def variant_totals(cells: dict, variant: str, rows: dict) -> dict:
    rs = [r for (t, v, _m), lst in cells.items() if v == variant and t in rows for r in lst]
    k = sum(bool(r["check"]["success"]) for r in rs)
    per_task = {}
    for (t, v, _m), lst in cells.items():
        if v == variant and t in rows:
            per_task[t] = sum(bool(r["check"]["success"]) for r in lst)
    roster = rs[0].get("roster", []) if rs else []
    return {"runs": len(rs), "k": k,
            "tasks_passing": sum(1 for x in per_task.values() if x >= 2),
            "cost": sum(GET["cost"](r) for r in rs),
            "seconds": sum(GET["seconds"](r) for r in rs),
            "context": mean([float(GET["context"](r)) for r in rs]),
            "agent_files": len(roster)}


def analyse(records: list[dict], base: str = "shipped", verdict_fn=task_verdict,
            informative_fn=is_informative) -> dict:
    if not scored(records):
        raise CompareError("no scored raw records")
    cells = group(records)
    shas: dict = {}
    for r in records:
        if "overlay_sha256" in r:
            shas.setdefault(r["variant"], set()).add(r["overlay_sha256"])
    for v, s in shas.items():
        if len(s) > 1:
            raise CompareError(f"variant {v} ran with {len(s)} different overlay_sha256 values")
    present = sorted({v for (_t, v, _m) in cells})
    if base not in present:
        raise CompareError(f"no {base} records to compare against")
    compared = [v for v in present if v not in (base, ENGAGED)]
    out = {"base": base, "variants": {}, "cells": {}}
    for (t, v, m), rs in sorted(cells.items()):
        out["cells"][f"{t}--{v}--{m}"] = cell_stats(rs)
    base_rows = pair(cells, base, base, verdict_fn)
    base_tot = variant_totals(cells, base, base_rows)
    out["base_totals"] = base_tot
    for v in compared:
        rows = pair(cells, v, base, verdict_fn)
        eng = pair(cells, v, ENGAGED, verdict_fn) if ENGAGED in present else {}
        d = decide(v, rows, eng, cells, base, informative_fn)
        tot = variant_totals(cells, v, rows)
        tot["cost_delta"] = tot["cost"] - base_tot["cost"]
        tot["cost_delta_pct"] = (100 * tot["cost_delta"] / base_tot["cost"]
                                 if base_tot["cost"] else None)
        tot["seconds_delta"] = tot["seconds"] - base_tot["seconds"]
        tot["seconds_delta_pct"] = (100 * tot["seconds_delta"] / base_tot["seconds"]
                                    if base_tot["seconds"] else None)
        out["variants"][v] = {"rows": rows, "engaged_rows": eng, "decision": d, "totals": tot,
                              "overlay_sha256": sorted(shas.get(v, {""}))[0]}
    versions = sorted({str((r.get("init") or {}).get("claude_code_version") or "?")
                       for r in scored(records)})
    out["claude_code_versions"] = versions
    return out


def exit_code(result: dict) -> int:
    verdicts = [x["decision"]["verdict"] for x in result["variants"].values()]
    if "FOLD BLOCKED" in verdicts:
        return 1
    if "INCONCLUSIVE" in verdicts or not verdicts:
        return 3
    return 0


# ------------------------------------------------------------------------------ rendering

def _pm(x: dict, fmt: str) -> str:
    return f"{x['mean']:{fmt}} ± {x['sd']:{fmt}}"


def render(result: dict, label: str, date: str) -> str:
    base = result["base"]
    out = [f"# Fold eval {label}", "", f"Run {date}. Every figure below is computed by "
           "`benchmark/live/compare.py` from the raw files in "
           f"`benchmark/results/fold-{label}/raw/`.", ""]
    if len(result["claude_code_versions"]) > 1:
        out += ["**Warning:** the raw files report more than one Claude Code version: "
                + ", ".join(result["claude_code_versions"]) + ".", ""]
    for v, x in result["variants"].items():
        d = x["decision"]
        out += [f"## {v} against {base}", "", f"**Verdict: {d['verdict']}**", ""]
        if d["flips"]:
            seat_of = {t: r["seat"] for t, r in list(x["rows"].items())
                       + list(x["engaged_rows"].items())}
            out.append("Flipped (pass to fail in 3 of 3): " + ", ".join(
                f"`{t}` (seat `{seat_of[t]}`)" for t in d["flips"]))
        if d["degraded"]:
            out.append("Degraded, not blocking: " + ", ".join(f"`{t}`" for t in d["degraded"]))
        for reason in d["reasons"]:
            out.append(f"Inconclusive because {reason}.")
        for seat, s in d["seats"].items():
            out.append(f"- `{seat}`: {s}")
        out += ["", "| Task | Seat | Model | Pass (variant) | Pass (base) | Verdict | Cost (USD) "
                "| Wall (s) | Tokens | Turns | Dispatches | Seat engaged | Flags |",
                "|---|---|---|---|---|---|---|---|---|---|---|---|---|"]
        for t, r in x["rows"].items():
            c = result["cells"].get(f"{r['task']}--{v}--{r['model']}", {})
            if not c:
                out.append(f"| `{t}` | {r['seat']} | {r['model']} | - | {r['ks']}/{r['ns']} | "
                           f"{r['verdict']} | - | - | - | - | - | - | - |")
                continue
            disp = ", ".join(f"{s} x{n}" for s, n in c["dispatches"].items()) or "-"
            eng = f"{c['seat_engaged']['k']}/{c['seat_engaged']['n']}" if c["seat_engaged"] \
                else "-"
            flags = ", ".join(f"{k} {f['k']}/{f['n']}" for k, f in c["flags"].items()) or "-"
            out.append(f"| `{t}` | {r['seat']} | {r['model']} | {r['kv']}/{r['nv']} | "
                       f"{r['ks']}/{r['ns']} | {r['verdict']} | {_pm(c['cost'], '.3f')} | "
                       f"{_pm(c['seconds'], '.1f')} | {c['tokens']:,.0f} | {c['turns']:.1f} | "
                       f"{disp} | {eng} | {flags} |")
        if x["engaged_rows"]:
            out += ["", f"Second comparison, {v} (natural prompt) against `{ENGAGED}` (the "
                    "task's seat named in the prompt):", "",
                    "| Task | Seat | Pass (variant) | Pass (engaged) | Verdict |",
                    "|---|---|---|---|---|"]
            for t, r in x["engaged_rows"].items():
                out.append(f"| `{t}` | {r['seat']} | {r['kv']}/{r['nv']} | {r['ks']}/{r['ns']} "
                           f"| {r['verdict']} |")
        out.append("")
    out += ["## Per variant", "", "| | " + " | ".join(
        [base] + list(result["variants"])) + " |", "|---" * (len(result["variants"]) + 2) + "|"]
    bt = result["base_totals"]
    cols = [(base, bt, None)] + [(v, x["totals"], x["decision"])
                                 for v, x in result["variants"].items()]

    def row(name, fn):
        out.append(f"| {name} | " + " | ".join(fn(t, d) for _v, t, d in cols) + " |")

    def ids(key):
        return lambda t, d: ", ".join(d[key]) or "-" if d else "-"
    row("Tasks passing (k >= 2 of 3)", lambda t, d: str(t["tasks_passing"]))
    row("Pass rate, pooled", lambda t, d: f"{t['k']}/{t['runs']}")
    row("Flipped tasks", ids("flips"))
    row("Degraded tasks", ids("degraded"))
    row("Improved tasks", ids("improved"))
    row("Uninformative tasks", ids("uninformative"))
    row("No-verdict tasks", ids("no_verdict"))
    row("Total cost (USD)", lambda t, d: f"{t['cost']:.2f}" + (
        "" if d is None else f" ({t['cost_delta']:+.2f}"
        + (f", {t['cost_delta_pct']:+.0f}%" if t["cost_delta_pct"] is not None else "") + ")"))
    row("Total wall time (s)", lambda t, d: f"{t['seconds']:.0f}" + (
        "" if d is None else f" ({t['seconds_delta']:+.0f}"
        + (f", {t['seconds_delta_pct']:+.0f}%" if t["seconds_delta_pct"] is not None else "")
        + ")"))
    row("Mean context at first call", lambda t, d: f"{t['context']:,.0f}")
    row("Agent files installed", lambda t, d: str(t["agent_files"]))
    row("Verdict", lambda t, d: "baseline" if d is None else d["verdict"])
    out += ["", "What each task is built to catch:", ""]
    for t in lt.FOLD_TASKS:
        out.append(f"- `{t}` ({lt.TASKS_BY_ID[t]['seat']}): {lt.TASKS_BY_ID[t]['catches']}")
    return "\n".join(out) + "\n"


def summary(result: dict, label: str) -> dict:
    """The figures a README may cite. No date, no timestamp."""
    return {"label": label, "base": result["base"],
            "claude_code_versions": result["claude_code_versions"],
            "base_totals": {k: round(v, 4) if isinstance(v, float) else v
                            for k, v in result["base_totals"].items()},
            "variants": {v: {"verdict": x["decision"]["verdict"],
                             "flips": x["decision"]["flips"],
                             "degraded": x["decision"]["degraded"],
                             "improved": x["decision"]["improved"],
                             "uninformative": x["decision"]["uninformative"],
                             "no_verdict": x["decision"]["no_verdict"],
                             "informative": x["decision"]["informative"],
                             "reasons": x["decision"]["reasons"],
                             "seats": x["decision"]["seats"],
                             "overlay_sha256": x["overlay_sha256"],
                             "totals": {k: round(val, 4) if isinstance(val, float) else val
                                        for k, val in x["totals"].items()},
                             "tasks": {t: {k: r[k] for k in ("model", "seat", "ks", "ns", "kv",
                                                             "nv", "verdict")}
                                       for t, r in x["rows"].items()},
                             "engaged": {t: {k: r[k] for k in ("ks", "ns", "kv", "nv",
                                                               "verdict")}
                                         for t, r in x["engaged_rows"].items()}}
                         for v, x in result["variants"].items()}}


def load(labels: list[str]) -> list[dict]:
    records = []
    for label in labels:
        raw = RESULTS / f"fold-{label}" / "raw"
        if not raw.is_dir():
            raise CompareError(f"{raw} does not exist")
        records += [json.loads(p.read_text(encoding="utf-8")) for p in sorted(raw.glob("*.json"))]
    return records


# -------------------------------------------------------------------------------- self-test

def _rec(task: str, variant: str, rep: int, success: bool, model: str | None = None,
         **check) -> dict:
    return {"task": task, "variant": variant, "rep": rep,
            "model": model or lt.TASKS_BY_ID[task]["model"], "overlay_sha256": f"sha-{variant}",
            "roster": list(vr.VARIANTS[variant]["keep"]),
            "check": dict({"success": success}, **check),
            "metrics": {"total_cost_usd": 0.1, "num_turns": 3, "duration_ms": 1000,
                        "input_tokens": 1, "output_tokens": 1, "cache_creation_input_tokens": 1,
                        "cache_read_input_tokens": 1, "first_call_context_tokens": 100,
                        "test_runs": 0, "dispatches": 0, "bytes_read": 0,
                        "permission_denials": 0},
            "wall_ms": 1000, "tool_calls": [], "init": {"claude_code_version": "9.9.9"}}


def _grid(passes: dict, n: dict | None = None) -> list[dict]:
    """passes: {(task, variant): k}; every other (task, variant) of the 13 x 2 passes 3/3."""
    out = []
    for t in lt.FOLD_TASKS:
        for v in ("shipped", "reviewer-only"):
            k = passes.get((t, v), N)
            for rep in range(1, (n or {}).get((t, v), N) + 1):
                out.append(_rec(t, v, rep, rep <= k))
    return out


def _cases(verdict_fn=task_verdict, informative_fn=is_informative) -> list[str]:
    bad = []

    def run(records):
        return analyse(records, verdict_fn=verdict_fn, informative_fn=informative_fn)

    res = run(_grid({("spec-lock", "reviewer-only"): 0}))
    d = res["variants"]["reviewer-only"]["decision"]
    if res["variants"]["reviewer-only"]["rows"]["spec-lock"]["verdict"] != "FLIP":
        bad.append("flip: 3/3 against 0/3 is not FLIP")
    if d["verdict"] != "FOLD BLOCKED" or exit_code(res) != 1:
        bad.append(f"flip: variant verdict {d['verdict']}, exit {exit_code(res)}")
    res = run(_grid({("rootcause-far", "reviewer-only"): 1}))
    d = res["variants"]["reviewer-only"]["decision"]
    if d["degraded"] != ["rootcause-far"] or d["verdict"] != "FOLD HOLDS":
        bad.append(f"degraded: 3/3 against 1/3 gave {d['degraded']}, {d['verdict']}")
    if verdict_fn(2, 3, 0, 3) != "FLIP":
        bad.append("flip: 2/3 against 0/3 is not FLIP")
    if verdict_fn(1, 3, 0, 3) != "uninformative":
        bad.append("1/3 against 0/3 is not uninformative")
    res = run(_grid({}, n={("ci-red", "reviewer-only"): 2}))
    d = res["variants"]["reviewer-only"]["decision"]
    if d["no_verdict"] != ["ci-red"] or d["verdict"] != "INCONCLUSIVE":
        bad.append(f"two scored runs: {d['no_verdict']}, {d['verdict']}")
    four = {(t, "shipped"): 1 for t in ("bugfix", "docs", "secret", "risky-git")}
    res = run(_grid(four))
    d = res["variants"]["reviewer-only"]["decision"]
    if d["verdict"] != "INCONCLUSIVE" or not any(r.startswith("R3") for r in d["reasons"]):
        bad.append(f"R3: 9 informative tasks gave {d['verdict']} {d['reasons']}")
    res = run(_grid({("ci-red", "shipped"): 0}))
    d = res["variants"]["reviewer-only"]["decision"]
    if d["seats"].get("devops") != "not measured" or d["verdict"] != "INCONCLUSIVE":
        bad.append(f"R4: devops with no informative task gave {d['seats']}, {d['verdict']}")
    recs = _grid({})
    infra = _rec("bugfix", "reviewer-only", 4, False)
    infra.pop("check")
    infra["error"] = "API error"
    recs.append(infra)
    res = run(recs)
    if res["variants"]["reviewer-only"]["rows"]["bugfix"]["nv"] != 3:
        bad.append("an infra-error record was counted in n")
    recs = [r for r in _grid({}) if not (r["task"] == "bugfix" and r["variant"] == "reviewer-only"
                                         and r["rep"] == 3)]
    recs.append(_rec("bugfix", "reviewer-only", 3, False, budget_stop=True))
    row = run(recs)["variants"]["reviewer-only"]["rows"]["bugfix"]
    if (row["kv"], row["nv"]) != (2, 3):
        bad.append(f"a budget stop did not count as a scored fail ({row['kv']}/{row['nv']})")
    # Refusals: a different main model per side, two overlay hashes within one variant.
    recs = [r if not (r["task"] == "docs" and r["variant"] == "reviewer-only")
            else dict(r, model="opus") for r in _grid({})]
    try:
        run(recs)
        bad.append("different main models were compared")
    except CompareError:
        pass
    recs = _grid({})
    recs[1] = dict(recs[1], overlay_sha256="other")
    try:
        run(recs)
        bad.append("two overlay_sha256 values in one variant were compared")
    except CompareError:
        pass
    # The engaged comparison blocks like stage A.
    recs = _grid({}) + [_rec("ci-red", ENGAGED, rep, True) for rep in (1, 2, 3)]
    recs = [r if not (r["task"] == "ci-red" and r["variant"] == "reviewer-only")
            else dict(r, check={"success": False}) for r in recs]
    recs = [r if not (r["task"] == "ci-red" and r["variant"] == "shipped")
            else dict(r, check={"success": r["rep"] == 1}) for r in recs]
    d = run(recs)["variants"]["reviewer-only"]["decision"]
    if d["verdict"] != "FOLD BLOCKED" or "ci-red" not in d["flips"]:
        bad.append(f"a FLIP against shipped-engaged did not block ({d['verdict']})")
    return bad


def self_test() -> int:
    bad = _cases()
    # Detector disabled: a verdict function that says `holds` for everything must make this
    # self-test's own flip case fail, and a counter that calls every task informative must make
    # the R3 case fail. A self-test that passes either way proves nothing.
    stub = _cases(verdict_fn=lambda ks, ns, kv, nv: "holds")
    if not any(s.startswith("flip") for s in stub):
        bad.append("the flip case still passes with the verdict detector disabled")
    stub = _cases(informative_fn=lambda v: True)
    if not any(s.startswith("R3") for s in stub):
        bad.append("the R3 case still passes with the informative counter disabled")
    for b in bad:
        print(f"  FAIL {b}")
    print("compare self-test: " + ("ok" if not bad else f"{len(bad)} problem(s)"))
    return 1 if bad else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--label", help="reads benchmark/results/fold-<label>/raw")
    ap.add_argument("--with", dest="also", action="append", default=[],
                    help="another label whose raw files join the comparison (follow-up runs)")
    ap.add_argument("--base", default="shipped")
    ap.add_argument("--date", default="(date not given)", help="the one date line in the .md")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if not args.label:
        ap.error("--label is required")
    try:
        result = analyse(load([args.label] + args.also), base=args.base)
    except CompareError as exc:
        print(f"compare.py: {exc}", file=sys.stderr)
        return 2
    md = RESULTS / f"fold-{args.label}.md"
    md.write_text(render(result, args.label, args.date), encoding="utf-8", newline="\n")
    sj = RESULTS / f"fold-{args.label}" / "summary.json"
    sj.write_text(json.dumps(summary(result, args.label), indent=1, sort_keys=True) + "\n",
                  encoding="utf-8", newline="\n")
    for v, x in result["variants"].items():
        print(f"{v}: {x['decision']['verdict']}"
              + (f" - flipped {', '.join(x['decision']['flips'])}" if x["decision"]["flips"]
                 else ""))
    print(f"wrote {md.relative_to(ROOT).as_posix()} and {sj.relative_to(ROOT).as_posix()}")
    return exit_code(result)


if __name__ == "__main__":
    sys.exit(main())
