#!/usr/bin/env python3
"""Build the repo's module-boundary map and flag a NEW cross-module import edge.

The question this answers is the one the dev-agent brief asks before a change: "does this import
cross a module line that nobody agreed to?". It does not draw a picture. Stdlib only.

Outputs, from the repo root:
  docs/context/code-graph.md      COMMITTED. One row per module: owner, the modules it depends
                                  on, the modules that depend on it. This list IS the set of
                                  allowed cross-module edges - a new edge shows up as a diff line
                                  in review, and --check / --file compare the code against it.
  .claude/state/code-graph.json   machine state (gitignored): modules -> files + owner, edges with
                                  reference counts. Read by guard-agent-scope, /new-task and the
                                  harness-graph scanner; the shape is a contract, keep it.

ON DEMAND, AND ONLY WHERE IT HAS SOMETHING TO SAY. A build writes nothing, and says so, unless the
repo declares at least 2 modules (a workspace manifest - pnpm-workspace.yaml, package.json
"workspaces", Cargo [workspace], go.work, 2+ pyproject.toml - or a code-map.json at the repo root)
AND the first build finds at least 1 cross-module edge, or code-map.json declares a boundary
policy ("allow" / "forbid" edge lists). No file-count threshold: a 400-file crate and a 1,300-file
script repo both got useless maps, a 1,100-file workspace got a perfect one. With no map, every
mode exits 0: an absent graph is never an audit failure.

code-map.json (all keys optional):
  {"modules": {"api": "apps/api", "core": "packages/core"},   # or a list of paths
   "allow":  [["api", "core"]],                               # the only edges permitted
   "forbid": [["core", "api"]]}                               # edges that always fail --check

Edges come from static import extraction that RESOLVES each import to a repo path: relative
specifiers by path, workspace packages by their manifest name (package.json, go.mod, Cargo.toml),
Python modules by the file that exists. Nothing is matched by bare file name - that is what made
the previous extractor report an edge between every pair of modules in a monorepo full of
index.ts files. Each language resolver (JS/TS, Python, Go, Rust, Java, PHP, Ruby) is proven in
--self-test on a positive, a negative and a same-name fixture. What still escapes it: imports built
at runtime, path aliases other than `@/` and `~/`, C# `using` (a namespace is not a path). A missing
edge is absence of evidence.

Usage:
  python .claude/scripts/code-graph.py                 # rebuild both outputs (or say why not)
  python .claude/scripts/code-graph.py --force         # write the map even below the threshold
  python .claude/scripts/code-graph.py --check         # exit 1 if the code has an edge the map lacks
                                                       # (no map yet: nothing to check, exit 0)
  python .claude/scripts/code-graph.py --file PATH     # new edges introduced by one file
  python .claude/scripts/code-graph.py --file PATH --hook   # same, as PostToolUse JSON (graph-stale)
  python .claude/scripts/code-graph.py --self-test     # prove the detector can fire
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import posixpath
import re
import sys

SKIP_DIRS = {".git", "node_modules", "dist", "build", "vendor", "target", ".venv", "venv",
             "__pycache__", ".claude", ".cursor", ".codex", "coverage", ".next", "out"}
JS_EXTS = (".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs")
SOURCE_EXTS = set(JS_EXTS) | {".py", ".go", ".java", ".cs", ".rb", ".php", ".rs"}
MAP_MD = "docs/context/code-graph.md"
STATE_JSON = ".claude/state/code-graph.json"
FLAGGED = ".claude/state/code-graph.flagged"

JS_RES = [re.compile(r"""\bfrom\s*['"]([^'"\n]+)['"]"""),
          re.compile(r"""\bimport\s*['"]([^'"\n]+)['"]"""),
          re.compile(r"""\bimport\s*\(\s*['"]([^'"\n]+)['"]\s*\)"""),
          re.compile(r"""\brequire\s*\(\s*['"]([^'"\n]+)['"]\s*\)""")]
PY_FROM = re.compile(r"^[ \t]*from[ \t]+(\.*[\w\.]*)[ \t]+import[ \t]+(\([^)]*\)|[^\n]*)", re.M)
PY_IMPORT = re.compile(r"^[ \t]*import[ \t]+([\w\.]+(?:[ \t]*,[ \t]*[\w\.]+)*)", re.M)
GO_BLOCK = re.compile(r"^import\s*\(([^)]*)\)", re.M)
GO_ONE = re.compile(r'^import\s+(?:[\w\.]+\s+)?"([^"]+)"', re.M)
GO_STR = re.compile(r'"([^"]+)"')
RS_USE = re.compile(r"^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?use[ \t]+([^;]+);", re.M)
RS_EXTERN = re.compile(r"^[ \t]*extern[ \t]+crate[ \t]+(\w+)", re.M)
# A path built from quoted segments: ROOT / "scripts" / "x.py", "scripts/x.py", ("a", "b.py").
PATH_LIT = re.compile(r"""(?:["'][^"'\n]+["'][ \t]*[/,][ \t]*)*["'][^"'\n]+["']""")
SYS_PATH = re.compile(r"sys\.path\.(?:insert|append)\(([^\n]*)\)")
QUOTED = re.compile(r"""["']([^"'\n]+)["']""")
JAVA_IMPORT = re.compile(r"^import\s+(static\s+)?([\w\.]+)\s*;", re.M)
PHP_USE = re.compile(r"^use\s+([\w\\]+)", re.M)
RB_REQ = re.compile(r"""^\s*require(_relative)?\s*\(?\s*['"]([^'"]+)['"]""", re.M)


def module_of(rel: str) -> str:
    """Module = the first meaningful path segment. src/auth/x.py -> src/auth; scripts/x.py -> scripts.

    The fallback for a repo that declares no modules; a declared workspace uses Repo.module_of."""
    parts = rel.split("/")
    if parts[0] in ("src", "app", "lib", "pkg", "packages", "apps") and len(parts) > 2:
        return f"{parts[0]}/{parts[1]}"
    return parts[0] if len(parts) > 1 else "(root)"


def _strings(text: str) -> list[str]:
    return [a or b for a, b in re.findall(r'"([^"\n]*)"|\'([^\'\n]*)\'', text)]


def _members(root: pathlib.Path, patterns: list[str]) -> set[str]:
    """Workspace globs -> repo-relative directories that exist. A negated pattern is ignored."""
    out: set[str] = set()
    for pat in patterns:
        pat = pat.strip().removeprefix("./").rstrip("/")
        if not pat or pat.startswith("!") or pat.startswith("/") or ".." in pat.split("/"):
            continue
        if "*" in pat or "?" in pat or "[" in pat:
            hits = [h for h in root.glob(pat.replace("**", "*")) if h.is_dir()]
        else:
            hits = [root / pat] if (root / pat).is_dir() else []
        for h in hits:
            rel = h.relative_to(root).as_posix()
            if rel != "." and not set(rel.split("/")) & SKIP_DIRS:
                out.add(rel)
    return out


class Repo:
    """One walk of the tree: source files, their directories, workspace packages and modules."""

    def __init__(self, root: pathlib.Path):
        self.root = root
        self.files: list[str] = []
        self.dirs: set[str] = {""}
        self.manifest_dirs: set[str] = set()
        self.packages: dict[str, str] = {}      # JS import name -> repo-relative dir
        self.go_mods: dict[str, str] = {}       # go module path -> repo-relative dir
        self.crates: dict[str, str] = {}        # Rust crate name (underscored) -> repo-relative dir
        self.pyprojects: list[str] = []
        self.members: dict[str, str] = {}       # module directory -> module name
        self.policy: dict = {}
        for cur, dirnames, filenames in os.walk(root):
            dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
            rel_dir = pathlib.Path(cur).relative_to(root).as_posix()
            rel_dir = "" if rel_dir == "." else rel_dir
            self.dirs.add(rel_dir)
            for name in sorted(filenames):
                rel = f"{rel_dir}/{name}" if rel_dir else name
                if pathlib.PurePosixPath(name).suffix in SOURCE_EXTS:
                    self.files.append(rel)
                if name in ("package.json", "tsconfig.json", "go.mod", "Cargo.toml"):
                    self.manifest_dirs.add(rel_dir)
                    self._read_manifest(pathlib.Path(cur) / name, rel_dir)
                elif name == "pyproject.toml":
                    self.pyprojects.append(rel_dir)
        self.file_set = set(self.files)
        self._suffix: dict[str, str] | None = None
        self._declare_modules()

    def _read_manifest(self, path: pathlib.Path, rel_dir: str) -> None:
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            return
        if path.name == "package.json":
            try:
                name = json.loads(text).get("name")
            except (json.JSONDecodeError, AttributeError):
                name = None
            if isinstance(name, str) and name:
                self.packages[name] = rel_dir
        elif path.name == "go.mod":
            m = re.search(r"^module\s+(\S+)", text, re.M)
            if m:
                self.go_mods[m.group(1)] = rel_dir
        elif path.name == "Cargo.toml":
            m = re.search(r'^\[package\][^\[]*?^name\s*=\s*"([^"]+)"', text, re.M | re.S)
            if m:
                self.crates[m.group(1).replace("-", "_")] = rel_dir
            lib = re.search(r'^\[lib\][^\[]*?^name\s*=\s*"([^"]+)"', text, re.M | re.S)
            if lib:
                self.crates[lib.group(1).replace("-", "_")] = rel_dir

    # ---- declared modules -------------------------------------------------------------------
    def _read(self, rel: str) -> str:
        try:
            return (self.root / rel).read_text(encoding="utf-8", errors="replace")
        except OSError:
            return ""

    def workspace_dirs(self) -> set[str]:
        """Module directories the repo's own manifests declare."""
        pats: list[str] = []
        text = self._read("pnpm-workspace.yaml")
        sect = re.search(r"^packages:[ \t]*\n((?:[ \t]+.*\n?|\n)*)", text, re.M)
        if sect:
            pats += re.findall(r"^[ \t]*-[ \t]*['\"]?([^'\"#\s]+)", sect.group(1), re.M)
        try:
            ws = json.loads(self._read("package.json") or "{}").get("workspaces")
            ws = ws.get("packages") if isinstance(ws, dict) else ws
            pats += [w for w in ws if isinstance(w, str)] if isinstance(ws, list) else []
        except (json.JSONDecodeError, AttributeError):
            pass
        cargo = re.search(r"^\[workspace\][^\[]*?^members\s*=\s*\[(.*?)\]", self._read("Cargo.toml"),
                          re.M | re.S)
        if cargo:
            pats += _strings(cargo.group(1))
        gowork = self._read("go.work")
        pats += re.findall(r"^use[ \t]+([^\s(]+)", gowork, re.M)
        block = re.search(r"^use[ \t]*\(([^)]*)\)", gowork, re.M)
        if block:
            pats += block.group(1).split()
        found = _members(self.root, pats)
        py = {d for d in self.pyprojects if d}
        if len(py) >= 2:
            found |= py
        return found

    def _declare_modules(self) -> None:
        """Modules the repo declares itself: code-map.json first, else its workspace manifest."""
        try:
            cm = json.loads(self._read("code-map.json") or "{}")
        except json.JSONDecodeError:
            cm = {}
        cm = cm if isinstance(cm, dict) else {}
        mods = cm.get("modules")
        if isinstance(mods, dict):
            self.members = {str(v).strip("/"): str(k) for k, v in mods.items() if isinstance(v, str)}
        elif isinstance(mods, list):
            self.members = {str(v).strip("/"): str(v).strip("/") for v in mods if isinstance(v, str)}
        else:
            self.members = {d: d for d in self.workspace_dirs()}
        self.members.pop("", None)

        def pairs(key: str) -> set[tuple[str, str]]:
            raw = cm.get(key)
            return {(e[0], e[1]) for e in raw if isinstance(e, list) and len(e) == 2
                    and all(isinstance(x, str) for x in e)} if isinstance(raw, list) else set()
        self.policy = {"allow": pairs("allow"), "forbid": pairs("forbid"),
                       "declared": "allow" in cm or "forbid" in cm}
        self._member_dirs = sorted(self.members, key=len, reverse=True)

    def module_of(self, rel: str) -> str:
        for d in self._member_dirs:
            if rel.startswith(d + "/"):
                return self.members[d]
        return module_of(rel)

    # ---- resolution helpers -----------------------------------------------------------------
    def by_suffix(self, suffix: str) -> str | None:
        if self._suffix is None:
            self._suffix = {}
            for f in self.files:
                parts = f.split("/")
                for i in range(len(parts)):
                    self._suffix.setdefault("/".join(parts[i:]), f)
        return self._suffix.get(suffix)

    def js_target(self, base: str) -> str | None:
        """A resolved JS path -> the repo path it names (file, index file, or the bare path)."""
        if base.startswith(".."):
            return None
        for cand in [base] + [base + e for e in JS_EXTS] + [f"{base}/index{e}" for e in JS_EXTS]:
            if cand in self.file_set:
                return cand
        return f"{base}/_" if base in self.dirs else base

    def pkg_root(self, rel: str) -> str:
        d = posixpath.dirname(rel)
        while True:
            if d in self.manifest_dirs or not d:
                return d
            d = posixpath.dirname(d)

    def py_target(self, dotted: list[str], bases: list[str]) -> str | None:
        for base in bases:
            for k in range(len(dotted), 0, -1):
                p = posixpath.join(base, *dotted[:k]) if base else "/".join(dotted[:k])
                if p + ".py" in self.file_set:
                    return p + ".py"
                if p in self.dirs:
                    return p + "/__init__.py"
        return None

    def py_roots(self) -> list[str]:
        """Where an absolute import may start: the repo root, src, and every pyproject member."""
        out = ["", "src"]
        for d in sorted(d for d in self.pyprojects if d):
            out += [d, f"{d}/src"]
        return out

    def path_literal(self, text: str) -> list[str]:
        """Repo paths a source text names with quoted segments: ROOT / "scripts" / "x.py"."""
        out = []
        for m in PATH_LIT.finditer(text):
            segs = [x.strip("/") for x in QUOTED.findall(m.group(0))]
            joined = "/".join(segs) if len(segs) > 1 else segs[0]
            joined = posixpath.normpath(joined)
            if "/" in joined and not joined.startswith(("..", "/")) and joined in self.file_set:
                out.append(joined)
        return out

    def rs_resolve(self, crate_dir: str, segs: list[str], start: str | None = None) -> str | None:
        """Walk `a::b::c` through a crate's module files; the deepest file that exists, else the
        crate root (lib.rs, or main.rs) when the first segment is an item defined there."""
        src = posixpath.join(crate_dir, "src") if crate_dir else "src"
        cur = start if start is not None else src
        hit = None
        for seg in segs:
            for cand in (f"{cur}/{seg}.rs", f"{cur}/{seg}/mod.rs"):
                if cand in self.file_set:
                    hit = cand
                    break
            else:
                break
            cur = f"{cur}/{seg}"
        if hit:
            return hit
        if start is not None:
            return None
        for root_file in ("lib.rs", "main.rs"):
            if f"{src}/{root_file}" in self.file_set:
                return f"{src}/{root_file}"
        return None

    def crate_of(self, rel: str) -> str:
        d = posixpath.dirname(rel)
        while d and d not in self.manifest_dirs:
            d = posixpath.dirname(d)
        return d


def _rs_expand(text: str) -> list[list[str]]:
    """`crate::{a, b::{c, d}}` -> [[crate, a], [crate, b, c], [crate, b, d]]. Aliases dropped."""
    text = re.sub(r"\s+", "", text)

    def go(t: str) -> list[list[str]]:
        i = t.find("{")
        if i < 0:
            return [[x for x in t.split("::") if x]] if t else [[]]
        head = [x for x in t[:i].split("::") if x]
        depth, parts, cur = 0, [], ""
        for ch in t[i + 1:]:
            if ch == "{":
                depth += 1
            elif ch == "}":
                if depth == 0:
                    break
                depth -= 1
            if ch == "," and depth == 0:
                parts.append(cur)
                cur = ""
            else:
                cur += ch
        parts.append(cur)
        return [head + sub for p in parts if p for sub in go(p)]
    out = []
    for path in go(text):
        path = path[:path.index("as")] if "as" in path else path
        out.append([x for x in path if x not in ("self", "*")])
    return out


def targets(repo: Repo, rel: str) -> list[tuple[str, str]]:
    """Every intra-repo path the file at `rel` imports, as (target path, import text)."""
    try:
        text = (repo.root / rel).read_text(encoding="utf-8", errors="replace")
    except OSError:
        return []
    ext = posixpath.splitext(rel)[1]
    here = posixpath.dirname(rel)
    out: list[tuple[str, str]] = []

    def add(t: str | None, spec: str) -> None:
        if t:
            out.append((t, spec))

    if ext in JS_EXTS:
        for rx in JS_RES:
            for spec in rx.findall(text):
                if spec.startswith("."):
                    add(repo.js_target(posixpath.normpath(posixpath.join(here, spec))), spec)
                elif spec.startswith(("@/", "~/")):
                    root = repo.pkg_root(rel)
                    src = posixpath.join(root, "src") if root else "src"
                    base = src if src in repo.dirs else root
                    add(repo.js_target(posixpath.normpath(posixpath.join(base, spec[2:]))), spec)
                else:
                    parts = spec.split("/")
                    name = "/".join(parts[:2]) if spec.startswith("@") else parts[0]
                    if name in repo.packages:
                        add(f"{repo.packages[name]}/_" if repo.packages[name] else "_", spec)
    elif ext == ".py":
        # A script that edits sys.path names the directories its bare imports resolve from.
        extra = []
        for call in SYS_PATH.findall(text):
            for lit in PATH_LIT.finditer(call):
                segs = [x.strip("/") for x in QUOTED.findall(lit.group(0))]
                d = posixpath.normpath("/".join(segs))
                if d in repo.dirs and d != ".":
                    extra.append(d)
        stdlib = sys.stdlib_module_names

        def absolute(dotted: list[str]) -> str | None:
            if not dotted:
                return None
            bases = [here] + [b for b in extra + repo.py_roots() if b != here]
            if dotted[0] in stdlib:     # json, logging, types: the stdlib wins unless it is local
                bases = [here]
            return repo.py_target(dotted, bases)

        for mod, names in PY_FROM.findall(text):
            dots = len(mod) - len(mod.lstrip("."))
            dotted = [p for p in mod.lstrip(".").split(".") if p]
            subs = [n.split(" ")[0] for n in
                    re.sub(r"#[^\n]*", "", names).strip("() \t\r\n").replace("\n", " ").split(",")
                    if n.strip()]
            if dots:
                base = here
                for _ in range(dots - 1):
                    base = posixpath.dirname(base)
                for n in subs or [""]:
                    add(repo.py_target(dotted + ([n] if n else []), [base]) or
                        repo.py_target(dotted, [base]), mod)
            else:
                for n in subs or [""]:
                    add(absolute(dotted + ([n] if n else [])) or absolute(dotted), mod)
        for group in PY_IMPORT.findall(text):
            for mod in group.split(","):
                mod = mod.strip()
                add(absolute(mod.split(".")), mod)
        for lit in repo.path_literal(text):     # importlib / subprocess / open of a repo file
            add(lit, lit)
    elif ext == ".go":
        specs = GO_ONE.findall(text)
        for block in GO_BLOCK.findall(text):
            specs += GO_STR.findall(block)
        for spec in specs:
            for mod_path, d in repo.go_mods.items():
                if spec == mod_path or spec.startswith(mod_path + "/"):
                    rest = spec[len(mod_path):].lstrip("/")
                    add(posixpath.join(d, rest, "_") if d or rest else "_", spec)
    elif ext == ".rs":
        crate_dir = repo.crate_of(rel)
        own = [n for n, d in repo.crates.items() if d == crate_dir]
        stem = posixpath.basename(rel)[:-3]
        mod_dir = here if stem in ("mod", "lib", "main") else f"{here}/{stem}"
        for stmt in RS_USE.findall(text):
            for segs in _rs_expand(stmt):
                if not segs:
                    continue
                head, rest = segs[0], segs[1:]
                spec = "::".join(segs)
                if head == "crate":
                    add(repo.rs_resolve(crate_dir, rest), spec)
                elif head in ("self", "super"):
                    base, k = mod_dir, 0
                    while k < len(segs) and segs[k] in ("self", "super"):
                        if segs[k] == "super":
                            base = posixpath.dirname(base)
                        k += 1
                    add(repo.rs_resolve(crate_dir, segs[k:], start=base), spec)
                elif head in repo.crates and head not in ("std", "core", "alloc"):
                    add(repo.rs_resolve(repo.crates[head], rest), spec)
        for name in RS_EXTERN.findall(text):
            if name in repo.crates and name not in own:
                add(repo.rs_resolve(repo.crates[name], []), name)
    elif ext == ".java":
        for static, dotted in JAVA_IMPORT.findall(text):
            parts = dotted.split(".")
            if static:
                parts = parts[:-1]
            add(repo.by_suffix("/".join(parts) + ".java"), dotted)
    elif ext == ".php":
        for ns in PHP_USE.findall(text):
            add(repo.by_suffix(ns.replace("\\", "/") + ".php"), ns)
    elif ext == ".rb":
        for rel_flag, spec in RB_REQ.findall(text):
            spec = spec if spec.endswith(".rb") else spec + ".rb"
            if rel_flag:
                t = posixpath.normpath(posixpath.join(here, spec))
                add(t if t in repo.file_set else None, spec)
            else:
                add(repo.by_suffix("lib/" + spec), spec)
    return out


def file_edges(repo: Repo, rel: str) -> dict[tuple[str, str], str]:
    """Cross-module edges one file creates -> the import text that created it."""
    src = repo.module_of(rel)
    found: dict[tuple[str, str], str] = {}
    for tgt, spec in targets(repo, rel):
        dst = repo.module_of(tgt)
        if dst != src:
            found.setdefault((src, dst), spec)
    return found


def owners(root: pathlib.Path) -> dict[str, str]:
    """Best-effort: match 'Owns <paths>' in .claude/agents/*.md descriptions to module prefixes."""
    out: dict[str, str] = {}
    agents = root / ".claude" / "agents"
    for a in sorted(agents.glob("*.md")) if agents.exists() else []:
        head = a.read_text(encoding="utf-8", errors="replace")[:600]
        m = re.search(r"Owns\s+([^\.\n]+)", head)
        if m:
            for chunk in re.split(r"[,;]", m.group(1)):
                out[chunk.strip().rstrip("/*").rstrip("/")] = a.stem
    return out


def build(root: pathlib.Path, repo: Repo | None = None) -> dict:
    repo = repo or Repo(root)
    mods: dict[str, list[str]] = {}
    edges: dict[tuple[str, str], int] = {}
    for rel in repo.files:
        src = repo.module_of(rel)
        mods.setdefault(src, []).append(rel)
        for tgt, _spec in targets(repo, rel):
            dst = repo.module_of(tgt)
            if dst != src:
                edges[(src, dst)] = edges.get((src, dst), 0) + 1
    own = owners(root)

    def owner_of(mod: str) -> str:
        for prefix, agent in own.items():
            if mod == prefix or mod.startswith(prefix.rstrip("/") + "/") or prefix.endswith(mod):
                return agent
        return "-"

    return {
        # No generated_at here: generated files carry no timestamp (prompt-cache prefix content,
        # and a timestamp turns every rebuild into a diff).
        "modules": {m: {"files": fs, "owner": owner_of(m)} for m, fs in sorted(mods.items())},
        "edges": [{"from": a, "to": b, "refs": n} for (a, b), n in sorted(edges.items())],
    }


def worth_building(repo: Repo, graph: dict) -> tuple[bool, str]:
    """The structural threshold: is there a module boundary here for a map to say anything about?

    Yes when a boundary policy is declared, or when the repo declares at least 2 modules and the
    first build found at least 1 cross-module edge. File counts play no part."""
    if repo.policy.get("declared"):
        return True, "a boundary policy is declared (code-map.json)"
    declared = len(repo.members)
    if declared < 2:
        return False, (f"{declared} declared module(s): needs a workspace manifest or code-map.json "
                       "naming at least 2")
    if not graph["edges"]:
        return False, f"{declared} declared modules, but the first build found no edge between them"
    return True, f"{declared} declared modules, {len(graph['edges'])} edge(s)"


def render_md(graph: dict) -> str:
    deps: dict[str, list[str]] = {m: [] for m in graph["modules"]}
    used: dict[str, list[str]] = {m: [] for m in graph["modules"]}
    for e in graph["edges"]:
        deps.setdefault(e["from"], []).append(e["to"])
        used.setdefault(e["to"], []).append(e["from"])

    def cell(xs: list[str]) -> str:
        return ", ".join(f"`{x}`" for x in sorted(xs)) or "-"

    lines = [
        "# Code graph - module boundaries", "",
        "Generated by `.claude/scripts/code-graph.py`; regenerate with `/code-graph`, never by hand.",
        "Each row lists the cross-module imports the code has today. Treat that list as the ALLOWED",
        "set: `code-graph.py --check` fails when the code imports across a module line not listed",
        "here, and the `graph-stale` hook names such an edge on the edit that adds it. A new row",
        "entry in a diff of this file is an interface decision for review, not noise.", "",
        "| Module | Owner | Depends on | Used by |", "|---|---|---|---|",
    ]
    for m, info in graph["modules"].items():
        lines.append(f"| `{m}` | {info['owner']} | {cell(deps.get(m, []))} | {cell(used.get(m, []))} |")
    return "\n".join(lines) + "\n"


ROW = re.compile(r"^\|\s*`([^`]+)`\s*\|[^|]*\|([^|]*)\|[^|]*\|\s*$")


def baseline(root: pathlib.Path) -> set[tuple[str, str]] | None:
    """The allowed edges: the committed map first, the machine JSON as fallback."""
    md = root / MAP_MD
    if md.is_file():
        out: set[tuple[str, str]] = set()
        for line in md.read_text(encoding="utf-8", errors="replace").splitlines():
            m = ROW.match(line)
            if m:
                out.update((m.group(1), d) for d in re.findall(r"`([^`]+)`", m.group(2)))
        return out
    js = root / STATE_JSON
    if js.is_file():
        try:
            g = json.loads(js.read_text(encoding="utf-8"))
            return {(e["from"], e["to"]) for e in g.get("edges", [])
                    if isinstance(e, dict) and "from" in e and "to" in e}
        except (json.JSONDecodeError, OSError, AttributeError, TypeError):
            return None
    return None


def write_outputs(root: pathlib.Path, graph: dict) -> None:
    state = root / ".claude" / "state"
    state.mkdir(parents=True, exist_ok=True)
    (root / STATE_JSON).write_text(json.dumps(graph, indent=2) + "\n", encoding="utf-8")
    # A rebuild accepts whatever the code does now; the review of that is the diff of the map.
    (root / FLAGGED).unlink(missing_ok=True)
    (state / "code-graph.stale").unlink(missing_ok=True)   # pre-v1.20 staleness log
    md = root / MAP_MD
    md.parent.mkdir(parents=True, exist_ok=True)
    md.write_text(render_md(graph), encoding="utf-8", newline="\n")


def new_edges(root: pathlib.Path, repo: Repo, allowed: set[tuple[str, str]]) -> dict:
    """Every edge in the code that the allowed set lacks -> (example file, import text)."""
    found: dict[tuple[str, str], tuple[str, str]] = {}
    for rel in repo.files:
        for edge, spec in file_edges(repo, rel).items():
            if edge not in allowed:
                found.setdefault(edge, (rel, spec))
    return found


def check_file(root: pathlib.Path, path: str, hook: bool) -> int:
    """New edges from ONE file, each reported once until the next rebuild. Never fails."""
    allowed = baseline(root)
    pol = Repo(root).policy
    if pol.get("allow"):
        allowed = pol["allow"] | (allowed or set())
    if allowed is None and not pol.get("forbid"):
        return 0
    allowed = allowed or set()
    p = pathlib.Path(path)
    p = p if p.is_absolute() else root / p
    try:
        # Both sides resolved: macOS's /var is a link to /private/var and a Windows temp dir can be
        # an 8.3 short name, so a resolved file under an unresolved root reads as outside it.
        rel = p.resolve().relative_to(root.resolve()).as_posix()
    except ValueError:
        return 0
    if pathlib.PurePosixPath(rel).suffix not in SOURCE_EXTS or \
            set(rel.split("/")[:-1]) & SKIP_DIRS:
        return 0
    repo = Repo(root)
    if rel not in repo.file_set:
        repo.files.append(rel)
        repo.file_set.add(rel)
    fresh = {e: s for e, s in file_edges(repo, rel).items()
             if e not in allowed or e in repo.policy["forbid"]}
    flagged_path = root / FLAGGED
    try:
        seen = set(flagged_path.read_text(encoding="utf-8").splitlines())
    except OSError:
        seen = set()
    report = {e: s for e, s in fresh.items() if f"{e[0]} -> {e[1]}" not in seen}
    if not report:
        return 0
    try:
        flagged_path.parent.mkdir(parents=True, exist_ok=True)
        with flagged_path.open("a", encoding="utf-8") as fh:
            fh.writelines(f"{a} -> {b}\n" for a, b in sorted(report))
    except OSError:
        pass
    named = "; ".join(f"`{a}` -> `{b}` (import '{s}')" for (a, b), s in sorted(report.items()))
    msg = (f"{rel} adds a cross-module import the boundary map ({MAP_MD}) does not list: {named}. "
           "A new module edge is an interface decision, not a convenience. If it is intended, say "
           "so in your report so review can accept it (/code-graph records it); if not, reach the "
           "module through its published interface instead.")
    if hook:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "PostToolUse",
                                                 "additionalContext": msg}}))
    else:
        print(msg)
    return 0


