#!/usr/bin/env python3
"""Hold harness-bootstrap/assets/tools.json to its shape, to the porter and to the tool pages.

The table says which AI tools read which files, and Harness View shows its sentences as facts. So:

    shape     every tool has every part; a part that is not read as it is says what is lost, or
              under which condition it is read; every sentence is there in English and Japanese;
              every part names the page it was read from, and quotes it or says "not stated"
    porter    the files `port.py` writes into a small harness are the files the table calls
              generated, per tool: a program and a table that disagree fail with the path
    figure    docs/assets/src/harness-ports*.drawio, the picture on the tool pages, shows for each
              tool and part what the table says: works, in part or no
    pages     every path in the "What lands" table of docs/tools/<tool>.md, for a tool the porter
              writes for, is in the table

    python scripts/check_tools_table.py [--self-test]
    python scripts/check_tools_table.py --online     # not in CI: are the quotes still on the pages?

Exit 0 = the table holds, 1 = it does not. Standard library only.
"""
from __future__ import annotations

import copy
import fnmatch
import html
import importlib.util
import json
import pathlib
import re
import sys
import tempfile
import urllib.request
from collections.abc import Callable

ROOT = pathlib.Path(__file__).resolve().parent.parent
TABLE = ROOT / "harness-bootstrap" / "assets" / "tools.json"
PORT = ROOT / "harness-bootstrap" / "scripts" / "port.py"
DOCS = ROOT / "docs" / "tools"
FIGURES = ROOT / "docs" / "assets" / "src"

KINDS = {"native", "native_if", "generated", "own", "none"}
TEXTS = ("losses", "machine", "warnings")
CELL_KEYS = {"kind", "source", "stated", "quote", "loss", "paths", "fallback", "imports", "overridden_by",
             "max_bytes", "max_bytes_key", "triggers", "each_max_bytes", "files", "each", "to", "also",
             "condition", "off", "names_from", "needs"}
# A path of the table: a relative path, `*` inside a name, `**` for any folders, `#key` inside a file.
PATH = re.compile(r"(?!/)(?!.*\.\.)[A-Za-z0-9._*/-]+(#[A-Za-z_.]+)?")
JAPANESE = re.compile(r"[\u3040-\u30ff\u4e00-\u9fff]")


