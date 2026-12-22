#!/usr/bin/env python3
"""Generate the Agent Plugins tree so the skills install in Cursor, Codex and the rest.

Claude Code loads these skills through `.claude-plugin/marketplace.json`, whose entries point
straight at `harness-bootstrap/` and `spec-builder/` (each auto-loads as a single-skill plugin
because its SKILL.md sits at the directory root). No other client works that way.

The portable answer is Agent Plugins 1.1.0 (agent-plugins.org), the vendor-neutral packaging
standard whose steering committee is Amazon, Cursor, Microsoft, OpenAI and Vercel, and which
ChatGPT, Codex, Cursor, GitHub Copilot, Kiro and VS Code read. Its rules that shape this script:

  - the manifest is `plugin.json` at the PLUGIN ROOT, and its schema is CLOSED: only $schema,
    name, version, description, author, homepage, repository, license, keywords, extensions;
  - skills are discovered at the fixed path `skills/`, one per immediate child directory that
    contains a regular `SKILL.md`, and clients MUST NOT search deeper;
  - every path a client resolves MUST stay inside the plugin root, so a symlink pointing back
    at `../../harness-bootstrap` is not an option: the content has to be really there.

TWO TREES, BECAUSE TWO CLIENTS FIGHT OVER ONE FILENAME
------------------------------------------------------
The plan was one directory per skill: Claude reads `.claude-plugin/`, Codex reads
`.codex-plugin/`, Agent Plugins clients read the root `plugin.json`, and all of them share one
`skills/`. Testing against the real CLIs killed it. Codex validates the root `plugin.json` when
one is present and rejects `$schema` outright ("missing or invalid plugin.json"), while Agent
Plugins REQUIRES `$schema`. Codex tolerates every other Agent Plugins field - author, homepage,
repository, license, keywords - so this is that one key, not a general strictness.

Dropping `$schema` would satisfy both clients today (verified: Cursor loads the plugin with and
without it), but it ships a manifest the standard calls non-conformant, betting that no stricter
client ever appears. So each skill gets two roots instead:

    plugins/<skill>/            root plugin.json WITH $schema, for Cursor and every other
                                Agent Plugins client
    plugins/codex/<skill>/      .codex-plugin/plugin.json only, no root manifest to trip over

Pointing Codex at a `skills` path outside its plugin root was tried first and does not work:
Codex copies only the plugin root into `~/.codex/plugins/cache/`, so the skill simply is not
there after install. The content has to be inside each root, which is why there are two copies.

Cursor also defines a native `.cursor-plugin/` manifest; it is deliberately NOT written, because
Cursor loads the Agent Plugins root manifest (verified) and a second manifest for the same
client is one more thing that can disagree with the first.

WHY GENERATED AND GATED, NOT HAND-MAINTAINED
--------------------------------------------
The skills stay the single source of truth; this copies them. `--check` re-runs the generation
into a temp directory and fails when the committed tree differs, so an edit to a skill that is
not mirrored is a red build rather than a plugin that silently ships last month's instructions.
That is the same contract `build_wiki.py` has for the wiki.

The copies are byte-identical, so git stores one blob for both paths and the repository grows by
tree entries rather than by content.

CLAUDE CODE GETS A MANIFEST TOO, IN PLACE
-----------------------------------------
Claude Code installs straight from the skill folder, so its manifest is written there:
`<skill>/.claude-plugin/plugin.json`. Claude Code itself does not need one - a folder with a
SKILL.md at its root loads as a single-skill plugin - but the Claude plugin directory refuses a
submission without it, and with it `/plugin update` is driven by the manifest's version instead
of only the marketplace entry's. Verified with `claude plugin details`: the root SKILL.md and all
eight commands still load once the manifest is present. It is written here, from the same version
and blurb as every other manifest, so it cannot drift; `.claude-plugin/` is not copied into the
Codex and Agent Plugins trees, which have manifests of their own.

TWO MORE KINDS OF GENERATED FILE LIVE INSIDE THE SKILLS
-------------------------------------------------------
Some files had to exist twice, kept equal by hand, and drifted. They now have one source each and
are written here, so a hand edit of the copy turns `--check` red like an edit of the plugin tree:

  - `harness-bootstrap/commands/*.md`, the plugin flavour of the slash commands, is rendered from
    `harness-bootstrap/assets/claude/commands/*.md`. Those carry both flavours: a
    `{{#IF_PLUGIN}}` block is what the plugin says, a `{{^IF_PLUGIN}}` block is what a scaffolded
    repo says. The scaffolder never sets `plugin`, so a scaffolded command is unchanged; this
    script sets only `plugin`, fills `{{PY}}` with `python` and prefixes the slash commands.
  - `<skill>/scripts/scaffold_engine.py` is `shared/scaffold_engine.py` with a banner. Both
    scaffolders import it from their own folder, so each skill stays self-contained when
    installed alone.

`plugins/**` and these files are marked `linguist-generated` in `.gitattributes`, and
`plugins/README.md` says at the top of the tree that it is generated.

    python scripts/build_plugins.py            # write the tree
    python scripts/build_plugins.py --check    # verify it matches the skills (CI)
"""
from __future__ import annotations