def forbidden(repo: Repo) -> dict:
    """Edges in the code that code-map.json forbids -> (example file, import text)."""
    out: dict[tuple[str, str], tuple[str, str]] = {}
    if repo.policy.get("forbid"):
        for rel in repo.files:
            for edge, spec in file_edges(repo, rel).items():
                if edge in repo.policy["forbid"]:
                    out.setdefault(edge, (rel, spec))
    return out


def map_unreadable(root: pathlib.Path) -> bool:
    """A committed map with no module row at all: the build never writes one, so it is damaged."""
    md = root / MAP_MD
    if not md.is_file():
        return False
    text = md.read_text(encoding="utf-8", errors="replace")
    return not any(ROW.match(line) for line in text.splitlines())


def check(root: pathlib.Path) -> tuple[int, list[str]]:
    """--check: (1, the new edges) when the code crosses a module line the map does not list.

    No map is not a failure. The map is opt-in (/code-graph builds it), so a repo that never built
    one has agreed to no boundaries, and there is nothing for an audit to hold it to. A map that
    exists but cannot be read IS a failure: passing against it would pass everything."""
    repo = Repo(root)
    bad = forbidden(repo)
    lines = [f"code-graph: FORBIDDEN edge {a} -> {b}  ({rel}: '{spec}') - code-map.json forbids it"
             for (a, b), (rel, spec) in sorted(bad.items())]
    if map_unreadable(root):
        return 1, lines + [f"code-graph: {MAP_MD} exists but has no module row - unreadable. "
                           "Rebuild it with /code-graph."]
    allowed = baseline(root)
    if repo.policy.get("allow"):
        allowed = repo.policy["allow"] | (allowed or set())
    if allowed is None:
        if bad:
            return 1, lines
        return 0, [f"code-graph: no module-boundary map yet ({MAP_MD} missing) - nothing to "
                   "check. /code-graph builds one if you want module boundaries enforced."]
    fresh = {e: v for e, v in new_edges(root, repo, allowed).items() if e not in bad}
    lines += [f"code-graph: NEW edge {a} -> {b}  ({rel}: '{spec}')"
              for (a, b), (rel, spec) in sorted(fresh.items())]
    if fresh:
        lines.append(f"code-graph: {len(fresh)} cross-module edge(s) not in {MAP_MD}. Accept "
                     "with /code-graph after review, or remove the import.")
    if fresh or bad:
        return 1, lines
    return 0, ["code-graph: every cross-module import is in the map."]