def shape(t: dict) -> list[str]:
    bad: list[str] = []
    used: dict[str, set[str]] = {k: set() for k in TEXTS}

    def text(kind: str, key: object, where: str) -> None:
        if key not in t[kind]:
            bad.append(f"{where}: `{key}` is not in `{kind}`")
        else:
            used[kind].add(str(key))

    def page(d: dict, where: str) -> None:
        if not re.fullmatch(r"https://[a-z0-9.-]+/\S+", d.get("source", "")):
            bad.append(f"{where}: `source` is not an https:// page")
        if d.get("stated", True) != bool(d.get("quote", "").strip()):
            bad.append(f"{where}: a stated fact quotes its page, and one that is not stated has no quote")

    parts = t["parts"]
    ids = [tool["id"] for tool in t["tools"]]
    if len(set(ids)) != len(ids):
        bad.append("two tools have the same id")
    for tool in t["tools"]:
        name = tool["id"]
        if not re.fullmatch(r"20\d\d-\d\d-\d\d", tool.get("read", "")):
            bad.append(f"{name}: `read` is not the date the pages were read")
        if "version" not in tool or not tool.get("docs", "").startswith("https://"):
            bad.append(f"{name}: `docs` or `version` is missing (null: the pages name no version)")
        if not tool.get("called") or any(c != c.lower() for c in tool["called"]):
            bad.append(f"{name}: `called` lists, in lower case, what a repository calls the tool")
        for m in tool["machine"]:
            text("machine", m, name)
        for p in sorted(set(parts) ^ set(tool["parts"])):
            bad.append(f"{name}: the part `{p}` is {'missing' if p in parts else 'unknown'}")
        for part, cell in tool["parts"].items():
            where, kind = f"{name}/{part}", cell.get("kind")
            for k in sorted(set(cell) - CELL_KEYS):
                bad.append(f"{where}: unknown key `{k}`")
            if kind not in KINDS:
                bad.append(f"{where}: unknown kind `{kind}`")
                continue
            page(cell, where)
            if "loss" in cell:
                text("losses", cell["loss"], where)
            elif kind in ("own", "none"):
                bad.append(f"{where}: `{kind}` has to say what is lost")
            if (kind == "native_if") != ("condition" in cell):
                bad.append(f"{where}: `condition` belongs to `native_if`, and only there")
            if (kind == "generated") != bool("files" in cell or ("each" in cell and "to" in cell)):
                bad.append(f"{where}: `files`, or `each` and `to`, belong to `generated`, and only there")
            if (kind == "generated" and part == "guards") != ("needs" in cell):
                bad.append(f"{where}: `needs` names the guards of which the porter needs one, and belongs only there")
            if (kind == "none") == bool(cell.get("paths")):
                bad.append(f"{where}: `none` has no paths, and every other kind has")
            for d, w in [(cell, where), (cell.get("also"), where + "/also")]:
                if d and "condition" in d:
                    text("machine", d["condition"], w)
            if "also" in cell:
                page(cell["also"], where + "/also")
                if "condition" not in cell["also"]:
                    bad.append(f"{where}/also: a second way needs its condition")
            for p in paths(cell):
                if not PATH.fullmatch(p.replace("{stem}", "x")):
                    bad.append(f"{where}: `{p}` is not a path inside the repository")
    for kind in TEXTS:
        for key, both in t[kind].items():
            if not both.get("en", "").strip() or not JAPANESE.search(both.get("ja", "")):
                bad.append(f"{kind}/{key}: a sentence needs its English and its Japanese")
            if kind != "warnings" and key not in used[kind]:
                bad.append(f"{kind}/{key}: no tool uses it")
    return bad


def paths(cell: dict) -> list[str]:
    out = [*cell.get("paths", []), *cell.get("fallback", []), *cell.get("files", [])]
    out += [cell[k] for k in ("each", "to", "overridden_by", "names_from", "max_bytes_key") if k in cell]
    return out + cell.get("also", {}).get("paths", [])


def predicted(tool: dict, sources: list[str]) -> set[str]:
    """What the table says the porter writes for `tool`, in a harness that holds `sources`."""
    out: set[str] = set()
    for cell in tool["parts"].values():
        out.update(cell.get("files", []))
        if "each" in cell and "to" in cell:
            want = cell["each"].split("/")
            for s in sources:
                have = s.split("/")
                if len(have) == len(want) and all(map(fnmatch.fnmatchcase, have, want)):
                    # A skill is a folder: its name is the folder's.
                    stem = have[-2] if have[-1] == "SKILL.md" else have[-1].rsplit(".", 1)[0]
                    out.add(cell["to"].replace("{stem}", stem))
    return out


def ported() -> tuple[list[str], dict[str, set[str]], dict[str, set[str]]]:
    """Run the porter on a small harness, once per tool: its sources, the files it wrote, and the
    sentences and guards it names."""
    spec = importlib.util.spec_from_file_location("port", PORT)
    assert spec and spec.loader
    port = importlib.util.module_from_spec(spec)
    sys.modules["port"] = port           # dataclasses look their module up
    sys.path.insert(0, str(PORT.parent))  # it imports the engine beside it
    try:
        spec.loader.exec_module(port)
    finally:
        sys.path.remove(str(PORT.parent))
    sources = [".claude/rules/api.md", ".claude/rules/testing.md", ".claude/agents/dev.md",
               ".claude/commands/deploy.md", ".claude/skills/notes/SKILL.md"]
    guards = ["protect-secrets", "guard-main-commit", "check-commit-msg"]
    wrote: dict[str, set[str]] = {}
    for tool in port.TOOLS:
        with tempfile.TemporaryDirectory(prefix="hb-tools-table-") as d:
            root = pathlib.Path(d)
            for s in sources + [f".claude/hooks/{g}.sh" for g in guards]:
                (root / s).parent.mkdir(parents=True, exist_ok=True)
                (root / s).write_text("---\nname: x\ndescription: x\n---\n# X\n", encoding="utf-8")
            wrote[tool] = {p.relative_to(root).as_posix() for _, p in port.port_all(root, tool)}
    # Every guard a tool's cell may need, and every reason the porter gives, are read from its text.
    said = {"guards": {*port.BASH_HOOKS, *port.FILE_HOOKS},
            "reasons": set(re.findall(r'"((?:skip|rule)-[a-z-]+)"', PORT.read_text(encoding="utf-8")))}
    return sources, wrote, said


