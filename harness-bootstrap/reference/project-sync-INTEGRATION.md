# GitHub Projects sync (#83) - edits to existing files

For whoever merges the work of #83. The implementation was limited to new files, so every change to
an existing file is listed here instead, as an exact find and replace: each "Find" block occurs
exactly once in the file as of the `release/v1.24.0` merge base (`3012132`), and the result was
checked by applying all of them to a copy of that tree. Other work in flight edits the same files,
so a block may have moved; the replacement is what matters.

Delete this file once the edits have landed: it describes a state, not a reference.

## What was verified with every edit applied

On a copy of the tree with all of the edits below plus the new files of #83:

| Check | Result |
|---|---|
| `scripts/check_gh_sync_absent.py --baseline-assets <assets at 3012132>` (8 off harnesses, 2 on, 1 round trip, byte-identity of the three gated commands with sync off) | clean; its self-test fires on every mutant |
| `scripts/check_integration.py --quick` | clean (before the harness-tune rows were reworded it caught `cite-missing`: the ungated rows must not name `.claude/scripts/gh-sync.py`) |
| `scripts/check_numbers.py` | flag set matches (needs the SKILL.md flag-list edit); the command count is the coordinator's - see below |
| `harness-bootstrap/assets/scripts/task.py --self-test` | ok, with the `retitle` case |
| `harness-bootstrap/assets/scripts/gh-sync.py --self-test` | ok (it reports DEAD without the `retitle` edit: GitHub title edits could not be pulled) |
| scaffold with `gh_sync` and no `pr_cli`; `gh_sync_ci` without `gh_sync`; `gh_sync` with `GIT_PLATFORM` GitLab | each refused, exit 1, nothing written |