# Resolver fixtures: (label, {path: text}, edges the resolver must find, exactly). Every language
# has a positive case (a real edge is found), a negative one (a look-alike is NOT an edge) and a
# same-name one (two modules own a file or package of the same name; only the real one links).
# The expected set is compared for equality, so a missed edge and an invented one both fail.
RESOLVER_CASES: list[tuple[str, dict[str, str], set[tuple[str, str]]]] = [
    ("js positive: workspace package + relative path across modules",
     {"apps/web/package.json": '{"name": "@x/web"}', "apps/web/src/a.ts": "import { u } from '@x/ui';\n",
      "packages/ui/package.json": '{"name": "@x/ui"}', "packages/ui/src/index.ts": "export const u = 1;\n",
      "packages/core/src/t.ts": "import { u } from '../../ui/src/index';\n"},
     {("apps/web", "packages/ui"), ("packages/core", "packages/ui")}),
    ("js negative: an npm package and a missing relative file are not edges",
     {"apps/web/src/a.ts": "import React from 'react';\nimport { z } from './nope';\nimport '@x/ghost';\n",
      "packages/ui/src/index.ts": "export const u = 1;\n"},
     set()),
    ("js same-name: every package has index.ts and ./helpers, only the named import links",
     {"packages/a/package.json": '{"name": "@x/a"}', "packages/a/src/index.ts": "import './helpers';\n",
      "packages/a/src/helpers.ts": "", "packages/b/package.json": '{"name": "@x/b"}',
      "packages/b/src/index.ts": "import { h } from './helpers';\nimport '@x/a';\n",
      "packages/b/src/helpers.ts": ""},
     {("packages/b", "packages/a")}),
    ("python positive: dotted, relative, multi-line from-import, sys.path bare import, path literal",
     {"src/billing/invoice.py": "from src.auth import session\nfrom . import tax\n"
      "from src.ledger import (\n    entry,\n    book,\n)\n",
      "src/billing/tax.py": "", "src/auth/session.py": "", "src/ledger/entry.py": "",
      "scripts/run.py": "import sys\nsys.path.insert(0, str(ROOT / \"eval\"))\nimport harness_eval\n"
      "CHECK = ROOT / \"tools\" / \"check.py\"\n",
      "eval/harness_eval.py": "", "tools/check.py": ""},
     {("src/billing", "src/auth"), ("src/billing", "src/ledger"), ("scripts", "eval"),
      ("scripts", "tools")}),
    ("python negative: stdlib name, third party, a bare name with no sys.path, a dead path literal",
     {"eval/a.py": "import json\nimport requests\nfrom pathlib import Path\nimport harness_eval\n"
      "X = ROOT / \"tools\" / \"gone.py\"\n",
      "json/__init__.py": "", "tools/harness_eval.py": ""},
     set()),
    ("python same-name: a sibling utils shadows another module's utils; an ambiguous name is not guessed",
     {"a/run.py": "import utils\n", "a/utils.py": "", "b/utils.py": "", "utils.py": "",
      "c/run.py": "import sys\nsys.path.insert(0, str(ROOT / \"b\"))\nimport utils\n"},
     {("c", "b")}),
    ("go positive: an internal package of the same go module",
     {"go.mod": "module example.com/app\n", "cmd/main.go": 'package main\nimport (\n\t"fmt"\n'
      '\t"example.com/app/internal/store"\n)\n', "internal/store/s.go": "package store\n"},
     {("cmd", "internal")}),
    ("go negative: stdlib and a foreign module are not edges",
     {"go.mod": "module example.com/app\n", "cmd/main.go": 'package main\nimport "fmt"\n'
      'import "github.com/other/lib/store"\n', "internal/store/s.go": "package store\n"},
     set()),
    ("go same-name: two modules own a package named store; the import path picks one",
     {"go.mod": "module example.com/app\n", "cmd/main.go": 'package main\nimport "example.com/app/internal/store"\n',
      "internal/store/s.go": "", "pkg/store/s.go": ""},
     {("cmd", "internal")}),
    ("rust positive: crate:: path, bin using the lib, workspace crate",
     {"Cargo.toml": '[package]\nname = "my-app"\n', "src/lib.rs": "pub mod config;\n",
      "src/config.rs": "", "src/cli/run.rs": "use crate::config::{Load, Save};\n",
      "src/bin/tool.rs": "use my_app::config::Load;\n",
      "tests/it.rs": "use my_app::Thing;\nuse std::fs;\n"},
     {("src/cli", "src"), ("src/bin", "src"), ("tests", "src")}),
    ("rust negative: std, an external crate and a sibling in the same module are not edges",
     {"Cargo.toml": '[package]\nname = "my-app"\n', "src/lib.rs": "",
      "src/cli/run.rs": "use std::io;\nuse serde::Serialize;\nuse other_crate::x;\n"
      "use super::flags::F;\nuse self::args::A;\n", "src/cli/flags.rs": "", "src/cli/args.rs": ""},
     set()),
    ("rust super: `use super::` from a nested module reaches the parent module's file",
     {"Cargo.toml": '[package]\nname = "my-app"\n', "src/lib.rs": "", "src/util.rs": "",
      "src/cli/mod.rs": "use super::util::U;\n"},
     {("src/cli", "src")}),
    ("rust same-name: two workspace crates each have config.rs; the crate name decides",
     {"Cargo.toml": '[workspace]\nmembers = ["crates/*"]\n',
      "crates/a/Cargo.toml": '[package]\nname = "a"\n', "crates/a/src/lib.rs": "",
      "crates/a/src/config.rs": "", "crates/b/Cargo.toml": '[package]\nname = "b"\n',
      "crates/b/src/lib.rs": "use crate::config::X;\nuse a::config::Y;\n",
      "crates/b/src/config.rs": "", "crates/c/Cargo.toml": '[package]\nname = "c"\n',
      "crates/c/src/lib.rs": "", "crates/c/src/config.rs": ""},
     {("crates/b", "crates/a")}),
    ("java positive: an import of a class in another module",
     {"app/Main.java": "import com.x.core.Util;\n", "core/com/x/core/Util.java": ""},
     {("app", "core")}),
    ("java negative: a JDK import is not an edge",
     {"app/Main.java": "import java.util.List;\n", "core/com/x/core/Util.java": ""}, set()),
    ("java same-name: two modules own a class named Util; the package picks one",
     {"app/Main.java": "import com.x.core.Util;\n", "core/com/x/core/Util.java": "",
      "other/com/x/other/Util.java": ""},
     {("app", "core")}),
    ("php positive: a use of a namespaced class",
     {"app/a.php": "<?php\nuse Core\\Util;\n", "core/Core/Util.php": ""}, {("app", "core")}),
    ("php negative: a vendor namespace is not an edge",
     {"app/a.php": "<?php\nuse Illuminate\\Support;\n", "core/Core/Util.php": ""}, set()),
    ("php same-name: two modules own Util.php; the namespace picks one",
     {"app/a.php": "<?php\nuse Core\\Util;\n", "core/Core/Util.php": "", "other/Other/Util.php": ""},
     {("app", "core")}),
    ("ruby positive: require_relative and a lib require across modules",
     {"app/a.rb": "require_relative '../core/util'\nrequire 'tax'\n", "core/util.rb": "",
      "billing/lib/tax.rb": ""},
     {("app", "core"), ("app", "billing")}),
    ("ruby negative: a gem require is not an edge",
     {"app/a.rb": "require 'json'\nrequire_relative 'ghost'\n", "core/util.rb": ""}, set()),
    ("ruby same-name: two modules own util.rb; the relative path picks one",
     {"app/a.rb": "require_relative '../core/util'\n", "core/util.rb": "", "other/util.rb": ""},
     {("app", "core")}),
]


