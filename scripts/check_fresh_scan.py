#!/usr/bin/env python3
"""`harness-view scan` must understand the harness this repo ships today.

The scanner's golden files hold fixed trees. This gate scaffolds a fresh harness from the current
assets, once per hook flavor with and without the team pack, scans it, and compares the graph with the files on disk: every active
agent, rule, review checklist, command, skill and hook script is a node, every review checklist is
read by a seat, every edge joins two nodes (a `runs` edge to a script
that is not installed may dangle, SCHEMA.md), and at least one hook is wired. `assess` must also
have nothing to report: a repository should not start out marked down for what was generated here. A new asset shape the scanner cannot read fails here instead of in a user's window.

    python scripts/check_fresh_scan.py --binary tools/harness-view/target/debug/harness-view
    python scripts/check_fresh_scan.py --self-test

Exit 0 = the graph matches, 1 = it does not.
"""
from __future__ import annotations

import argparse
import copy
import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCAFFOLD = ROOT / "harness-bootstrap/scripts/scaffold.py"
EVAL = ROOT / "eval/guardrail_eval.py"      # its scaffold vars: one known-good set, not a copy
GRAPH = ".claude/state/harness-graph.json"
KINDS = (("agent", ".claude/agents", ("*.md",)),
         ("rule", ".claude/rules", ("*.md",)),
         ("review", ".claude/review", ("*.md",)),
         ("command", ".claude/commands", ("*.md",)),
         ("skill", ".claude/skills", ("*/SKILL.md",)),
         ("hook", ".claude/hooks", ("*.sh", "*.ps1")))


def on_disk(target: pathlib.Path) -> dict[str, set[str]]:
    return {kind: {p.relative_to(target).as_posix() for g in globs
                   for p in (target / folder).glob(g) if p.name != "README.md"}
            for kind, folder, globs in KINDS}


def problems(graph: dict, disk: dict[str, set[str]]) -> list[str]:
    out = []
    for kind, files in disk.items():
        if not files:
            out.append(f"the scaffold has no active {kind}: this gate would compare nothing")
        nodes = {n.get("file") for n in graph["nodes"] if n["type"] == kind}
        out += [f"{kind} {f} is on disk and not in the graph" for f in sorted(files - nodes)]
    ids = {n["id"] for n in graph["nodes"]}
    out += [f"edge {e['from']} -> {e['to']} ({e['type']}) ends at no node"
            for e in graph["edges"]
            if e["from"] not in ids or (e["to"] not in ids and e["type"] != "runs")]
    cited = {e["to"] for e in graph["edges"] if e["from"].startswith("agent:")}
    out += [f"no seat reads {n['id']}" for n in graph["nodes"]
            if n["type"] == "review" and n["id"] not in cited]
    hooks = {n["id"] for n in graph["nodes"] if n["type"] == "hook"}
    if not any({e["from"], e["to"]} & hooks for e in graph["edges"]):
        out.append("no edge touches a hook: the settings.json registrations were not read")
    return out


def marked_down(report: dict) -> list[str]:
    return [f"assess reports {f.get('rubric')} {f['title']} ({f.get('evidence')})"
            for f in report["findings"]]


def self_test() -> list[str]:
    graph = {"nodes": [{"id": f"{k}:x", "type": k, "file": f"{k}.x"} for k, _, _ in KINDS],
             "edges": [{"from": "agent:x", "to": "hook:x", "type": "triggers"},
                       {"from": "agent:x", "to": "review:x", "type": "cites"}]}
    disk = {k: {f"{k}.x"} for k, _, _ in KINDS}
    bad = [] if not problems(graph, disk) else ["a matching graph is reported"]
    for k, _, _ in KINDS:
        g = copy.deepcopy(graph)
        next(n for n in g["nodes"] if n["type"] == k)["file"] = "other"
        if not problems(g, disk):
            bad.append(f"a missing {k} is not reported")
        if not problems(graph, {**disk, k: set()}):
            bad.append(f"a scaffold without any {k} is not reported")
    if not problems({**graph, "edges": graph["edges"] + [{"from": "agent:x", "to": "x", "type": "t"}]}, disk):
        bad.append("a dangling edge is not reported")
    if not problems({**graph, "edges": graph["edges"][1:]}, disk):
        bad.append("a graph that wires no hook is not reported")
    if not problems({**graph, "edges": graph["edges"][:1]}, disk):
        bad.append("a review checklist no seat reads is not reported")
    if marked_down({"findings": []}) or not marked_down({"findings": [{"title": "t"}]}):
        bad.append("an assessment finding is not reported")
    return bad


def run(*cmd: str) -> str:
    r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if r.returncode:
        raise SystemExit(f"  FAIL  {pathlib.Path(cmd[0]).name} {pathlib.Path(cmd[1]).name} exited "
                         f"{r.returncode}:\n{(r.stderr or r.stdout).strip()}")
    return r.stdout


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--binary", type=pathlib.Path, help="a built harness-view")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    bad = self_test()
    for b in bad:
        print(f"  FAIL  self-test: {b}")
    if bad or a.self_test:
        print("" if bad else "  ok    self-test")
        return 1 if bad else 0
    if a.binary is None:
        ap.error("--binary is required")
    exe = a.binary if a.binary.is_file() else a.binary.with_name(a.binary.name + ".exe")
    if not exe.is_file():
        print(f"  FAIL  no program at {a.binary}")
        return 1
    spec = importlib.util.spec_from_file_location("guardrail_eval", EVAL)
    ev = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(ev)
    failed = False
    with tempfile.TemporaryDirectory() as tmp:
        # The eval's vars install the team pack; most users get the lean roster, so scan both.
        for flavor, lean in (("sh", False), ("ps1", False), ("sh", True), ("ps1", True)):
            name = f"{flavor}, lean" if lean else flavor
            target = pathlib.Path(tmp) / name.replace(", ", "-")
            vf = target.with_suffix(".json")
            v = ev.base_vars(flavor)
            if lean:
                v["flags"] = [f for f in v["flags"] if f not in ("team_pack", "split_review")]
            vf.write_text(json.dumps(v), encoding="utf-8")
            run(sys.executable, str(SCAFFOLD), "--target", str(target), "--vars", str(vf))
            run(str(exe.resolve()), "scan", str(target))
            graph = json.loads((target / GRAPH).read_text(encoding="utf-8"))
            disk = on_disk(target)
            if not lean:
                del disk["skill"]      # the pack ships none; the lean harness must have one
            found = problems(graph, disk) + marked_down(
                json.loads(run(str(exe.resolve()), "assess", str(target), "--json")))
            for f in found:
                print(f"  FAIL  fresh scaffold ({name}): {f}")
            if not found:
                print(f"  ok    fresh scaffold ({name}): "
                      + ", ".join(f"{len(v)} {k}s" for k, v in disk.items())
                      + f" in the graph, {len(graph['edges'])} edges, nothing to report")
            failed |= bool(found)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