import filecmp
import json
import pathlib
import re
import shutil
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "plugins"
sys.path.insert(0, str(ROOT / "shared"))
import scaffold_engine as engine  # noqa: E402  (the template syntax, so the commands render as the scaffolder would)
SPEC = "https://agent-plugins.org/schemas/1.1.0/plugin.schema.json"

# The skills this repo ships. Each becomes one plugin, matching how the Claude marketplace
# lists them, so a user can install either on its own.
SKILLS = ("harness-bootstrap", "spec-builder")

# Agent Plugins closes its manifest schema. Writing a field outside this set produces a manifest
# clients must report and ignore, so the set is asserted rather than trusted.
ALLOWED = {"$schema", "name", "version", "description", "author", "homepage", "repository",
           "license", "keywords", "extensions"}
NAME_RE = re.compile(r"^(?!.*(?:--|\.\.))[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?$")

# Files that belong to the developing repo, not to an installed skill.
SKIP_NAMES = {"CHANGELOG.md", "__pycache__", ".gitignore", ".claude-plugin"}
SKIP_SUFFIX = {".pyc"}

REPO_URL = "https://github.com/nguyenhx2/agent-harness-bootstrap"
# SPDX id for the licence in LICENSE.md. Written into every plugin manifest, because a
# manifest that misstates the licence is the copy a user actually installs.
LICENSE_ID = "AGPL-3.0-only"

# Codex's plugin browser shows a short line beside the name; the full blurb is too long for it.
SHORT = {
    "harness-bootstrap": "Build the agent harness this repo actually needs",
    "spec-builder": "Turn any input into one requirements contract",
}
# Codex plugin roots live under this subdirectory, away from the Agent Plugins roots, because
# Codex rejects a root plugin.json carrying $schema and the standard requires that key.
CODEX_DIR = "codex"


def repo_version() -> str:
    """The release version, from the same place validate_release.py reads it."""
    text = (ROOT / "harness-bootstrap" / "SKILL.md").read_text(encoding="utf-8")
    m = re.search(r"^version:\s*(\d+\.\d+\.\d+)\s*$", text, re.M)
    if not m:
        sys.exit("harness-bootstrap/SKILL.md has no version in its frontmatter")
    return m.group(1)


def blurb(skill: str) -> str:
    """The human-facing description, taken from the Claude marketplace entry.

    A SKILL.md description is a long trigger carpet written for a MODEL: the harness-bootstrap
    one runs past 400 characters before its first full stop, which is unreadable in a plugin
    browser. `.claude-plugin/marketplace.json` already carries a curated one-line blurb per
    skill, so every marketplace quotes that single reviewed sentence instead of inventing a
    second wording that can drift from it.
    """
    entries = json.loads((ROOT / ".claude-plugin" / "marketplace.json")
                         .read_text(encoding="utf-8"))["plugins"]
    for e in entries:
        if e.get("name") == skill:
            return e["description"]
    sys.exit(f".claude-plugin/marketplace.json has no entry for {skill}, so its plugin "
             "description has no source")


