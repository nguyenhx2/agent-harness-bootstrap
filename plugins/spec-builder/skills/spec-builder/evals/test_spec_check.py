#!/usr/bin/env python3
"""Tests for spec-check.py and route_sources.py that need a process, a repo or a browser stand-in.

spec-check.py carries its own self-test for every detector. This file covers what that cannot: the
command line (--impact against a real git history, --replies on stdin, --evidence), the JavaScript
inside confirmation.html (run under node against a minimal DOM, since nothing else ever executes
it), and the reader-dependency messages of route_sources.py on a machine with no readers.

    python spec-builder/evals/test_spec_check.py

Stdlib only. node and git are used when present; a CI run (CI=true) fails instead of skipping.
"""
from __future__ import annotations

import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SKILL = Path(__file__).resolve().parent.parent
SPEC_CHECK = SKILL / "assets" / "scripts" / "spec-check.py"
ROUTE = SKILL / "scripts" / "route_sources.py"
REQUIRE = os.environ.get("CI", "").lower() in ("1", "true", "yes")


def load(path: Path, name: str):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod
    spec.loader.exec_module(mod)
    return mod


sc = load(SPEC_CHECK, "spec_check_under_test")


def need(tool: str) -> str:
    found = shutil.which(tool)
    if not found:
        if REQUIRE:
            raise AssertionError(f"{tool} is required in CI and was not found")
        raise unittest.SkipTest(f"{tool} not installed")
    return found


def cli(*args: str, cwd: Path | None = None, stdin: str | None = None) -> subprocess.CompletedProcess:
    return subprocess.run([sys.executable, "-I", str(SPEC_CHECK), *args], capture_output=True,
                          text=True, encoding="utf-8", input=stdin, cwd=cwd, timeout=300)


# A DOM just big enough for the page's script: elements, text, radios, inputs, a button.
DRIVER = r"""
const fs = require("fs");
const [htmlPath, stepsPath] = process.argv.slice(2);
const html = fs.readFileSync(htmlPath, "utf8");
const steps = JSON.parse(fs.readFileSync(stepsPath, "utf8"));
class El {
  constructor(tag) { this.tag = tag; this.kids = []; this.attrs = {}; this.handlers = {};
    this._text = ""; this.value = ""; this.checked = false; this.className = ""; }
  set textContent(t) { this._text = String(t); this.kids = []; }
  get textContent() { return this._text + this.kids.map(k => k.textContent).join(""); }
  appendChild(c) { this.kids.push(c); this.lastChild = c; return c; }
  setAttribute(k, v) { this.attrs[k] = v; }
  addEventListener(ev, fn) { (this.handlers[ev] = this.handlers[ev] || []).push(fn); }
  fire(ev) { (this.handlers[ev] || []).forEach(f => f()); }
  select() {}
}
function walk(e, out) { out.push(e); (e.kids || []).forEach(k => walk(k, out)); return out; }
const data = new El("script");
data.textContent = html.split('id="spec-data">')[1].split("</script>")[0];
const app = new El("div");
const sink = [];
const document = {
  createElement: t => new El(t),
  createTextNode: t => { const e = new El("#text"); e._text = t; return e; },
  getElementById: id => id === "spec-data" ? data : app,
  execCommand: () => true,
};
const scripts = html.split("<script>");
const code = scripts[scripts.length - 1].split("</script>")[0];
new Function("document", "navigator", code)(document, undefined);
const all = () => walk(app, []);
const area = () => all().find(e => e.tag === "textarea");
for (const s of steps) {
  if (s.radio) {
    const r = all().find(e => e.tag === "input" && e.type === "radio" && e.name === "dec-" + s.radio[0] && e.value === s.radio[1]);
    r.checked = true; r.fire("change");
  } else if (s.text) {
    const t = all().filter(e => e.tag === "input" && e.type === "text")[s.text[0]];
    t.value = s.text[1]; t.fire("input");
  }
}
process.stdout.write(JSON.stringify({block: area().value, rows: all().filter(e => e.tag === "tr").length}));
"""