Mutations, each seen to fail the off-state gate and then put back: a sync string appended to
`rules/task-tracking.md` (3 findings: one-file, always-loaded off, always-loaded on); `when` dropped
from the `gh-sync.py` manifest entry (55 findings, the script's own strings in an off harness);
`--prune` neutered so it deletes nothing (3 round-trip findings).

## The edits

### `harness-bootstrap/assets/manifest.json`

**Edit 1.** Register the sync script; it exists only with `gh_sync`.

Find (exactly once):

```
    {
      "src": "scripts/task.py",
      "dest": ".claude/scripts/task.py",
      "subst": false
    },
```

Replace with:

```
    {
      "src": "scripts/task.py",
      "dest": ".claude/scripts/task.py",
      "subst": false
    },
    {
      "src": "scripts/gh-sync.py",
      "dest": ".claude/scripts/gh-sync.py",
      "subst": false,
      "when": [
        "gh_sync"
      ]
    },
```

**Edit 2.** Register the command (with `gh_sync`) and the CI workflow (with `gh_sync` and `gh_sync_ci`). The workflow is templated: it needs `{{DEFAULT_BRANCH}}` and `{{GH_SYNC_REPO}}`.

Find (exactly once):

```
    {
      "src": "claude/commands/board-audit.md",
      "dest": ".claude/commands/board-audit.md"
    },
```

Replace with:

```
    {
      "src": "claude/commands/board-audit.md",
      "dest": ".claude/commands/board-audit.md"
    },
    {
      "src": "claude/commands/board-sync.md",
      "dest": ".claude/commands/board-sync.md",
      "when": [
        "gh_sync"
      ]
    },
    {
      "src": "ci/github/board-sync.yml.tmpl",
      "dest": ".github/workflows/board-sync.yml",
      "when": [
        "gh_sync",
        "gh_sync_ci"
      ]
    },
```

**Edit 3.** The `_comment` flag list.

Find (exactly once):

```
hooks_strict, pr_cli, target_cursor, target_codex, and exactly one of windows|posix.
```

Replace with:

```
hooks_strict, pr_cli, gh_sync (needs pr_cli), gh_sync_ci (needs gh_sync), target_cursor, target_codex, and exactly one of windows|posix.
```

### `harness-bootstrap/scripts/scaffold.py`

**Edit 4.** Usage line for `--prune`.

Find (exactly once):

```
    python scaffold.py --target <repo> --recover     # undo a run that was interrupted
```

Replace with:

```
    python scaffold.py --target <repo> --recover     # undo a run that was interrupted
    python scaffold.py --target <repo> --vars vars.json --prune gh_sync,gh_sync_ci
        # turn flags off in an existing harness (the flags already removed from vars.json)
```

**Edit 5.** The two flags.

Find (exactly once):

```
    "target_codex", "purpose_code", "purpose_research", "purpose_strategy", "purpose_docs",
    "merge_gate",
}
```

Replace with:

```
    "target_codex", "purpose_code", "purpose_research", "purpose_strategy", "purpose_docs",
    "merge_gate", "gh_sync", "gh_sync_ci",
}
```

**Edit 6.** Flag validation (spec 11.1).

Find (exactly once):

```
                            "'purpose_code'. Add 'purpose_code' for a mixed repo, or drop them.")
    return problems
```

Replace with:

```
                            "'purpose_code'. Add 'purpose_code' for a mixed repo, or drop them.")
    if "gh_sync" in flags and "pr_cli" not in flags:
        problems.append("'gh_sync' requires 'pr_cli': GitHub Projects sync is offered only on "
                        "GitHub with gh installed and authenticated.")
    if "gh_sync_ci" in flags and "gh_sync" not in flags:
        problems.append("'gh_sync_ci' requires 'gh_sync'.")
    return problems
```

**Edit 7.** `--prune` (spec 11.2): what turning a flag off removes. Placed before `main()`.

Find (exactly once):

```
def main() -> int:
    ap = argparse.ArgumentParser(description="Scaffold an agent harness into a repo.")
```

Replace with:

```
def render_payload(entry: dict, assets: Path, flags: set[str], variables: dict) -> bytes:
    """-> the bytes the scaffolder writes for `entry` under `flags` (the plan loop's rendering)."""
    src = assets / entry["src"]
    if not entry.get("subst", True):
        return verbatim_payload(src)
    body = resolve_blocks(src.read_text(encoding="utf-8"), flags)
    body, _ = substitute(body, variables, entry["src"])
    if entry["dest"].replace("\\", "/") == ".claude/settings.json":
        body = drop_unset_commands(body)
    return body.encode("utf-8")


def prune(args: argparse.Namespace, assets: Path, manifest: list[dict], variables: dict,
          raw_flags: set[str], target: Path) -> int:
    """Turn flags off in an existing harness: `--prune gh_sync,gh_sync_ci`, run after the flags
    were removed from vars.json. A file only those flags installed is deleted when it is exactly
    what the scaffolder wrote; a file whose gated blocks change is re-rendered when it is exactly
    what the scaffolder wrote. Anything edited since is reported as CONFLICT and left alone.
    Honours --dry-run and --only."""
    listed = {f.strip().lower() for f in args.prune.split(",") if f.strip()}
    unknown = sorted(listed - KNOWN_FLAGS)
    if unknown:
        print(f"FAIL: --prune names unknown flag(s): {', '.join(unknown)}", file=sys.stderr)
        return 1
    still = sorted(listed & raw_flags)
    if still:
        print(f"FAIL: {', '.join(still)} still set in vars.json; remove the flag(s) first, then "
              "prune what they installed.", file=sys.stderr)
        return 1
    on, off = effective_flags(raw_flags | listed), effective_flags(raw_flags)
    removed: list[str] = []
    updated: list[str] = []
    conflicts: list[str] = []
    for entry in manifest:
        if args.only and not entry["src"].startswith(args.only):
            continue
        if not wanted(entry, on):
            continue
        dest_rel, missing = substitute(entry["dest"], variables, entry["src"])
        dest = target / dest_rel
        if missing or not within(dest, target) or not dest.is_file():
            continue
        existing = dest.read_bytes()
        before = render_payload(entry, assets, on, variables)
        if not wanted(entry, off):
            if same_content(existing, before):
                removed.append(dest_rel)
                if not args.dry_run:
                    dest.unlink()
            else:
                conflicts.append(dest_rel)
            continue
        after = render_payload(entry, assets, off, variables)
        if same_content(before, after) or same_content(existing, after):
            continue
        if same_content(existing, before):
            updated.append(dest_rel)
            if not args.dry_run:
                fd, tmp = tempfile.mkstemp(dir=dest.parent, prefix=".prune-", suffix=".tmp")
                with os.fdopen(fd, "wb") as f:
                    f.write(after)
                os.chmod(tmp, stat.S_IMODE(dest.stat().st_mode))
                os.replace(tmp, dest)
        else:
            conflicts.append(dest_rel)
    verb = "would be " if args.dry_run else ""
    for label, items in (("REMOVED", removed), ("UPDATED", updated), ("CONFLICT", conflicts)):
        for rel in items:
            print(f"  {label:<8} {rel}")
    print(f"prune {', '.join(sorted(listed))}: {len(removed)} {verb}removed, {len(updated)} "
          f"{verb}re-rendered, {len(conflicts)} conflict(s) left for you"
          + (" - each differs from what the scaffolder wrote" if conflicts else ""))
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Scaffold an agent harness into a repo.")
```

**Edit 8.** The `--prune` option.

Find (exactly once):

```
    ap.add_argument("--recover", action="store_true",
                    help="undo a run that was interrupted part-way, then exit")
```

Replace with:

```
    ap.add_argument("--recover", action="store_true",
                    help="undo a run that was interrupted part-way, then exit")
    ap.add_argument("--prune", default=None, metavar="FLAG[,FLAG]",
                    help="remove what these flags installed (already removed from vars.json)")
```

**Edit 9.** Dispatch `--prune` once flags, vars and the manifest are loaded; refuse `gh_sync` off GitHub.

Find (exactly once):

```
    target = args.target.resolve()

    # harness-toggle.py quarantines items
```

Replace with:

```
    target = args.target.resolve()
    if "gh_sync" in flags and variables.get("GIT_PLATFORM", "GitHub") != "GitHub":
        print(f"FAIL: 'gh_sync' mirrors the board to GitHub Projects, but GIT_PLATFORM is "
              f"{variables.get('GIT_PLATFORM')!r}.", file=sys.stderr)
        return 1
    if args.prune:
        return prune(args, assets, manifest, variables, raw_flags, target)

    # harness-toggle.py quarantines items
```

### `harness-bootstrap/assets/scripts/task.py`

**Edit 10.** Usage line.

Find (exactly once):

```
    task.py log <TASK-NNN> "<what was done>" "<result>" [--who <agent>]
```

Replace with:

```
    task.py log <TASK-NNN> "<what was done>" "<result>" [--who <agent>]
    task.py retitle <TASK-NNN> "<new title>" [--who <agent>]
                                            the frontmatter title, the H1 and the board row
```

**Edit 11.** `Board.set_row_title`, beside `set_row_status`.

Find (exactly once):

```
    def add_row(self, cells: list[str]) -> None:
```

Replace with:

```
    def set_row_title(self, code: str, title: str) -> None:
        text = read(self.index)
        lines, hit = text.split("\n"), False
        for i, line in enumerate(lines):
            m = ROW_RE.match(line)
            if m and m.group(1) == code:
                cells = [c.strip() for c in line.strip().strip("|").split("|")]
                cells[1] = cell(title)
                lines[i] = "| " + " | ".join(cells) + " |"
                hit = True
        if not hit:
            raise Refused(f"{code}: no row in {self.rel(self.index)}")
        write_atomic(self.index, "\n".join(lines))

    def add_row(self, cells: list[str]) -> None:
```

**Edit 12.** `cmd_retitle` (spec section 2): frontmatter title, H1 and board row, one log row, read-back, rollback.

Find (exactly once):

```
def verify_plan():
```

Replace with:

```
def cmd_retitle(board: Board, a: argparse.Namespace) -> int:
    """Rename a task in its three places - frontmatter title, H1, board row - as one change.
    The file keeps its name: the slug is an id, not the title."""
    path = board.find(a.code)
    text = read(path)
    new = cell(a.title).replace('"', "'")
    if new.startswith(a.code + ":"):
        new = new[len(a.code) + 1:].strip()
    if new.startswith("<") or new.lower() in PLACEHOLDERS:
        raise Refused("the new title is empty or a placeholder")
    old = (fm_get(text, "title") or "").strip().strip('"')
    old = old[len(a.code) + 1:].strip() if old.startswith(a.code + ":") else old
    if old == new:
        raise Refused(f"{a.code} is already titled '{new}'")
    before = text
    text = fm_set(text, "title", f'"{a.code}: {new}"')
    text = re.sub(rf"(?m)^# {re.escape(a.code)}:.*$", lambda _m: f"# {a.code}: {new}", text, count=1)
    text = append_log(board, path, text, a.who, f"Title '{old}' -> '{new}'", "retitled")
    write_atomic(path, text)
    try:
        board.set_row_title(a.code, new)
        cells = board.rows().get(a.code)
        if not cells or cells[1] != cell(new):
            raise Refused(f"{a.code}: the board row title did not read back")
    except Exception:
        write_atomic(path, before)
        raise
    print(f"{a.code}: '{old}' -> '{new}'  (file, H1 and board row)")
    return 0


def verify_plan():
```

**Edit 13.** Self-test case for `retitle`.

Find (exactly once):

```
        # Drift: a hand edit of the row must be caught by resume.
```

Replace with:

```
        # retitle changes the frontmatter, the H1 and the row together; a failed row write
        # restores the file.
        run("retitle", "TASK-001", "Split the billing module")
        t = read(b.find("TASK-001"))
        if 'title: "TASK-001: Split the billing module"' not in t \
                or "# TASK-001: Split the billing module" not in t \
                or b.rows()["TASK-001"][1] != "Split the billing module":
            dead.append("retitle did not change the frontmatter, the H1 and the board row")
        if run("retitle", "TASK-001", "<placeholder>") != 1:
            dead.append("retitle accepted a placeholder title")
        f = b.find("TASK-001")
        keep = read(f)
        real = b.set_row_title
        b.set_row_title = lambda *_a: (_ for _ in ()).throw(Refused("simulated row failure"))
        if run("retitle", "TASK-001", "Another name") != 1 or read(f) != keep:
            dead.append("retitle did not restore the task file when the row write failed")
        b.set_row_title = real
        # Drift: a hand edit of the row must be caught by resume.
```

**Edit 14.** Parser entry.

Find (exactly once):

```
    s = sub.add_parser("gate")
```

Replace with:

```
    s = sub.add_parser("retitle")
    s.add_argument("code")
    s.add_argument("title")
    who(s)
    s.set_defaults(fn=cmd_retitle)

    s = sub.add_parser("gate")
```

### `harness-bootstrap/assets/scripts/harness-check.py`

**Edit 15.** Command catalog: `scripts/check_integration.py` fails until `board-sync` is listed.

Find (exactly once):

```
    "agent-permissions", "board-audit", "brainstorm",
```

Replace with:

```
    "agent-permissions", "board-audit", "board-sync", "brainstorm",
```

### `harness-bootstrap/assets/claude/commands/task-resume.md`

**Edit 16.** Spec 12: the offline status line. Renders byte-identical when sync is off.

Find (exactly once):

```
   last few session-log rows, and whether HEAD and the working tree match the checkpoint.
```

Replace with:

```
   last few session-log rows, and whether HEAD and the working tree match the checkpoint.
{{#IF_GH_SYNC}}   Then run `python .claude/scripts/gh-sync.py status` (no network). If it reports unpushed
   changes, say so in one line; do not sync unless asked.
{{/IF_GH_SYNC}}
```

### `harness-bootstrap/assets/claude/commands/review-changes.md`

**Edit 17.** Spec 12: `allowed-tools` gains the two gh-sync entries inside the block.

Find (exactly once):

```
Bash(python:*), Bash(python3:*), Read, Grep, Glob{{#IF_PR_CLI}}
```

Replace with:

```
Bash(python:*), Bash(python3:*), Read, Grep, Glob{{#IF_GH_SYNC}}, Bash(python .claude/scripts/gh-sync.py:*), Bash(python3 .claude/scripts/gh-sync.py:*){{/IF_GH_SYNC}}{{#IF_PR_CLI}}
```

**Edit 18.** Spec 12: push before the PR and link the issue.

Find (exactly once):

```
Do not merge and do not deploy. Reviewing is not approving.
```

Replace with:

```
{{#IF_GH_SYNC}}## Before the {{PR_OR_MR}} is opened

Run `python .claude/scripts/gh-sync.py push` (exit 3 is not a blocker: say the push is queued).
When `.claude/gh-sync.json` has `"link_prs": true`, put `Closes #<n>` in the {{PR_OR_MR}} body, `<n>`
from `python .claude/scripts/gh-sync.py issue $1`.

{{/IF_GH_SYNC}}Do not merge and do not deploy. Reviewing is not approving.
```

### `harness-bootstrap/assets/claude/commands/board-audit.md`

**Edit 19.** Spec 12: sweep 8 (last, so the numbering of 1-7 stays stable).

Find (exactly once):

```
   ignoring it.
{{/IF_PURPOSE_CODE}}
```

Replace with:

```
   ignoring it.
{{/IF_PURPOSE_CODE}}{{#IF_GH_SYNC}}8. **Board and GitHub.** `python .claude/scripts/gh-sync.py check` (no network), then
   `python .claude/scripts/gh-sync.py plan`. Report every `CONFLICT`, `REJECT` and `finding` line
   verbatim as `WHAT | WHERE | SUGGESTED ACTION`. Exit 3 means GitHub was not reachable: report
   "not checked", not "clean". The audit never runs `push`, `pull` or `sync`.
{{/IF_GH_SYNC}}
```

### `harness-bootstrap/assets/claude/commands/harness-tune.md`

**Edit 20.** Spec 11.2: dial 8, ungated - it is the switch. This and the two apply rows are the only sync text a harness with sync off carries. It names no `.claude/scripts/` path: `harness-check.py` reports a cited script that is not installed (`cite-missing`).

Find (exactly once):

```
7. **Agent-history detail** - `.claude/state/history-level`. Raising it to `full` puts whole prompts,
   PII included, on disk; say so.
```

Replace with:

```
7. **Agent-history detail** - `.claude/state/history-level`. Raising it to `full` puts whole prompts,
   PII included, on disk; say so.
8. **GitHub Projects sync** - off unless the `gh_sync` flag is set. Proposed only when the user
   asks for it; turning it on or off is the flag change in the apply table.
```

**Edit 21.** Spec 11.2: the two apply rows (ungated). No token name in them. The off row needs the `GH_SYNC_REPO` var kept in vars.json until after the prune, or the workflow reads as edited.

Find (exactly once):

```
| history level | the file's two lines read back as written |
```

Replace with:

```
| history level | the file's two lines read back as written |
| sync on (dial 8): ask the owner, project, repository, status winner and CI follow-ups of the intake sync question; add `gh_sync` (and `gh_sync_ci`) to `vars.json`; re-run the scaffolder as `/harness-update` does, which installs the sync script; run its `setup`, then `plan`; ask before the first `push` | the sync script's `--self-test` and `check` exit 0 |
| sync off (dial 8): ask "keep `docs/tasks/.github-map.json`?" (default: delete) and "strip the markers from the issues first with `gh-sync.py unlink --all`?" (default: no); remove the flags from `vars.json`; `scaffold.py --prune gh_sync,gh_sync_ci`; delete `.claude/gh-sync.json`, `.claude/state/gh-outbox.jsonl` and the map unless kept; tell the user to delete the CI token secret themselves | `scaffold.py --prune` reports no `CONFLICT`, and no file outside this command names sync |
```

### `harness-bootstrap/reference/intake.md`

**Edit 22.** Spec 11.1: question 12a.

Find (exactly once):

```
    limit 72 chars, imperative lowercase.

## Batch D - quality and safety
```

Replace with:

```
    limit 72 chars, imperative lowercase.
12a. **[AQ, single select, "No (Recommended)" first and default - asked only when Q11 resolved to
    GitHub with `gh` installed and authenticated (`pr_cli`); otherwise not asked and nothing is
    recorded]** *"Mirror the task board to a GitHub Project? Phases become parent issues and tasks
    become sub-issues. Task titles, goals and acceptance criteria are published to the repository's
    issues."*
    - **No** - the default; the express path and any unanswered run take it. Nothing is installed:
      no script, command, workflow, config or text about sync anywhere in the harness.
    - **Yes** - six follow-ups in one call: (a) project owner, default `@me` (`setup` stores the
      login); (b) project: "Create from the template" or an existing project number; (c) repository
      for the issues, default this one (`{{GH_SYNC_REPO}}`); (d) which side wins when a status
      changed on both, default the repo; (e) milestones for phases, default No (this version
      implements No only); (f) also sync from CI, default No - it needs a `PROJECT_TOKEN` secret
      the user creates ([`github-projects-sync.md`](github-projects-sync.md) has the token table).
    After scaffolding, run `python .claude/scripts/gh-sync.py setup` and then `plan`, show the plan,
    and ask before the first `push`: it creates one issue per task and is the only bulk action anyone
    sees.

## Batch D - quality and safety
```

**Edit 23.** Spec 11.1: two rows in the vars table.

Find (exactly once):

```
| 12 default branch + commit convention | `{{DEFAULT_BRANCH}}`; `{{COMMIT_TYPES}}`, `{{COMMIT_SCOPES}}` |
```

Replace with:

```
| 12 default branch + commit convention | `{{DEFAULT_BRANCH}}`; `{{COMMIT_TYPES}}`, `{{COMMIT_SCOPES}}` |
| 12a GitHub Projects sync (only with `pr_cli` on GitHub) | flag `gh_sync` on Yes, nothing on No; owner, project, status winner and milestones go to `.claude/gh-sync.json` through `gh-sync.py setup`, not to `vars.json` |
| 12a-f sync from CI | flag `gh_sync_ci`; `{{GH_SYNC_REPO}}` (owner/name of the repository the issues live in) |
```

**Edit 24.** Spec 11.1: the two flags in "Flags are exactly". `gh_sync` needs `pr_cli`; `gh_sync_ci` needs `gh_sync` (the scaffolder refuses either alone).

Find (exactly once):

```
`deploy_ask`, `long`, `solo_review`, `merge_gate`, `hooks_strict`, `terse`, `rtk`, `pr_cli`, `target_cursor`,
`target_codex`, and exactly one of `windows`/`posix`.
```

Replace with:

```
`deploy_ask`, `long`, `solo_review`, `merge_gate`, `hooks_strict`, `terse`, `rtk`, `pr_cli`, `gh_sync`,
`gh_sync_ci`, `target_cursor`, `target_codex`, and exactly one of `windows`/`posix`.
```

**Edit 25.** Spec 11.1: the express-path sentence.

Find (exactly once):

```
default (the CONFIRM finding, else the "Recommended" option); print the assumed defaults as ONE table
for confirmation before writing anything. Batch G (audit mode) is never express.
```

Replace with:

```
default (the CONFIRM finding, else the "Recommended" option); print the assumed defaults as ONE table
for confirmation before writing anything. Batch G (audit mode) is never express. Q12a (GitHub
Projects sync) defaults to No: express intake never turns sync on.
```

### `harness-bootstrap/reference/task-control.md`

**Edit 26.** Spec 2: one paragraph pointing at /board-sync.

Find (exactly once):

```
**Post-merge board audit, after EVERY merge.** Re-pull and confirm each task file's `status:` equals
its board row, and `Done` files and `Done` rows agree 1:1 - a one-sided conflict resolution reverts a
status flip with no error.
```

Replace with:

```
**Post-merge board audit, after EVERY merge.** Re-pull and confirm each task file's `status:` equals
its board row, and `Done` files and `Done` rows agree 1:1 - a one-sided conflict resolution reverts a
status flip with no error.

## Mirroring the board to GitHub (optional)

When the repo turned GitHub Projects sync on (flag `gh_sync`), `/board-sync` compares the board with
its project, and `.claude/scripts/gh-sync.py` applies status and title changes made on GitHub
through `task.py` - every rule above holds for them too, and the board stays the source of task
content. A merge conflict in `docs/tasks/.github-map.json` is resolved by keeping either side of each
conflicting line; the marker on each issue repairs it on the next sync. Design, files and tokens:
[`github-projects-sync.md`](github-projects-sync.md).
```

### `harness-bootstrap/SKILL.md`

**Edit 27.** The flag list: `scripts/check_numbers.py` compares it with `KNOWN_FLAGS` and fails without the two flags.

Find (exactly once):

```
`tests`, `deploy_ask`, `long`, `solo_review`, `merge_gate`, `hooks_strict`, `terse`, `rtk`, `pr_cli`,
`target_cursor`, `target_codex`. What each one ships is in intake's vars table. The scaffolder
refuses code-only flags without `purpose_code`, and derives `checker` itself.
```

Replace with:

```
`tests`, `deploy_ask`, `long`, `solo_review`, `merge_gate`, `hooks_strict`, `terse`, `rtk`, `pr_cli`,
`gh_sync`, `gh_sync_ci`, `target_cursor`, `target_codex`. What each one ships is in intake's vars
table. The scaffolder refuses code-only flags without `purpose_code`, `gh_sync` without `pr_cli` on
GitHub, `gh_sync_ci` without `gh_sync`, and derives `checker` itself.
```

**Edit 28.** Step 6: the setup handoff.

Find (exactly once):

```
analysis gap list, grouped into a few large tasks the user approves. The task lifecycle is
[`reference/task-control.md`](reference/task-control.md), its single source.
```

Replace with:

```
analysis gap list, grouped into a few large tasks the user approves. The task lifecycle is
[`reference/task-control.md`](reference/task-control.md), its single source. With `gh_sync` (intake
12a), run `gh-sync.py setup` and `plan`, show the plan, and ask before the first `push` -
[`reference/github-projects-sync.md`](reference/github-projects-sync.md).
```

**Edit 29.** Step 7: verification.

Find (exactly once):

```
- The maps: `code-graph.py` (code repos; writes the module-boundary map), `docs-graph.py --check`
  (orphan IDs), then `harness-graph.py --html`.
```

Replace with:

```
- The maps: `code-graph.py` (code repos; writes the module-boundary map), `docs-graph.py --check`
  (orphan IDs), then `harness-graph.py --html`.
- With `gh_sync`: `python .claude/scripts/gh-sync.py --self-test` and `gh-sync.py check` exit 0.
```

## Not expressible as a find and replace

- **`.github/workflows/eval.yml`** - two steps beside the other scaffold checks:
  `python harness-bootstrap/assets/scripts/gh-sync.py --self-test` (about 4 s, no network, no
  `gh`) and `python scripts/check_gh_sync_absent.py` (about a minute; `--quick` is one profile on
  one flavor). Both are stdlib only.
- **`scripts/check_numbers.py` and the docs it guards** - `board-sync.md` is a new shipped command,
  so every published command count moves from 23 to 24 (outline, presentation, site, three SVGs);
  and the benchmark's read path is `SKILL.md` plus `reference/*.md`, so
  `reference/github-projects-sync.md` and the intake and SKILL.md edits move the read-path figures
  (with every edit applied: reduction 35%, after bytes 152,244, against 40% and 141,264 at the merge
  base - which was already out of step with the 41% the outline quotes). This file is in
  `reference/` too and counts until it is deleted. Run the check and update each place it names,
  including the pixels it cannot read (`video/RENDERED.json`, `docs/assets/CAPTURED.json`).
- **`scripts/check_integration.py`** - optional: a `COMBOS` row with `pr_cli`, `gh_sync`,
  `gh_sync_ci` (and the `GH_SYNC_REPO` var in its base vars) so the matrix validates an on harness
  too. `check_gh_sync_absent.py` already runs `harness-check.py --stage scaffold` on one.
- **The `plugins/` tree** - `scripts/build_plugins.py` after the edits; the new command and
  reference must reach it.
- **docs FLOWS / TUNING / QUESTIONNAIRES, EN and JA** - owned by H33b. Hand it
  `reference/github-projects-sync.md`, question 12a and dial 8 above.
- **`gh-sync.py` constants** - `TEMPLATE_OWNER` and `TEMPLATE_PROJECT` (now `0`, which makes
  `setup --create-from-template` fall back to creating the project and its views) once the public
  template project exists. `BATCH_FIELDS` stays `True` until the live test settles item 1 of
  spec section 15.
- **`actions/checkout` pin** - the template uses the sha the repository's own workflows use
  (`fbc6f39...`, v5.1.0). Align it with H28's generator when that lands.

## Where the implementation departs from the spec, and why

- **Task base keeps the last agreed Status option (`option`).** Spec 4.2 stores only the agreed
  status. A Pending task whose issue is closed as not planned then read a stale option as a change
  on GitHub and reopened it. The map entry gains `option`; `derive_status` compares the option with
  it when present, and falls back to the state comparison otherwise. `--rebuild-map` leaves it out
  (markers do not carry it), which only costs that fallback.
- **Task file links use `blob/HEAD/`**, not the branch, so the managed body hashes the same offline
  (`status`) and online.
- **`check` reports a task with no map entry as info**, not a finding: spec section 3 calls it a
  finding, the tune check of 11.2 needs `check` to pass right after `setup` on a board that has not
  been pushed yet.
- **A removed item keeps its entry with `"removed": true`** (X6), so a later run reports it once
  and does not re-add it.
- **The foreign-project fixture adds Blocked and Pending options**: five states and an unmapped
  option cannot fit the five options recorded by the spike; `setup` adds the two on a real project.
- **A task created directly as Done gets a second marker write** (rev 2) once its close is
  confirmed, so the marker never claims a state GitHub has not reached.
- **`pull` executes the revert operations of a reject**, as `sync` does: leaving GitHub at a state
  `task.py` refused would report the same reject on every run.
- **`--prune` also re-renders a file whose gated blocks change** when the file is exactly what the
  scaffolder wrote, so the spec's separate "re-run the scaffolder" step is not needed for those; an
  edited file is reported `CONFLICT` either way.
- **The workflow detects board changes with `git status --porcelain -- docs/tasks`**, not
  `git diff --quiet`, which misses a file the run created. The token check step reads the secret as
  `TOKEN`, so the secret's name appears exactly three times (spec 14.4 item 6). When `gh pr create`
  is refused it prints the compare URL, as spec section 10 says it should.
- **The off-state gate exempts one string**: `"board-sync"` in `harness-check.py`'s command
  catalog, which `check_integration.py` requires to list every shipped command. It is a name in a
  list no session reads.

## Spec points worth a second look

- The workflow's job guard is `github.repository == '{{GH_SYNC_REPO}}'`, and intake (c) lets the
  issues live in another repository than this one. With a different repository the job never runs.
  The guard probably wants this repository's own name (a new var), with `GH_SYNC_REPO` kept for the
  issues; the template follows the spec until that is decided.
- Spec 14.5's live test (`GH_SYNC_LIVE=1`) is not implemented: it writes to GitHub, which this round
  was not allowed to do. The items of section 15 remain open until it exists and has run.