def claude_marketplace_version() -> str:
    entries = json.loads((ROOT / ".claude-plugin" / "marketplace.json")
                         .read_text(encoding="utf-8"))["plugins"]
    versions = {e.get("version") for e in entries}
    if len(versions) != 1:
        sys.exit(f".claude-plugin/marketplace.json entries disagree on version: {versions}")
    return versions.pop()


def manifest(skill: str, version: str) -> dict:
    body = {
        "$schema": SPEC,
        "name": skill,
        "version": version,
        "description": blurb(skill),
        "author": {"name": "nguyenhx2", "url": "https://github.com/nguyenhx2"},
        "homepage": REPO_URL,
        "repository": REPO_URL,
        "license": LICENSE_ID,
        "keywords": ["agent", "harness", "skills", "guardrails",
                     "specifications" if skill == "spec-builder" else "scaffolding"],
    }
    bad = set(body) - ALLOWED
    if bad:
        sys.exit(f"manifest for {skill} carries fields outside the closed schema: {sorted(bad)}")
    if not NAME_RE.match(body["name"]):
        sys.exit(f"plugin name {body['name']!r} does not match the spec's name pattern")
    return body


def codex_manifest(skill: str, version: str) -> dict:
    """Codex reads `.codex-plugin/plugin.json`. Shape copied from Codex's own bundled plugins.

    `skills` is an explicit path rather than the Agent Plugins fixed location, and `interface`
    carries what the plugin browser shows. Both were added after the real client refused an
    install without them.
    """
    return {
        "name": skill,
        "version": version,
        "description": blurb(skill),
        "author": {"name": "nguyenhx2"},
        "homepage": REPO_URL,
        "repository": REPO_URL,
        "license": LICENSE_ID,
        "skills": "./skills/",
        "interface": {
            "displayName": skill,
            "shortDescription": SHORT[skill],
            "developerName": "nguyenhx2",
            "category": "Engineering",
        },
    }


def claude_manifest(skill: str, version: str) -> dict:
    """Claude Code reads `.claude-plugin/plugin.json`. The plugin directory wants name,
    description, author and version, and a version raised with every release."""
    return {
        "name": skill,
        "version": version,
        "description": blurb(skill),
        "author": {"name": "nguyenhx2", "url": "https://github.com/nguyenhx2"},
        "homepage": REPO_URL,
        "repository": REPO_URL,
        "license": LICENSE_ID,
        "keywords": ["agent", "harness", "skills", "guardrails",
                     "specifications" if skill == "spec-builder" else "scaffolding"],
    }


# The slash commands the plugin ships. The plugin flavour of each is rendered from the template of
# the same name under assets/claude/commands/, so the two can no longer disagree.
PLUGIN_COMMANDS = ("agent-permissions", "board-audit", "code-graph", "docs-graph",
                   "harness-toggle", "harness-tune", "harness-update", "skill-wire")
COMMAND_SRC = pathlib.PurePosixPath("assets/claude/commands")
COMMAND_OUT = pathlib.PurePosixPath("commands")
ENGINE_SRC = ROOT / "shared" / "scaffold_engine.py"
ENGINE_BANNER = (
    "# GENERATED by scripts/build_plugins.py from shared/scaffold_engine.py - do not edit this copy.\n"
    "# A hand edit turns `python scripts/build_plugins.py --check` red; change the source and rebuild.\n"
)
# A plugin command names its siblings with the plugin prefix. Not preceded by a word character, a
# slash, a dot, a colon or a hyphen (so `.claude/commands/board-audit.md` is left alone), and not
# followed by a name character.
_PREFIX_RE = re.compile(r"(?<![\w/.:-])/(%s)(?![\w-])" % "|".join(PLUGIN_COMMANDS))