class SpecCheckProcess(unittest.TestCase):
    def fixture(self, tmp: str) -> Path:
        return sc._fixture(Path(tmp))

    def test_html_script_builds_the_reply_block_and_checkcli_takes_it_back(self):
        node = need("node")
        with tempfile.TemporaryDirectory() as tmp:
            root = self.fixture(tmp)
            self.assertEqual(cli("--write", "--html", "--target", str(root)).returncode, 0)
            page = root / "docs/specs/confirmation.html"
            steps = root / "steps.json"
            driver = root / "driver.js"
            driver.write_text(DRIVER, encoding="utf-8")
            # text fields in page order: FR-01 comment, FR-02 comment, OI-01 answer, AS-01 comment
            steps.write_text(json.dumps([
                {"radio": ["FR-02", "change"]}, {"text": [1, "add | SSO\nplease"]},
                {"text": [2, "in-app"]}, {"radio": ["AS-01", "yes"]}]), encoding="utf-8")
            out = subprocess.run([node, str(driver), str(page), str(steps)], capture_output=True,
                                 text=True, encoding="utf-8", timeout=60)
            self.assertEqual(out.returncode, 0, out.stderr)
            got = json.loads(out.stdout)
            self.assertGreater(got["rows"], 5)
            self.assertIn("FR-02 | change | add / SSO please", got["block"])
            self.assertIn("OI-01 | in-app", got["block"])
            self.assertIn("AS-01 | yes |", got["block"])
            self.assertNotIn("FR-01 |", got["block"], "an unanswered row must not be in the block")
            back = cli("--replies", "-", "--target", str(root), stdin=got["block"])
            self.assertEqual(back.returncode, 0, back.stdout + back.stderr)
            sheet = (root / "docs/specs/confirmation.md").read_text(encoding="utf-8")
            self.assertIn("| change | add / SSO please |", sheet)
            index = json.loads((root / "docs/specs/index.json").read_text(encoding="utf-8"))
            self.assertEqual(index["frs"][1]["decision"], "change")

    def test_impact_against_a_real_history(self):
        git = need("git")
        with tempfile.TemporaryDirectory() as tmp:
            root = self.fixture(tmp)

            def g(*a: str) -> None:
                subprocess.run([git, "-C", str(root), "-c", "user.name=t", "-c", "user.email=t@t",
                                "-c", "commit.gpgsign=false", *a], check=True, capture_output=True)
            self.assertEqual(cli("--write", "--target", str(root)).returncode, 0)
            g("init", "-q")
            g("add", "-A")
            g("commit", "-q", "-m", "base")
            same = cli("--impact", "HEAD", "--target", str(root))
            self.assertEqual(same.returncode, 0, same.stderr)
            self.assertIn("no FR changed since HEAD", same.stdout)
            f05 = root / "docs/specs/05-functional-requirements.md"
            f05.write_text(f05.read_text(encoding="utf-8").replace("status is Rejected",
                                                                   "status is Refused"),
                           encoding="utf-8")
            (root / "tests/test_reject.py").write_text("# AC-01.1\n", encoding="utf-8")
            moved = cli("--impact", "HEAD", "--target", str(root))
            self.assertEqual(moved.returncode, 0, moved.stderr)
            self.assertIn("FR-01  changed", moved.stdout)
            self.assertNotIn("FR-02", moved.stdout)
            self.assertIn("TASK-001", moved.stdout)
            self.assertIn("tests/test_reject.py", moved.stdout)
            bad = cli("--impact", "no-such-ref", "--target", str(root))
            self.assertEqual(bad.returncode, 2)
            self.assertNotIn("Traceback", bad.stderr)
            self.assertEqual(len(bad.stderr.strip().splitlines()), 1, bad.stderr)

    def test_impact_outside_a_repository_is_one_line(self):
        need("git")
        with tempfile.TemporaryDirectory() as tmp:
            root = self.fixture(tmp)
            out = cli("--impact", "HEAD", "--target", str(root))
            self.assertEqual(out.returncode, 2)
            self.assertNotIn("Traceback", out.stderr)

    def test_evidence_is_opt_in_on_the_command_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.fixture(tmp)
            self.assertEqual(cli("--write", "--target", str(root)).returncode, 0)
            (root / "tests/test_status.py").unlink()
            self.assertEqual(cli("--target", str(root)).returncode, 0)
            red = cli("--evidence", "--target", str(root))
            self.assertEqual(red.returncode, 1)
            self.assertIn("[evidence]", red.stdout)

    def test_vague_is_only_ever_a_warning(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.fixture(tmp)
            f05 = root / "docs/specs/05-functional-requirements.md"
            f05.write_text(f05.read_text(encoding="utf-8").replace(
                "shows the status of every request they own",
                "is intuitive, fast and user-friendly, etc."), encoding="utf-8")
            out = cli("--write", "--target", str(root))
            self.assertEqual(out.returncode, 0, out.stdout)
            self.assertIn("[vague]", out.stdout)

    def test_elicitation_report(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.fixture(tmp)
            out = cli("--write", "--elicitation", "--target", str(root))
            self.assertEqual(out.returncode, 0, out.stdout)
            self.assertIn("1 answered, 1 assumed, 1 open", out.stdout)
            self.assertIn("the line manager", out.stdout)
            self.assertIn("AS-01", out.stdout)

    def test_a_language_without_labels_is_one_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.fixture(tmp)
            out = cli("--write", "--lang", "fr", "--target", str(root))
            self.assertEqual(out.returncode, 2)
            self.assertIn("labels", out.stderr)
            self.assertNotIn("Traceback", out.stderr)


class RouteSourcesDependencies(unittest.TestCase):
    """A machine with no optional reader: every missing library says how to install it and what the
    skill will do instead."""

    def run_bare(self, *argv: str) -> subprocess.CompletedProcess:
        poison = ("fitz", "docx", "pptx", "openpyxl", "anydoc", "markitdown")
        code = ("import sys, runpy\n"
                f"for m in {poison!r}: sys.modules[m] = None\n"
                "sys.argv = ['route_sources.py'] + sys.argv[1:]\n"
                f"runpy.run_path({str(ROUTE)!r}, run_name='__main__')\n")
        env = dict(os.environ)
        # markitdown may also be a console script; hide PATH entries that carry it
        env["PATH"] = os.pathsep.join(p for p in env.get("PATH", "").split(os.pathsep)
                                      if not (Path(p) / "markitdown").exists()
                                      and not (Path(p) / "markitdown.exe").exists())
        return subprocess.run([sys.executable, "-c", code, *argv], capture_output=True, text=True,
                              encoding="utf-8", env=env, timeout=120)

    def test_ingest_names_the_install_when_its_reader_is_gone(self):
        ingest = SKILL / "scripts" / "ingest.py"
        code = ("import sys, runpy\n"
                "for m in ('docx', 'markitdown', 'anydoc'): sys.modules[m] = None\n"
                "sys.argv = ['ingest.py'] + sys.argv[1:]\n"
                f"runpy.run_path({str(ingest)!r}, run_name='__main__')\n")
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "brief.docx"
            src.write_bytes(b"PK\x03\x04")
            out = subprocess.run([sys.executable, "-c", code, str(src), "--via", "native"],
                                 capture_output=True, text=True, encoding="utf-8", timeout=120)
        self.assertNotIn("Traceback", out.stdout + out.stderr)
        self.assertIn("pip install python-docx", out.stdout + out.stderr)
        self.assertIn("UNREADABLE", out.stdout + out.stderr)

    def test_each_missing_reader_names_its_install_and_its_fallback(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "brief.pdf"
            src.write_bytes(b"%PDF-1.4\n%%EOF\n")
            out = self.run_bare(str(src))
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertNotIn("Traceback", out.stderr)
        for lib, install in (("pymupdf", "pip install pymupdf"), ("docx", "pip install python-docx"),
                             ("pptx", "pip install python-pptx"),
                             ("openpyxl", "pip install openpyxl"),
                             ("markitdown", "pip install 'markitdown[all]'"),
                             ("anydoc", "pip install firecrawl-anydoc")):
            line = next((ln for ln in out.stdout.splitlines()
                         if ln.strip().startswith(f"MISSING {lib}")), "")
            self.assertIn(install, line, f"{lib}: {line!r}")
            self.assertIn("without it:", line, f"{lib}: no fallback stated")
        self.assertIn("UNREADABLE", out.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
