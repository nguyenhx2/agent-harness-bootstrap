#!/usr/bin/env python3
"""spec-builder's command-line tools must fail cleanly and never half-write a spec set.

Two promises, both checked by running the shipped scripts in throwaway directories. The
all-or-nothing cases that concern the scaffolding engine run twice: against spec-builder's
scaffold.py and against harness-bootstrap's, its twin, which carries the same engine.

1. All or nothing (scaffold.py, ingest.py). A scaffold that fails validation - an unresolved
   variable in a body or in a destination path, a destination outside the target, two entries
   writing one file - writes NOTHING, and a failed re-run leaves an existing docs/specs/ byte for
   byte as it was. A failure while files are being moved into place rolls back the ones already
   moved - an OSError or a Ctrl-C alike. An original that cannot be put back is kept, never
   deleted, and a run killed outright leaves a journal: the next run refuses, and --recover
   restores the tree exactly. An extraction that returns no text from the document - the
   reader's own sheet, table and slide headings do not count - is a failure (exit 2), and it
   never replaces an earlier --out file.

2. No tracebacks (scaffold.py, ingest.py, route_sources.py, spec-check.py). An agent reads
   these tools' stderr. Malformed JSON, a file that is not UTF-8, malformed frontmatter, a pipe
   inside a requirement title, a missing file and a 10 MB input each end with a one-line message
   and exit 1 or 2 (or 0 where the input is simply valid and large) - never a Python traceback.

    python scripts/check_spec_cli.py
    python scripts/check_spec_cli.py --self-test

The self-test proves this gate's own detectors can fire: the traceback detector recognises one,
and the tree comparison notices a single changed byte and a single added file.
"""
from __future__ import annotations

import functools
import importlib.util
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Callable

ROOT = pathlib.Path(__file__).resolve().parent.parent
SKILL = ROOT / "spec-builder"
SCAFFOLD = SKILL / "scripts" / "scaffold.py"
HB_SCAFFOLD = ROOT / "harness-bootstrap" / "scripts" / "scaffold.py"
INGEST = SKILL / "scripts" / "ingest.py"
ROUTE = SKILL / "scripts" / "route_sources.py"
SPEC_CHECK = SKILL / "assets" / "scripts" / "spec-check.py"
TIMEOUT = 300
BIG = 10 * 1024 * 1024

VARS = {
    "PROJECT_NAME": "CliFixture",
    "PROJECT_SLUG": "cli_fixture",
    "PROJECT_PURPOSE": "a throwaway target for check_spec_cli.py",
    "DOC_OWNER": "check_spec_cli.py",
}


# ------------------------------------------------------------------ this gate's own detectors
def has_traceback(out: str) -> bool:
    return "Traceback (most recent call last)" in out


def snapshot(d: pathlib.Path) -> dict[str, bytes]:
    if not d.exists():
        return {}
    return {p.relative_to(d).as_posix(): p.read_bytes()
            for p in sorted(d.rglob("*")) if p.is_file()}


def same_tree(a: dict[str, bytes], b: dict[str, bytes]) -> bool:
    return a == b


def differs(a: dict[str, bytes], b: dict[str, bytes]) -> list[str]:
    """The paths added, removed or changed between two snapshots."""
    return sorted(k for k in set(a) | set(b) if a.get(k) != b.get(k))


def self_test() -> list[str]:
    problems = []
    if not has_traceback('Traceback (most recent call last):\n  File "x", line 1\nValueError'):
        problems.append("the traceback detector misses a traceback")
    if has_traceback("error: x.json is not valid JSON: Expecting value: line 1 column 1"):
        problems.append("the traceback detector flags a one-line error")
    with tempfile.TemporaryDirectory() as td:
        t = pathlib.Path(td)
        (t / "a").write_bytes(b"one")
        before = snapshot(t)
        (t / "a").write_bytes(b"onE")
        if same_tree(before, snapshot(t)):
            problems.append("the tree comparison misses a changed byte")
        (t / "a").write_bytes(b"one")
        (t / "b").write_bytes(b"")
        if same_tree(before, snapshot(t)):
            problems.append("the tree comparison misses an added file")
    return problems