def render_plugin_command(text: str, name: str) -> str:
    """The plugin flavour of one command template: `plugin` set, nothing else, `{{PY}}` = python."""
    text = engine.resolve_blocks(text.replace("\r\n", "\n"), {"plugin"})
    text, missing = engine.substitute(text, {"PY": "python"}, name)
    if missing or "{{" in text:
        sys.exit(f"{COMMAND_SRC}/{name}.md still has template syntax after the plugin render "
                 f"({sorted(missing) or 'an unclosed block'}); the plugin flavour must be complete")
    return _PREFIX_RE.sub(r"/harness-bootstrap:\1", text)


def generated_files() -> dict[str, dict[str, bytes]]:
    """skill -> {path inside the skill: bytes}, every file this script owns inside a skill."""
    out: dict[str, dict[str, bytes]] = {skill: {} for skill in SKILLS}
    for name in PLUGIN_COMMANDS:
        src = ROOT / "harness-bootstrap" / COMMAND_SRC / f"{name}.md"
        if not src.is_file():
            sys.exit(f"{src.relative_to(ROOT)} is missing: it is the source of the plugin command")
        rendered = render_plugin_command(src.read_text(encoding="utf-8"), name)
        out["harness-bootstrap"][f"{COMMAND_OUT}/{name}.md"] = rendered.encode("utf-8")
    body = ENGINE_SRC.read_bytes().decode("utf-8").replace("\r\n", "\n")
    for skill in SKILLS:
        out[skill]["scripts/scaffold_engine.py"] = (ENGINE_BANNER + body).encode("utf-8")
    return out


def stray_generated(skill: str, files: dict[str, bytes]) -> list[str]:
    """Files in a generated folder that no source produces (a command whose template was removed)."""
    folder = ROOT / skill / COMMAND_OUT
    if not folder.is_dir() or skill != "harness-bootstrap":
        return []
    return [f"{skill}/{COMMAND_OUT}/{p.name} has no template under {COMMAND_SRC}/ - delete it"
            for p in sorted(folder.glob("*")) if f"{COMMAND_OUT}/{p.name}" not in files]


PLUGINS_README = """# plugins/ is generated

Nothing in this tree is written by hand. `python scripts/build_plugins.py` copies the two skills
(`harness-bootstrap/`, `spec-builder/`) here, once per client layout, and
`python scripts/build_plugins.py --check` fails CI when a file differs from what the skills imply.

Edit the skill, then rebuild. A change made here is overwritten by the next build and is reported
as drift before that.

- `harness-bootstrap/`, `spec-builder/` - Agent Plugins layout (Cursor and the other clients that
  read the root `plugin.json`).
- `codex/` - Codex layout, which cannot carry the root `plugin.json`.
"""


def write_json(path: pathlib.Path, body: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(body, indent=2) + "\n", encoding="utf-8", newline="\n")


def copy_skill(skill: str, dest: pathlib.Path, overlay: dict[str, bytes] | None = None) -> int:
    """Copy the skill verbatim. Byte-identical, so git stores one blob for both paths.

    `overlay` is the generated files of the skill (see generated_files): they win over what is on
    disk, so the plugin tree is built from the SOURCES even when the in-tree copy is stale. That
    keeps a stale generated file reported once, as itself, and not a second time as plugin drift.
    """
    src = ROOT / skill
    overlay = dict(overlay or {})
    n = 0
    for p in sorted(src.rglob("*")):
        if not p.is_file():
            continue
        rel = p.relative_to(src)
        if set(rel.parts) & SKIP_NAMES or p.suffix in SKIP_SUFFIX:
            continue
        out = dest / rel
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(overlay.pop(rel.as_posix(), None) or p.read_bytes())
        n += 1
    for rel, data in sorted(overlay.items()):
        out = dest / rel
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(data)
        n += 1
    return n