def _fixture(files: dict[str, str]):
    import tempfile
    tmp = tempfile.TemporaryDirectory()
    root = pathlib.Path(tmp.name)
    for rel, text in files.items():
        (root / rel).parent.mkdir(parents=True, exist_ok=True)
        (root / rel).write_text(text, encoding="utf-8")
    return tmp, root


def self_test() -> list[str]:
    """Build fixtures and prove each detector fires. Returns the dead ones."""
    import contextlib
    import io
    import tempfile
    dead: list[str] = []
    for label, files, want in RESOLVER_CASES:
        tmp, root = _fixture(files)
        with tmp:
            got = {(e["from"], e["to"]) for e in build(root)["edges"]}
        if got != want:
            dead.append(f"resolver [{label}]: missing {sorted(want - got)}, invented {sorted(got - want)}")

    def gate(files: dict[str, str]) -> bool:
        tmp, root = _fixture(files)
        with tmp:
            repo = Repo(root)
            return worth_building(repo, build(root, repo))[0]
    ws = {"pnpm-workspace.yaml": "packages:\n  - 'packages/*'\n",
          "packages/a/package.json": '{"name": "@x/a"}', "packages/a/i.ts": "import '@x/b';\n",
          "packages/b/package.json": '{"name": "@x/b"}', "packages/b/i.ts": ""}
    if not gate(ws):
        dead.append("gate: a workspace with 2 modules and 1 edge was refused")
    if gate({**ws, "packages/a/i.ts": ""}):
        dead.append("gate: a workspace whose first build has no edge was built")
    if gate({k: v for k, v in ws.items() if not k.startswith("pnpm")}):
        dead.append("gate: a repo with no declared modules was built (file count is no threshold)")
    if gate({"pnpm-workspace.yaml": "packages:\n  - 'packages/a'\n", **{k: v for k, v in ws.items()
                                                                       if k != "pnpm-workspace.yaml"}}):
        dead.append("gate: a workspace declaring only 1 module was built")
    if not gate({"code-map.json": '{"modules": ["a", "b"]}', "a/x.py": "import b.y\n", "b/y.py": ""}):
        dead.append("gate: code-map.json naming 2 modules with 1 edge was refused")
    if not gate({"code-map.json": '{"forbid": [["a", "b"]]}', "a/x.py": ""}):
        dead.append("gate: a declared boundary policy was refused")
    if not gate({"Cargo.toml": '[workspace]\nmembers = ["crates/a", "crates/b"]\n',
                 "crates/a/Cargo.toml": '[package]\nname = "a"\n', "crates/a/src/lib.rs": "use b::X;\n",
                 "crates/b/Cargo.toml": '[package]\nname = "b"\n', "crates/b/src/lib.rs": ""}):
        dead.append("gate: a Cargo workspace with 2 members and 1 edge was refused")
    if not gate({"go.work": "use (\n\t./a\n\t./b\n)\n", "a/go.mod": "module ex.com/a\n",
                 "a/m.go": 'import "ex.com/b/pkg"\n', "b/go.mod": "module ex.com/b\n", "b/pkg/p.go": ""}):
        dead.append("gate: a go.work with 2 modules and 1 edge was refused")

    tmp, root = _fixture({"a/x.py": "X = 1\n", MAP_MD: "# damaged\nno table here\n"})
    with tmp:
        if check(root)[0] != 1:
            dead.append("--check: an unreadable map passed instead of failing closed")

    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)

        def w(rel: str, text: str) -> None:
            (root / rel).parent.mkdir(parents=True, exist_ok=True)
            (root / rel).write_text(text, encoding="utf-8")

        w("apps/web/package.json", '{"name": "@x/web"}')
        w("apps/web/src/index.ts", "import { ui } from '@x/ui';\nimport { h } from './helpers';\n")
        w("apps/web/src/helpers.ts", "export const h = 1;\n")
        w("packages/ui/package.json", '{"name": "@x/ui"}')
        w("packages/ui/src/index.ts", "import { t } from './tokens';\nexport const ui = t;\n")
        w("packages/ui/src/tokens.ts", "export const t = 1;\n")
        w("packages/core/package.json", '{"name": "@x/core"}')
        w("packages/core/src/index.ts", "export const core = 1;\n")
        w("packages/core/src/theme.ts", "import { t } from '../../ui/src/tokens';\n")
        w("src/billing/invoice.py", "from src.auth import session\nimport os\nfrom . import tax\n")
        w("src/billing/tax.py", "RATE = 1\n")
        w("src/auth/session.py", "import json\n")
        if check(root)[0] != 0:
            dead.append("--check: a repo with no map yet failed (the map is opt-in)")
        g = build(root)
        got = {(e["from"], e["to"]) for e in g["edges"]}
        want = {("apps/web", "packages/ui"), ("packages/core", "packages/ui"),
                ("src/billing", "src/auth")}
        if not want <= got:
            dead.append(f"resolver: expected edges {sorted(want - got)} missing")
        # Every package has an index.ts: a bare-file-name matcher links them all to each other.
        if got - want:
            dead.append(f"resolver: false edges {sorted(got - want)} (bare-name matching?)")
        write_outputs(root, g)
        if baseline(root) != got:
            dead.append("baseline: the committed map does not round-trip its own edges")
        w("packages/ui/src/bad.ts", "import { core } from '@x/core';\n")
        fresh = new_edges(root, Repo(root), baseline(root) or set())
        if ("packages/ui", "packages/core") not in fresh or check(root)[0] != 1:
            dead.append("--check: a new cross-module edge was not reported")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            check_file(root, "packages/ui/src/bad.ts", hook=True)
        if "packages/core" not in buf.getvalue():
            dead.append("--file: the hook path did not name the new edge")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            check_file(root, "packages/ui/src/bad.ts", hook=True)
        if buf.getvalue():
            dead.append("--file: a second edit of the same edge repeated the reminder")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            check_file(root, "apps/web/src/index.ts", hook=True)
        if buf.getvalue():
            dead.append("--file: an already-allowed edge was reported as new")
        (root / MAP_MD).unlink()
        w("code-map.json", '{"forbid": [["packages/ui", "packages/core"]]}')
        rc, lines = check(root)
        if rc != 1 or not any("FORBIDDEN" in x for x in lines):
            dead.append("--check: a forbidden edge was not reported")
        w("code-map.json", '{"forbid": [["packages/core", "packages/ui"]], "allow": []}')
        if check(root)[0] != 1:
            dead.append("--check: an edge outside an empty allow list was not reported")
    return dead


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--target", type=pathlib.Path, default=pathlib.Path("."))
    ap.add_argument("--check", action="store_true",
                    help="exit 1 if the code imports across a module line the map does not list")
    ap.add_argument("--file", help="report new edges introduced by this one file (never fails)")
    ap.add_argument("--hook", action="store_true", help="with --file: emit PostToolUse JSON")
    ap.add_argument("--force", action="store_true",
                    help="write the map even when the structural threshold is not met")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    root = args.target.resolve()

    if args.self_test:
        dead = self_test()
        for d in dead:
            print(f"code-graph self-test: DEAD - {d}")
        print("code-graph self-test: " + ("FAILED" if dead else "ok"))
        return 1 if dead else 0

    if args.file:
        try:
            return check_file(root, args.file, args.hook)
        except Exception:   # a hook helper must never fail the edit it reports on
            return 0

    if args.check:
        rc, lines = check(root)
        print("\n".join(lines))
        return rc

    repo = Repo(root)
    graph = build(root, repo)
    ok, why = worth_building(repo, graph)
    if not (ok or args.force):
        print(f"code-graph: no module boundaries to map here ({why}); nothing written. "
              "Declare modules in a workspace manifest or code-map.json, or pass --force.")
        return 0
    write_outputs(root, graph)
    print(f"code-graph: {len(graph['modules'])} modules, {len(graph['edges'])} edges "
          f"-> {MAP_MD} + {STATE_JSON}")
    if any((root / ".claude" / "disabled" / "hooks" / f"graph-stale.{x}").is_file()
           for x in ("sh", "ps1")):
        print("code-graph: the graph-stale hook is parked, so no edit is checked against this map "
              f"as it happens. Turn it on: {harness_py(root)} .claude/scripts/harness-toggle.py "
              "enable hook/graph-stale")
    return 0