# ------------------------------------------------------------------ helpers
def run(args: list[str], cwd: pathlib.Path | None = None,
        extra_env: dict[str, str] | None = None) -> tuple[int, str, str]:
    env = {k: v for k, v in os.environ.items() if k != "SPEC_BUILDER_DEBUG"}
    env.update(extra_env or {})
    r = subprocess.run([sys.executable, *args], cwd=str(cwd) if cwd else None,
                       capture_output=True, text=True, encoding="utf-8", errors="replace",
                       timeout=TIMEOUT, env=env)
    return r.returncode, r.stdout, r.stderr


@functools.cache
def load_scaffold(script: pathlib.Path):
    """Import one scaffold.py by path. Both twins are named scaffold.py, so a plain import would
    hand the second caller the first one's module."""
    spec = importlib.util.spec_from_file_location(f"_scaffold_{script.parent.parent.name}",
                                                  script)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod            # @dataclass looks its own module up while defining
    spec.loader.exec_module(mod)
    return mod


def selection() -> dict:
    """A recorded decision excluding every optional section, read from the manifest itself."""
    scaffold = load_scaffold(SCAFFOLD)
    manifest = json.loads((SKILL / "assets" / "manifest.json").read_text(encoding="utf-8"))
    optional, _ = scaffold.section_map(manifest["files"])
    return {"version": 1, "selected": {},
            "excluded": {k: "not in this fixture's scope" for k in sorted(optional)},
            "decided_by": "user-explicit"}


def write(p: pathlib.Path, data: str | bytes) -> pathlib.Path:
    p.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(data, bytes):
        p.write_bytes(data)
    else:
        p.write_text(data, encoding="utf-8", newline="\n")
    return p


def scaffold_target(base: pathlib.Path) -> pathlib.Path:
    target = base / "repo"
    write(target / "docs/specs/.sections.json", json.dumps(selection(), indent=1))
    return target


def vars_file(base: pathlib.Path, variables: dict, flags: list | None = None) -> pathlib.Path:
    return write(base / "vars.json", json.dumps({"vars": variables, "flags": flags or []}))


def twin_vars(base: pathlib.Path, script: pathlib.Path) -> pathlib.Path:
    """harness-bootstrap's engine refuses a flag set without exactly one OS flag."""
    return vars_file(base, VARS, ["posix"] if script == HB_SCAFFOLD else [])


def mini_assets(base: pathlib.Path, entries: list[dict]) -> pathlib.Path:
    """An assets folder with its own manifest, for destinations the real manifest never has."""
    assets = base / "assets"
    write(assets / "a.md", "# {{PROJECT_NAME}}\n")
    write(assets / "manifest.json", json.dumps({"files": entries}))
    return assets


# ------------------------------------------------------------------ cases
Case = Callable[[pathlib.Path], str | None]     # -> None when it holds, else what went wrong


def case_missing_var_writes_nothing(t: pathlib.Path) -> str | None:
    target = scaffold_target(t)
    before = snapshot(target)
    v = {k: x for k, x in VARS.items() if k != "PROJECT_NAME"}
    rc, out, err = run([str(SCAFFOLD), "--target", str(target), "--vars", str(vars_file(t, v))])
    if rc != 1 or "nothing was written" not in err:
        return f"expected exit 1 and 'nothing was written', got {rc}: {err.strip()[-300:]}"
    if not same_tree(before, snapshot(target)):
        return "files were written although the plan was refused"
    return None