def marketplace(version: str) -> dict:
    """The Codex marketplace, at the path Codex looks for it.

    `codex plugin marketplace add nguyenhx2/agent-harness-bootstrap` reads
    $REPO_ROOT/.agents/plugins/marketplace.json, so it lives there rather than beside the
    plugins it lists.
    """
    return {
        "name": "agent-harness-bootstrap",
        "interface": {"displayName": "Agent Harness Bootstrap"},
        "plugins": [
            {
                "name": skill,
                # `./plugins/<name>`, not `../../plugins/<name>`: the path is resolved from the
                # REPOSITORY root, not from the directory holding marketplace.json. Codex's own
                # bundled marketplace sits at .agents/plugins/marketplace.json and points at
                # ./plugins/browser, which is the shape copied here.
                "source": {"source": "local", "path": f"./plugins/{CODEX_DIR}/{skill}"},
                # `installation` is a closed enum: NOT_AVAILABLE, AVAILABLE or
                # INSTALLED_BY_DEFAULT. A plausible-looking "user" is rejected outright, which
                # is how the first version of this file failed against the real client.
                #
                # `authentication` is OMITTED on purpose. Its enum is ON_INSTALL or ON_USE, with
                # no value meaning "none", and these plugins authenticate nothing. Omitting is
                # the only honest option; claiming ON_INSTALL would describe a prompt that never
                # happens. Codex accepts the entry without the key.
                "policy": {"installation": "AVAILABLE"},
                "category": "Engineering",
            }
            for skill in SKILLS
        ],
    }


def build(out: pathlib.Path, agents_dir: pathlib.Path,
          claude_root: pathlib.Path = ROOT) -> list[str]:
    version = repo_version()
    mkt_v = claude_marketplace_version()
    if mkt_v != version:
        sys.exit(f".claude-plugin/marketplace.json says {mkt_v} but the skills say {version} - "
                 "every marketplace has to name one version, or a user installs a build the "
                 "release never made")
    lines = []
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    (out / "README.md").write_bytes(PLUGINS_README.encode("utf-8"))
    gen = generated_files()
    for skill in SKILLS:
        root = out / skill
        write_json(root / "plugin.json", manifest(skill, version))
        n = copy_skill(skill, root / "skills" / skill, gen[skill])
        lines.append(f"  ok    plugins/{skill}: Agent Plugins manifest + {n} skill file(s)")

        codex_root = out / CODEX_DIR / skill
        write_json(codex_root / ".codex-plugin" / "plugin.json", codex_manifest(skill, version))
        copy_skill(skill, codex_root / "skills" / skill, gen[skill])
        lines.append(f"  ok    plugins/{CODEX_DIR}/{skill}: Codex manifest + {n} skill file(s)")

        write_json(claude_root / skill / ".claude-plugin" / "plugin.json",
                   claude_manifest(skill, version))
        lines.append(f"  ok    {skill}/.claude-plugin/plugin.json: Claude manifest, v{version}")
    write_json(agents_dir / "marketplace.json", marketplace(version))
    # --check builds into a temp directory, which is not under ROOT, so the label is fixed
    # rather than derived: relative_to() would raise there and take the check down with it.
    lines.append(f"  ok    .agents/plugins/marketplace.json: {len(SKILLS)} plugin(s), v{version}")
    return lines


def same_content(a: pathlib.Path, b: pathlib.Path) -> bool:
    """True when two files carry the same CONTENT, whatever git did to their newlines.

    A byte comparison was wrong here, and wrong in the worst way: it only showed on Windows.
    `.gitattributes` checks `*.md` and `*.json` out NATIVE, so after a commit and a branch
    switch git rewrites the committed plugin copies with CRLF, while the source files, untouched
    in the working tree, stay LF on disk. The two are one blob in the object database and CI on
    Linux sees LF on both sides - so this check stayed green there and went red on a
    contributor's machine, which is the exact shape of a gate nobody can trust.

    Binary files are still compared byte for byte: a decode failure means "not text", and a font
    or an image that differs by one byte differs.
    """
    ba, bb = a.read_bytes(), b.read_bytes()
    if ba == bb:
        return True
    try:
        return (ba.decode("utf-8").replace("\r\n", "\n")
                == bb.decode("utf-8").replace("\r\n", "\n"))
    except UnicodeDecodeError:
        return False