def porter(t: dict, sources: list[str], wrote: dict[str, set[str]], said: dict[str, set[str]]) -> list[str]:
    bad = [f"port.py gives the reason `{r}`, and `warnings` has no sentence for it"
           for r in sorted(said["reasons"] - set(t["warnings"]))]
    for tool in t["tools"]:
        want, have = predicted(tool, sources), wrote.get(tool["id"], set())
        needs = set(tool["parts"]["guards"].get("needs", []))
        if needs and needs | {"protect-adr"} != said["guards"]:
            bad.append(f"{tool['id']}/guards: `needs` and the guards port.py knows are not the same")
        bad += [f"{tool['id']}: the table says port.py writes {p}, and it does not" for p in sorted(want - have)]
        bad += [f"{tool['id']}: port.py writes {p}, and the table does not know it" for p in sorted(have - want)]
    return bad


def pages(t: dict, docs: dict[str, str]) -> list[str]:
    bad = []
    tools = {tool["id"]: tool for tool in t["tools"]}
    for name, text in docs.items():
        ident = name.split(".")[0]
        if ident not in tools:
            bad.append(f"docs/tools/{name}: the table has no tool `{ident}`")
            continue
        if all(c["kind"] != "generated" for c in tools[ident]["parts"].values()):
            continue                     # Claude Code: that page lists what the scaffolder writes
        known = {p.split("#")[0].replace("{stem}", "*") for c in tools[ident]["parts"].values() for p in paths(c)}
        section = re.search(r"^## (?:What lands|配置されるもの)$(.*?)(?=^## |\Z)", text, re.M | re.S)
        found = re.findall(r"^\| *`([^`|]+)` *\|", section[1], re.M) if section else []
        if not found:
            bad.append(f"docs/tools/{name}: no table of paths under \"What lands\"")
        for p in found:
            if p not in known and not any(fnmatch.fnmatchcase(p, k) for k in known):
                bad.append(f"docs/tools/{name}: `{p}` lands according to the page, and the table does not know it")
    return bad


def figure(t: dict, sources: dict[str, str]) -> list[str]:
    """The cells of the picture carry ids `<tool>.<part>.<full|part|none>`."""
    tools = {tool["id"]: tool["parts"] for tool in t["tools"]}
    bad = [] if sources else ["docs/assets/src: no harness-ports figure"]
    for name, text in sources.items():
        cells = [c for c in re.findall(r'id="([\w-]+)\.(\w+)\.(full|part|none)"', text) if c[0] != "key"]
        drawn = {c[0] for c in cells}
        if not cells:
            bad.append(f"{name}: no cell with an id of the form tool.part.state")
        for tool, part, state in cells:
            cell = tools.get(tool, {}).get(part)
            want = None if cell is None else "none" if cell["kind"] in ("own", "none") else "part" if "loss" in cell else "full"
            if state != want:
                bad.append(f"{name}: {tool}/{part} is drawn as `{state}`, and the table says `{want}`")
        for tool in sorted(drawn & set(tools)):
            missing = sorted(set(tools[tool]) - {p for o, p, _ in cells if o == tool})
            if missing:
                bad.append(f"{name}: {tool} has no cell for {', '.join(missing)}")
    return bad