def case_failed_rerun_keeps_prior_output(t: pathlib.Path) -> str | None:
    target = scaffold_target(t)
    rc, out, err = run([str(SCAFFOLD), "--target", str(target), "--vars", str(vars_file(t, VARS))])
    if rc != 0:
        return f"the clean first run failed ({rc}): {err.strip()[-300:]}"
    readme = target / "docs/specs/README.md"
    if not readme.is_file():
        return "the clean first run wrote no docs/specs/README.md"
    readme.write_text(readme.read_text(encoding="utf-8") + "\nA line the author wrote.\n",
                      encoding="utf-8")
    before = snapshot(target)
    v = {k: x for k, x in VARS.items() if k != "DOC_OWNER"}
    rc, out, err = run([str(SCAFFOLD), "--target", str(target), "--vars", str(vars_file(t, v)),
                        "--force"])
    if rc != 1:
        return f"a --force re-run with a missing variable exited {rc}, expected 1"
    if not same_tree(before, snapshot(target)):
        return "a refused --force re-run changed the existing spec set"
    return None


def case_placeholder_in_destination(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    target = t / "repo"
    assets = mini_assets(t, [{"src": "a.md", "dest": ".claude/commands/{{COMMAND_NAME}}.md"}])
    rc, out, err = run([str(script), "--target", str(target), "--vars",
                        str(twin_vars(t, script)), "--assets", str(assets)])
    if rc != 1 or "COMMAND_NAME" not in err + out:
        return f"expected exit 1 naming COMMAND_NAME, got {rc}: {(err or out).strip()[-300:]}"
    if snapshot(target):
        return f"wrote {sorted(snapshot(target))} although the destination had a placeholder"
    return None


def case_destination_outside_target(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    target = t / "repo"
    assets = mini_assets(t, [{"src": "a.md", "dest": "../escaped.md"}])
    rc, out, err = run([str(script), "--target", str(target), "--vars",
                        str(twin_vars(t, script)), "--assets", str(assets)])
    if rc != 1 or "outside the target" not in err:
        return f"expected exit 1 and 'outside the target', got {rc}: {(err or out).strip()[-300:]}"
    if (t / "escaped.md").exists() or snapshot(target):
        return "a file was written although its destination escaped the target"
    return None


def case_duplicate_destination(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    target = t / "repo"
    assets = mini_assets(t, [{"src": "a.md", "dest": "x/a.md"}, {"src": "a.md", "dest": "x/a.md"}])
    rc, out, err = run([str(script), "--target", str(target), "--vars",
                        str(twin_vars(t, script)), "--assets", str(assets)])
    if rc != 1 or "both write" not in err:
        return f"expected exit 1 and 'both write', got {rc}: {(err or out).strip()[-300:]}"
    if snapshot(target):
        return "a file was written although two entries claimed it"
    return None


def case_apply_failure_rolls_back(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    scaffold = load_scaffold(script)
    target = t / "repo"
    write(target / "kept.md", "old\n")
    write(target / "gone.md", "removed by this plan\n")
    write(target / "blocker", "a FILE where the plan needs a folder\n")
    before = snapshot(target)
    plan = [scaffold.Planned("new.md", target / "new.md", b"new\n", False),
            scaffold.Planned("kept.md", target / "kept.md", b"replaced\n", False),
            scaffold.Planned("gone.md", target / "gone.md", None, False),
            scaffold.Planned("blocker/x.md", target / "blocker" / "x.md", b"x\n", False)]
    try:
        scaffold.apply_plan(plan, target)
    except OSError:
        pass
    else:
        return "apply_plan wrote under a path whose parent is a file, and raised nothing"
    after = snapshot(target)
    if not same_tree(before, after):
        return f"a failed apply was not rolled back: {differs(before, after) or after}"
    if _stages(target):
        return "a failed apply left its staging folder behind"
    return None


def _plan(scaffold, target: pathlib.Path) -> list:
    """Replace one existing file, then add one in a folder that does not exist yet."""
    return [scaffold.Planned("kept.md", target / "kept.md", b"replaced\n", False),
            scaffold.Planned("sub/new.md", target / "sub" / "new.md", b"new\n", False)]


def _patched_replace(fail: Callable[[str, str], BaseException | None]):
    """Swap os.replace for one that raises fail(src, dst) when that returns an exception."""
    real = os.replace

    def fake(src, dst, *a, **kw):
        exc = fail(pathlib.Path(src).name, pathlib.Path(dst).name)
        if exc is not None:
            raise exc
        return real(src, dst, *a, **kw)
    return real, fake


def _stages(target: pathlib.Path) -> list[pathlib.Path]:
    return [p for p in target.iterdir()
            if p.name.startswith((".spec-builder-stage-", ".harness-bootstrap-stage-"))]


def case_interrupt_rolls_back(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    """Ctrl-C after the first file was replaced: everything goes back, nothing is left over."""
    scaffold = load_scaffold(script)
    target = t / "repo"
    write(target / "kept.md", "old\n")
    before = snapshot(target)
    real, fake = _patched_replace(
        lambda src, dst: KeyboardInterrupt() if src == "new-0001" else None)
    os.replace = fake
    try:
        scaffold.apply_plan(_plan(scaffold, target), target)
    except KeyboardInterrupt:
        pass
    else:
        return "the interrupt never reached apply_plan's caller"
    finally:
        os.replace = real
    after = snapshot(target)
    if not same_tree(before, after):
        return f"an interrupted apply was not rolled back: {differs(before, after)}"
    if (target / "sub").exists():
        return "a folder the interrupted run created was left behind"
    return None


def case_unrestorable_original_is_kept(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    """The move fails, then putting the original back fails too (a Windows sharing violation).

    The original must survive in the staging folder with its journal, the error must say where,
    and --recover must finish the job once the file is free.
    """
    scaffold = load_scaffold(script)
    target = t / "repo"
    write(target / "kept.md", "old\n")
    before = snapshot(target)

    def fail(src: str, dst: str) -> BaseException | None:
        if src == "new-0001":
            return OSError("disk full")
        if src.startswith("old-"):
            return PermissionError("[WinError 32] the file is being used by another process")
        return None
    real, fake = _patched_replace(fail)
    os.replace = fake
    try:
        scaffold.apply_plan(_plan(scaffold, target), target)
    except scaffold.ScaffoldError as e:
        message = str(e)
    except OSError as e:
        return f"the failed restore was reported as a bare OSError, stage gone? ({e})"
    else:
        return "apply_plan reported success although a move failed"
    finally:
        os.replace = real
    stages = _stages(target)
    if len(stages) != 1:
        return f"expected the staging folder to be kept, found {len(stages)}"
    backups = [p for p in stages[0].iterdir() if p.name.startswith("old-")]
    if [b.read_bytes() for b in backups] != [b"old\n"]:
        return "the original that could not be restored is not in the staging folder"
    if stages[0].name not in message or "--recover" not in message:
        return f"the error does not say where the original is or how to recover: {message}"
    rc, out, err = run([str(script), "--target", str(target), "--recover"])
    after = snapshot(target)
    if rc != 0 or not same_tree(before, after) or (target / "sub").exists():
        return (f"--recover did not restore the tree (exit {rc}, differs: "
                f"{differs(before, after)}): {(err or out).strip()[-200:]}")
    return None


KILL = """
import os, sys
sys.path.insert(0, sys.argv[1])
import scaffold
from pathlib import Path
real = os.replace
def fake(src, dst):
    if Path(src).name == "new-0002":
        os._exit(9)                      # killed mid-run: no except, no finally
    return real(src, dst)
os.replace = fake
target = Path(sys.argv[2])
scaffold.apply_plan([scaffold.Planned("kept.md", target / "kept.md", b"replaced\\n", False),
                     scaffold.Planned("gone.md", target / "gone.md", None, False),
                     scaffold.Planned("sub/new.md", target / "sub" / "new.md", b"new\\n", False)],
                    target)
"""


def case_killed_run_is_recoverable(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    target = t / "repo"
    write(target / "kept.md", "old\n")
    write(target / "gone.md", "removed by the killed run\n")
    before = snapshot(target)
    killer = write(t / "kill.py", KILL)
    rc, out, err = run([str(killer), str(script.parent), str(target)])
    if rc != 9:
        return f"the simulated kill did not happen (exit {rc}): {err.strip()[-200:]}"
    if (target / "kept.md").read_bytes() != b"replaced\n":
        return "the fixture did not get as far as replacing a file before the kill"
    rc, out, err = run([str(script), "--target", str(target), "--vars",
                        str(twin_vars(t, script))])
    if rc != 1 or "--recover" not in err:
        return f"a run over an interrupted one was not refused (exit {rc}): {err.strip()[-200:]}"
    rc, out, err = run([str(script), "--target", str(target), "--recover"])
    after = snapshot(target)
    if rc != 0 or not same_tree(before, after) or (target / "sub").exists():
        return (f"--recover did not restore the tree (exit {rc}, differs: "
                f"{differs(before, after)}): {(err or out).strip()[-200:]}")
    return None


def case_finished_run_is_not_undone(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    """Killed while the staging folder of a finished run is being deleted: it stays finished."""
    scaffold = load_scaffold(script)
    target = t / "repo"
    write(target / "kept.md", "old\n")
    engine = sys.modules[scaffold.rollback.__module__]
    real, engine.shutil.rmtree = shutil.rmtree, lambda *a, **kw: None
    try:
        scaffold.apply_plan(_plan(scaffold, target), target)
    finally:
        engine.shutil.rmtree = real
    if not _stages(target):
        return "the staging folder is gone, so this case tests nothing"
    done = (target / "kept.md").read_bytes()
    rc, out, err = run([str(script), "--target", str(target), "--recover"])
    if rc or (target / "kept.md").read_bytes() != done or _stages(target):
        return f"--recover undid a finished run (exit {rc}): {(err or out).strip()[-200:]}"
    return None


def case_read_only_file(t: pathlib.Path, script: pathlib.Path = SCAFFOLD) -> str | None:
    """Replacing a read-only file leaves nothing behind, and a later failure still rolls it back."""
    scaffold = load_scaffold(script)
    target = t / "repo"
    f = write(target / "kept.md", "old\n")
    f.chmod(0o444)
    write(target / "blocker", "a file\n")
    before = snapshot(target)
    bad = scaffold.Planned("blocker/x.md", target / "blocker" / "x.md", b"x\n", False)
    try:
        scaffold.apply_plan([*_plan(scaffold, target), bad], target)
    except (OSError, scaffold.ScaffoldError):
        pass
    if not same_tree(before, snapshot(target)):
        return f"a failed run over a read-only file was not undone: {differs(before, snapshot(target))}"
    scaffold.apply_plan(_plan(scaffold, target), target)
    if f.read_bytes() != b"replaced\n" or _stages(target):
        return f"left behind: {[p.name for p in _stages(target)]}"
    return None


def case_ingest_empty_fails_and_keeps_output(t: pathlib.Path) -> str | None:
    out_file = write(t / "out.txt", "earlier extraction\n")
    for name, body in (("empty.txt", ""), ("blank.txt", " \n\t\n")):
        src = write(t / name, body)
        rc, out, err = run([str(INGEST), str(src), "--via", "read", "--out", str(out_file)])
        if rc != 2 or "empty extraction" not in err:
            return f"{name}: expected exit 2 and 'empty extraction', got {rc}: {err.strip()[:200]}"
        if out_file.read_text(encoding="utf-8") != "earlier extraction\n":
            return f"{name}: the earlier --out file was replaced by an empty extraction"
        rc, out, err = run([str(INGEST), str(src), "--via", "read"])
        if rc != 2 or out:
            return f"{name} to stdout: expected exit 2 and no output, got {rc} and {out[:60]!r}"
    return None


# Stand-ins for openpyxl, python-docx and python-pptx: just enough surface for ingest.py's
# readers, so the case runs from a bare clone. FAKE_CONTENT=1 gives each document one piece of
# real text - the positive control that proves the fakes are what ingest.py imported.
FAKES = {
    "openpyxl/__init__.py": """
import os
class _WS:
    title = "Sheet1"
    def iter_rows(self, values_only=True):
        yield (None, "  ")
        if os.environ.get("FAKE_CONTENT"):
            yield ("value", None)
class _WB:
    worksheets = [_WS()]
    def close(self):
        pass
def load_workbook(path, data_only=True):
    return _WB()
""",
    "docx/__init__.py": """
import os
class _Cell:
    def __init__(self, text):
        self.text = text
class _Row:
    def __init__(self, text):
        self.cells = [_Cell(text), _Cell("  ")]
class _Table:
    rows = [_Row("cell" if os.environ.get("FAKE_CONTENT") else "")]
class _P:
    text = ""
class _Doc:
    paragraphs = [_P()]
    tables = [_Table()]
def Document(path):
    return _Doc()
""",
    "pptx/__init__.py": """
import os
class _Frame:
    text = "hello" if os.environ.get("FAKE_CONTENT") else ""
class _Shape:
    shape_type = 1
    has_table = False
    has_text_frame = True
    text_frame = _Frame()
class _Slide:
    shapes = [_Shape()]
class Presentation:
    def __init__(self, path):
        self.slides = [_Slide(), _Slide()]
""",
}


def case_ingest_headings_alone_are_empty(t: pathlib.Path) -> str | None:
    """A blank sheet, an empty table and textless slides: only the reader's own headings."""
    fakes = t / "fakes"
    for rel, body in FAKES.items():
        write(fakes / rel, body)
    for ext in (".xlsx", ".docx", ".pptx"):
        src = write(t / f"doc{ext}", b"not parsed: the stand-in module ignores it")
        out_file = write(t / f"out{ext}.txt", "earlier extraction\n")
        env = {"PYTHONPATH": str(fakes), "FAKE_CONTENT": "1"}
        rc, out, err = run([str(INGEST), str(src), "--out", str(out_file)], extra_env=env)
        if rc != 0:
            return (f"{ext} control: a document with text did not extract (exit {rc}) - the "
                    f"stand-in modules were not used: {err.strip()[:200]}")
        env["FAKE_CONTENT"] = ""
        write(out_file, "earlier extraction\n")
        rc, out, err = run([str(INGEST), str(src), "--out", str(out_file)], extra_env=env)
        if rc != 2 or "empty extraction" not in err:
            return (f"{ext}: headings alone passed as an extraction (exit {rc}, wrote "
                    f"{out_file.read_text(encoding='utf-8')[:60]!r})")
        if out_file.read_text(encoding="utf-8") != "earlier extraction\n":
            return f"{ext}: the earlier --out file was replaced by headings alone"
    return None


def case_no_tracebacks(t: pathlib.Path) -> str | None:
    """Every malformed input ends in one line and exit 1 or 2; a large valid one may pass."""
    latin1 = write(t / "latin1.txt", "caf\u00e9 cr\u00e8me\n".encode("cp1252"))
    big = write(t / "big.txt", ("lorem ipsum dolor sit amet " * 40 + "\n") * (BIG // 1080 + 1))
    target = scaffold_target(t / "s")
    specs = t / "specrepo" / "docs" / "specs"
    write(specs / "05-functional-requirements.md",
          "---\ntitle: [unclosed\n\n# Functional requirements\n\n"
          "## FR-01 Export | import of a ledger {#fr-01}\n\n**Priority**: Must\n"
          "**Status**: Draft\n\n- AC-01.1 Given a | b, when c, then d\n")
    bad_specs = t / "badspec" / "docs" / "specs"
    write(bad_specs / "05-functional-requirements.md", b"# FR\n\n## FR-01 Caf\xe9 {#fr-01}\n")
    huge_specs = t / "hugespec" / "docs" / "specs"
    write(huge_specs / "05-functional-requirements.md",
          "# Functional requirements\n\n" + ("A long paragraph of prose. " * 40 + "\n") *
          (BIG // 1080 + 1))
    a_file = write(t / "plain-file", "not a folder\n")

    runs = [
        ("scaffold: vars.json is not JSON", 2,
         [str(SCAFFOLD), "--target", str(target), "--vars", str(write(t / "v1.json", "{oops"))]),
        ("scaffold: vars.json is not UTF-8", 2,
         [str(SCAFFOLD), "--target", str(target), "--vars",
          str(write(t / "v2.json", b'{"vars": {"A": "\xe9"}}'))]),
        ("scaffold: vars.json is a list", 2,
         [str(SCAFFOLD), "--target", str(target), "--vars", str(write(t / "v3.json", "[]"))]),
        ("scaffold: flags is not a list", 2,
         [str(SCAFFOLD), "--target", str(target), "--vars",
          str(write(t / "v4.json", '{"vars": {}, "flags": "ui"}'))]),
        ("scaffold: vars.json missing", 2,
         [str(SCAFFOLD), "--target", str(target), "--vars", str(t / "absent.json")]),
        ("scaffold: .sections.json is not JSON", 1,
         [str(SCAFFOLD), "--target", str(write(t / "s2/repo/docs/specs/.sections.json",
                                                 "{oops").parents[2]),
          "--vars", str(vars_file(t / "s2", VARS))]),
        ("harness-bootstrap scaffold: vars.json is not JSON", 2,
         [str(HB_SCAFFOLD), "--target", str(t / "hb"), "--vars", str(t / "v1.json")]),
        ("harness-bootstrap scaffold: vars.json is not UTF-8", 2,
         [str(HB_SCAFFOLD), "--target", str(t / "hb"), "--vars", str(t / "v2.json")]),
        ("harness-bootstrap scaffold: vars.json is a list", 2,
         [str(HB_SCAFFOLD), "--target", str(t / "hb"), "--vars", str(t / "v3.json")]),
        ("harness-bootstrap scaffold: flags is not a list", 2,
         [str(HB_SCAFFOLD), "--target", str(t / "hb"), "--vars", str(t / "v4.json")]),
        ("harness-bootstrap scaffold: vars.json missing", 2,
         [str(HB_SCAFFOLD), "--target", str(t / "hb"), "--vars", str(t / "absent.json")]),
        ("harness-bootstrap scaffold: a destination is a folder", 1,
         [str(HB_SCAFFOLD), "--target", str(write(t / "hbd/repo/x/keep", "").parents[1]),
          "--vars", str(twin_vars(t / "hbd", HB_SCAFFOLD)), "--assets",
          str(mini_assets(t / "hbd", [{"src": "a.md", "dest": "x"}]))]),
        ("ingest: CP1252 text read as UTF-8", 2,
         [str(INGEST), str(latin1), "--via", "read", "--out", str(t / "o1.txt")]),
        ("ingest: source missing", 2, [str(INGEST), str(t / "absent.txt"), "--via", "read"]),
        ("ingest: --out under a file", 2,
         [str(INGEST), str(write(t / "ok.txt", "text\n")), "--via", "read", "--out",
          str(a_file / "o.txt")]),
        ("ingest: 10 MB text", 0,
         [str(INGEST), str(big), "--via", "read", "--out", str(t / "o2.txt")]),
        ("route_sources: plan under a file", 2,
         [str(ROUTE), str(t / "ok.txt"), "-o", str(a_file / "plan.json")]),
        ("route_sources: 10 MB text", 0, [str(ROUTE), str(big), "-o", str(t / "plan.json")]),
        ("spec-check: malformed frontmatter and a pipe in a title", None,
         [str(SPEC_CHECK), "--target", str(specs.parents[1])]),
        ("spec-check: a spec file that is not UTF-8", 2,
         [str(SPEC_CHECK), "--target", str(bad_specs.parents[1])]),
        ("spec-check: a 10 MB spec file", None,
         [str(SPEC_CHECK), "--target", str(huge_specs.parents[1])]),
    ]
    failures = []
    for label, want, args in runs:
        try:
            rc, out, err = run(args)
        except subprocess.TimeoutExpired:
            failures.append(f"{label}: did not finish within {TIMEOUT}s")
            continue
        if has_traceback(out + err):
            failures.append(f"{label}: printed a traceback (exit {rc})")
        elif rc not in (0, 1, 2) or (want is not None and rc != want):
            failures.append(f"{label}: exit {rc}, expected {want if want is not None else '1 or 2'}"
                            f": {(err or out).strip()[-200:]}")
        elif rc == 2 and len([ln for ln in err.strip().splitlines() if ln.strip()]) > 2:
            failures.append(f"{label}: the error took {len(err.strip().splitlines())} lines")
    return "; ".join(failures) or None


CASES: dict[str, Case] = {
    "a missing variable writes nothing": case_missing_var_writes_nothing,
    "a refused --force re-run keeps the prior spec set": case_failed_rerun_keeps_prior_output,
    "a placeholder left in a destination path is refused": case_placeholder_in_destination,
    "a destination outside the target is refused": case_destination_outside_target,
    "two entries writing one file are refused": case_duplicate_destination,
    "a failure while applying rolls back": case_apply_failure_rolls_back,
    "Ctrl-C while applying rolls back": case_interrupt_rolls_back,
    "an original that cannot be restored is kept": case_unrestorable_original_is_kept,
    "a killed run is refused, then recovered": case_killed_run_is_recoverable,
    "a finished run is not undone": case_finished_run_is_not_undone,
    "a read-only file is replaced and restored": case_read_only_file,
    # The same engine promises, against harness-bootstrap's twin scaffolder.
    **{f"harness-bootstrap: {label}": functools.partial(fn, script=HB_SCAFFOLD) for label, fn in (
        ("a placeholder left in a destination path is refused", case_placeholder_in_destination),
        ("a destination outside the target is refused", case_destination_outside_target),
        ("two entries writing one file are refused", case_duplicate_destination),
        ("a failure while applying rolls back", case_apply_failure_rolls_back),
        ("Ctrl-C while applying rolls back", case_interrupt_rolls_back),
        ("an original that cannot be restored is kept", case_unrestorable_original_is_kept),
        ("a killed run is refused, then recovered", case_killed_run_is_recoverable),
        ("a finished run is not undone", case_finished_run_is_not_undone),
        ("a read-only file is replaced and restored", case_read_only_file),
    )},
    "an empty extraction fails and keeps the earlier output": case_ingest_empty_fails_and_keeps_output,
    "a sheet, table or slide heading alone is an empty extraction":
        case_ingest_headings_alone_are_empty,
    "malformed and oversized inputs end without a traceback": case_no_tracebacks,
}


def main() -> int:
    problems = self_test()
    if problems:
        print("FAIL: check_spec_cli self-test - this gate cannot be trusted:")
        for p in problems:
            print(f"  {p}")
        return 1
    print("  self-test: the traceback detector and the tree comparison both fire")
    if "--self-test" in sys.argv[1:]:
        return 0
    failed = 0
    for label, fn in CASES.items():
        with tempfile.TemporaryDirectory() as td:
            try:
                why = fn(pathlib.Path(td))
            except Exception as e:  # noqa: BLE001 - a crashing case is a failing case
                why = f"the case itself crashed: {type(e).__name__}: {e}"
        if why:
            failed += 1
            print(f"  FAIL  {label}: {why}")
        else:
            print(f"  ok    {label}")
    print(f"\n  {len(CASES) - failed}/{len(CASES)} spec-builder CLI promises hold.")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