def differences(a: pathlib.Path, b: pathlib.Path) -> list[str]:
    """Every path that differs between two trees, by content and not by timestamp.

    Content is compared here, file by file, and NOT through `filecmp.cmpfiles`. Even with
    `shallow=False` that function answers from a module-level cache keyed by each file's size and
    mtime. Comparing one pair of paths twice in a process - which `self_test` does by design,
    once identical and once after an edit - lets a same-size edit inside a single filesystem
    timestamp tick come back as "identical" from the cache: measured at 52 of 200 trials on
    Windows. The real tree comparison sees each pair once and was not affected, but the
    self-test was, so `--check` died with a spurious DEAD CHECK about a quarter of the time.
    A gate that fails at random gets ignored, so the cache is out of the path entirely.
    """
    out: list[str] = []

    def walk(d: filecmp.dircmp, prefix: str) -> None:
        for n in sorted(d.left_only):
            out.append(f"only in the committed tree: {prefix}{n}")
        for n in sorted(d.right_only):
            out.append(f"missing from the committed tree: {prefix}{n}")
        # `common_funny` is a name that is a file on one side and a directory on the other,
        # or unreadable - never silently common ground.
        for n in sorted(d.common_funny):
            out.append(f"differs in kind: {prefix}{n}")
        for n in sorted(d.common_files):
            if not same_content(pathlib.Path(d.left) / n, pathlib.Path(d.right) / n):
                out.append(f"differs: {prefix}{n}")
        for name, sub in sorted(d.subdirs.items()):
            walk(sub, f"{prefix}{name}/")

    walk(filecmp.dircmp(a, b), "")
    return out


def generated_drift(gen: dict[str, dict[str, bytes]], base: pathlib.Path) -> list[str]:
    """Every generated file under `base/<skill>/` that is missing or differs from its source."""
    out: list[str] = []
    for skill, files in sorted(gen.items()):
        for rel, want in sorted(files.items()):
            have = base / skill / rel
            if not have.is_file():
                out.append(f"{skill}/{rel} is missing (generated file)")
            elif not same_content_bytes(have.read_bytes(), want):
                out.append(f"{skill}/{rel} differs from its source - it is generated, do not "
                           "edit it by hand")
    return out


def same_content_bytes(ba: bytes, bb: bytes) -> bool:
    """`same_content` for bytes already in memory: equal, or equal once CRLF is read as LF."""
    if ba == bb:
        return True
    try:
        return (ba.decode("utf-8").replace("\r\n", "\n")
                == bb.decode("utf-8").replace("\r\n", "\n"))
    except UnicodeDecodeError:
        return False