# The interpreter this harness names. The scaffolder renders it into settings.json's allow list as
# `Bash(<py> .claude/scripts/:*)`, so a message here tells the agent the same command the rules
# do. With none, or several (a mixed-OS team, or a harness older than the rendering), the usual
# name on this platform: python on Windows, python3 elsewhere (macOS and Debian ship no `python`).
_SCRIPT_RULE = re.compile(r"^Bash\((?P<py>python(?:3(?:\.\d+)?)?|py -3(?:\.\d+)?) "
                          r"\.claude/scripts/:\*\)$")


def harness_py(root: pathlib.Path) -> str:
    try:
        allow = json.loads((root / ".claude" / "settings.json").read_text(encoding="utf-8"))
        allow = allow["permissions"]["allow"]
    except (OSError, ValueError, KeyError, TypeError):
        allow = []
    names = [m.group("py") for r in (allow if isinstance(allow, list) else [])
             if isinstance(r, str) for m in [_SCRIPT_RULE.match(r)] if m]
    if len(names) == 1:
        return names[0]
    return "python" if os.name == "nt" else "python3"


if __name__ == "__main__":
    # Output is UTF-8 whatever the console or pipe defaults to (cp1252, cp932), so a non-ASCII
    # path never ends the run, and a CLI error is one line and exit 2, never a traceback
    # (HARNESS_DEBUG=1 shows the traceback).
    for _stream in (sys.stdout, sys.stderr):
        if hasattr(_stream, "reconfigure"):
            _stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(130)
    except Exception as exc:
        import os as _os
        if _os.environ.get("HARNESS_DEBUG"):
            raise
        if isinstance(exc, UnicodeDecodeError):
            msg = (f"a file it read is not valid UTF-8 ({exc.reason} at byte {exc.start})"
                   " - save it as UTF-8")
        else:
            msg = f"{type(exc).__name__}: {exc}"
        print(f"{pathlib.Path(__file__).name}: error: {msg}", file=sys.stderr)
        sys.exit(2)