def squeeze(s: str) -> str:
    """A page or a quote without markup and spaces, so that Markdown and HTML compare."""
    s = re.sub(r"(?is)<(script|style|svg|head)\b.*?</\1>", "", s)
    s = re.sub(r"</?(?:a|b|br|button|code|div|em|h[1-6]|i|li|mark|ol|p|pre|span|strong|table|tbody|td|th|thead|tr|ul)\b[^>]*>", "", s)
    s = re.sub(r"<!--.*?-->", "", s, flags=re.S)
    s = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", html.unescape(s))
    return re.sub(r"[`*|\s]", "", s)


def online(t: dict) -> list[str]:
    seen: dict[str, str] = {}

    def get(url: str) -> str:
        if url not in seen:
            try:
                req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
                with urllib.request.urlopen(req, timeout=60) as r:
                    seen[url] = squeeze(r.read().decode("utf-8", "replace"))
            except OSError:
                seen[url] = ""
        return seen[url]

    bad = []
    for tool in t["tools"]:
        for part, cell in tool["parts"].items():
            for d in (cell, cell.get("also") or {}):
                if "quote" in d:
                    url, quote = d["source"], squeeze(d["quote"])
                    if quote not in get(url) and quote not in get(url.rstrip("/") + ".md"):
                        what = "does not carry the quote" if get(url) or get(url.rstrip("/") + ".md") else "cannot be read"
                        bad.append(f"{tool['id']}/{part}: {url} {what}")
    return bad


def self_test(t: dict, sources: list[str], wrote: dict[str, set[str]], said: dict[str, set[str]]) -> list[str]:
    """Plant a fault per rule; each one has to be reported."""
    def cell(x: dict, tool: str, part: str) -> dict:
        return next(o for o in x["tools"] if o["id"] == tool)["parts"][part]

    def fault(what: str, change: Callable[[dict], object], check: Callable[[dict], list[str]], word: str) -> None:
        x = copy.deepcopy(t)
        change(x)
        if not any(word in b for b in check(x)):
            bad.append(f"{what} is not reported")

    bad: list[str] = []
    fault("a missing part", lambda x: x["tools"][1]["parts"].pop("seats"), shape, "`seats` is missing")
    fault("an unknown kind", lambda x: cell(x, "codex", "seats").update(kind="full"), shape, "unknown kind")
    fault("a misspelled key", lambda x: cell(x, "codex", "seats").update(losss="x"), shape, "unknown key")
    fault("a loss that is not said", lambda x: cell(x, "devin", "seats").pop("loss"), shape, "say what is lost")
    fault("a loss with no sentence", lambda x: x["losses"].pop("own-place"), shape, "not in `losses`")
    fault("a sentence nobody uses", lambda x: x["losses"].update(spare=x["losses"]["own-place"]), shape, "no tool uses it")
    fault("a missing translation", lambda x: x["losses"]["own-place"].update(ja="not translated"), shape, "its Japanese")
    fault("a missing condition", lambda x: cell(x, "devin", "skills").pop("condition"), shape, "belongs to `native_if`")
    fault("a second way with no condition", lambda x: cell(x, "cursor", "guards")["also"].pop("condition"), shape, "needs its condition")
    fault("a fact with no quote", lambda x: cell(x, "codex", "seats").pop("quote"), shape, "quotes its page")
    fault("a quote for what is not stated", lambda x: cell(x, "codex", "seats").update(stated=False), shape, "quotes its page")
    fault("a source that is no page", lambda x: cell(x, "codex", "seats").update(source="the docs"), shape, "https:// page")
    fault("a missing read date", lambda x: x["tools"][0].update(read="today"), shape, "the date the pages were read")
    fault("a tool with no name to look for", lambda x: x["tools"][0].update(called=[]), shape, "calls the tool")
    fault("a path outside the repository", lambda x: cell(x, "codex", "seats").update(paths=["../x"]), shape, "inside the repository")
    fault("a generated part with no files", lambda x: cell(x, "codex", "guards").pop("files"), shape, "belong to `generated`")
    fault("paths of a part that has none", lambda x: cell(x, "cursor", "commands").update(paths=["x"]), shape, "has no paths")

    def port(x: dict) -> list[str]:
        return porter(x, sources, wrote, said)

    fault("a renamed target", lambda x: cell(x, "cursor", "rules").update(to=".cursor/rules/{stem}.md"), port, "and it does not")
    fault("a file the table lost", lambda x: cell(x, "codex", "guards").update(files=[]), port, "does not know it")
    fault("a file nobody writes", lambda x: cell(x, "codex", "guards")["files"].append(".codex/x"), port, "and it does not")

    fault("a skill folder with another name", lambda x: cell(x, "codex", "skills").update(to=".agents/skills/x{stem}/SKILL.md"), port, "and it does not")
    fault("a tool the porter does nothing for", lambda x: cell(x, "opencode", "seats").update(to="x/{stem}.md"), port, "and it does not")
    fault("a guard the porter does not know", lambda x: cell(x, "codex", "guards")["needs"].append("spare"), port, "`needs` and")
    fault("guards with no `needs`", lambda x: cell(x, "cursor", "guards").pop("needs"), shape, "`needs` names")
    fault("a reason with no sentence", lambda x: x["warnings"].pop("skip-glob"), port, "no sentence for it")

    page = "## What lands\n\n| Path | What |\n|---|---|\n| `{}` | x |\n\n## Next\n\n| `elsewhere` | y |\n"
    if not pages(t, {"codex.md": page.format(".codex/other.json")}):
        bad.append("a page with a path the table does not know is not reported")
    if pages(t, {"codex.md": page.format(".codex/hooks.json")}):
        bad.append("a page with a known path is reported")
    if not pages(t, {"codex.md": "## What landed\n"}):
        bad.append("a page without its table is not reported")
    drawn = {"f": "".join(f'<c id="codex.{p}.{"none" if c["kind"] in ("own", "none") else "part" if "loss" in c else "full"}"/>'
                          for p, c in next(o for o in t["tools"] if o["id"] == "codex")["parts"].items())}
    if figure(t, drawn):
        bad.append("a figure that agrees with the table is reported")
    for what, text in (("a wrong cell", drawn["f"].replace(".guards.part", ".guards.full")),
                       ("a missing cell", drawn["f"].replace("codex.guards.part", "x")), ("an empty figure", "")):
        if not figure(t, {"f": text}):
            bad.append(f"{what} in the figure is not reported")
    if squeeze("a [`b`](c) **d**") != squeeze("<p>a <code>b</code>\n<b>d</b>"):
        bad.append("the same sentence in Markdown and in HTML does not compare")
    return bad