def self_test() -> list[str]:
    """Prove the drift detector fires, on synthetic trees, before it judges the real one.

    A tree comparison that quietly returns nothing is indistinguishable from a clean build, and
    that is the exact failure mode this repository keeps finding in its own checks.
    """
    dead = []
    with tempfile.TemporaryDirectory() as td:
        a, b = pathlib.Path(td) / "a", pathlib.Path(td) / "b"
        for d in (a, b):
            (d / "skills" / "x").mkdir(parents=True)
            (d / "skills" / "x" / "SKILL.md").write_text("same\n", encoding="utf-8", newline="\n")
        if differences(a, b):
            dead.append("identical trees are reported as different")
        (b / "skills" / "x" / "SKILL.md").write_text("edit\n", encoding="utf-8", newline="\n")
        if not differences(a, b):
            dead.append("an edited file is not reported")
        (b / "skills" / "x" / "SKILL.md").write_text("same\n", encoding="utf-8", newline="\n")
        (b / "extra.md").write_text("x\n", encoding="utf-8", newline="\n")
        if not differences(a, b):
            dead.append("an added file is not reported")
        (b / "extra.md").unlink()
        # The newline tolerance is itself a branch that can rot into "nothing is ever
        # different", so both halves are tested: it must swallow a CRLF-only change and it
        # must NOT swallow a real edit that happens to arrive with CRLF.
        (b / "skills" / "x" / "SKILL.md").write_bytes(b"same\r\n")
        if differences(a, b):
            dead.append("a CRLF-only difference is reported as drift")
        (b / "skills" / "x" / "SKILL.md").write_bytes(b"same but edited\r\n")
        if not differences(a, b):
            dead.append("an edit is hidden when the newlines also differ")
    # The generated-file detector (a hand-edited twin must read as drift) and the plugin render.
    with tempfile.TemporaryDirectory() as td:
        base = pathlib.Path(td)
        gen = {"s": {"commands/x.md": b"generated\n"}}
        (base / "s" / "commands").mkdir(parents=True)
        (base / "s" / "commands" / "x.md").write_bytes(b"generated\n")
        if generated_drift(gen, base):
            dead.append("an untouched generated file is reported as drift")
        (base / "s" / "commands" / "x.md").write_bytes(b"hand edited\n")
        if not generated_drift(gen, base):
            dead.append("a hand-edited generated file is not reported")
        (base / "s" / "commands" / "x.md").unlink()
        if not generated_drift(gen, base):
            dead.append("a missing generated file is not reported")
    probe = ("a{{#IF_PLUGIN}}P{{/IF_PLUGIN}}{{^IF_PLUGIN}}S{{/IF_PLUGIN}} {{PY}} "
             "`/board-audit` .claude/commands/board-audit.md\n")
    got = render_plugin_command(probe, "probe")
    if got != "aP python `/harness-bootstrap:board-audit` .claude/commands/board-audit.md\n":
        dead.append(f"the plugin render of a command is wrong: {got!r}")
    return dead


def main() -> int:
    check = "--check" in sys.argv[1:]

    dead = self_test()
    if dead:
        print("  DEAD CHECK - the drift detector cannot report drift:")
        for d in dead:
            print(f"    {d}")
        return 1

    gen = generated_files()
    if not check:
        for skill, files in gen.items():
            for rel, data in files.items():
                dest = ROOT / skill / rel
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(data)
            print(f"  ok    {skill}: {len(files)} generated file(s) written")
        for line in build(OUT, ROOT / ".agents" / "plugins"):
            print(line)
        print("  wrote the plugin tree. Commit it: it is what Cursor and Codex install.")
        return 0

    with tempfile.TemporaryDirectory() as td:
        tmp = pathlib.Path(td)
        build(tmp / "plugins", tmp / ".agents" / "plugins", tmp / "claude")
        problems = generated_drift(gen, ROOT)
        for skill, files in gen.items():
            problems += stray_generated(skill, files)
        if not OUT.is_dir():
            problems.append("plugins/ does not exist - run scripts/build_plugins.py")
        else:
            problems += differences(OUT, tmp / "plugins")
        mk = ROOT / ".agents" / "plugins" / "marketplace.json"
        want = (tmp / ".agents" / "plugins" / "marketplace.json")
        if not mk.is_file():
            problems.append(".agents/plugins/marketplace.json is missing")
        elif not same_content(mk, want):
            problems.append(".agents/plugins/marketplace.json differs from what the skills imply")
        for skill in SKILLS:
            have = ROOT / skill / ".claude-plugin" / "plugin.json"
            if not have.is_file():
                problems.append(f"{skill}/.claude-plugin/plugin.json is missing")
            elif not same_content(have, tmp / "claude" / skill / ".claude-plugin" / "plugin.json"):
                problems.append(f"{skill}/.claude-plugin/plugin.json differs from what the "
                                "skills imply")

    if problems:
        print("  FAIL  the committed plugin tree does not match the skills:")
        for p in problems[:20]:
            print(f"    {p}")
        if len(problems) > 20:
            print(f"    ... and {len(problems) - 20} more")
        print("\n  Run `python scripts/build_plugins.py` and commit the result. The skills are")
        print("  the source of truth; this tree is the copy Cursor and Codex actually install.")
        return 1

    n = sum(1 for p in OUT.rglob("*") if p.is_file())
    print(f"  ok    the committed plugin tree matches the skills ({n} files, "
          f"{len(SKILLS)} plugins)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