def main() -> int:
    try:
        t = json.loads(TABLE.read_text(encoding="utf-8"))
    except (OSError, ValueError) as e:
        print(f"tools table: {TABLE.name} cannot be read: {e}")
        return 1
    if "--online" in sys.argv[1:]:
        problems = online(t)
        print("\n".join(problems) or "tools table: every quote is still on its page")
        return 1 if problems else 0
    sources, wrote, said = ported()
    docs = {p.name: p.read_text(encoding="utf-8") for p in sorted(DOCS.glob("*.md"))}
    drawn = {p.name: p.read_text(encoding="utf-8") for p in sorted(FIGURES.glob("harness-ports*.drawio"))}
    problems = shape(t) or porter(t, sources, wrote, said) + pages(t, docs) + figure(t, drawn)
    # The faults are planted into the real table, so a broken table is reported first.
    problems = problems or [f"self-test: {b}" for b in self_test(t, sources, wrote, said)]
    if problems:
        print(f"tools table: {len(problems)} problem(s)")
        print("\n".join(f"  {p}" for p in problems))
        return 1
    if "--self-test" in sys.argv[1:]:
        print("tools table self-test: ok, every planted fault is reported")
    else:
        cells = [c for tool in t["tools"] for c in tool["parts"].values()]
        print(f"tools table: ok, {len(t['tools'])} tools, {len(cells)} parts, "
              f"{sum(not c['stated'] for c in cells)} of them not stated by the vendor")
    return 0


if __name__ == "__main__":
    sys.exit(main())
