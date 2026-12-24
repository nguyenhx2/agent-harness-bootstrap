#!/usr/bin/env python3
"""Mirror the task board to a GitHub Project: phases become parent issues, tasks sub-issues.

Installed only in a repository whose user turned sync on (intake question 12a, or /harness-tune).
Stdlib only; every GitHub call is `gh api graphql` through one subprocess wrapper, so the same
code runs on Windows, macOS and Linux, and no token is ever read, printed or stored here.

The repo owns task content and the state rules (`task.py`); GitHub owns assignees, comments and
everything it does not share with the repo. `docs/tasks/.github-map.json` is the committed merge
base; the marker at the top of every managed issue carries the same base and a revision counter,
so a map that is stale or lost is repaired from GitHub. Remote writes go through a journal,
`.claude/state/gh-outbox.jsonl`, and every queued line is re-validated before it is sent.

    gh-sync.py setup  [--create-from-template | --project N] [--yes]   one-time: project, fields, labels
    gh-sync.py plan   [--json]            read both sides, print every action and conflict, change nothing
    gh-sync.py push   [--dry-run]         apply repo -> GitHub actions; drain the outbox
    gh-sync.py pull   [--dry-run]         apply GitHub -> repo actions (through task.py)
    gh-sync.py sync                       pull, then push, one read
    gh-sync.py status                     no network: "N local changes not pushed, M queued"
    gh-sync.py check                      no network: config, map and board agree (exit 1 with findings)
    gh-sync.py issue  TASK-NNN            no network: print the issue number from the map
    gh-sync.py unlink TASK-NNN|--all [--close]   stop managing an issue
    gh-sync.py push   --recreate TASK-NNN        the only way a deleted issue is created again
    gh-sync.py push   --readd TASK-NNN           put an issue removed from the project back on it
    gh-sync.py pull   --rebuild-map              rebuild the map from the markers on GitHub
    gh-sync.py forget [--dry-run]         no network: delete the config, map and outbox this script
                                          wrote (`scaffold.py --prune gh_sync` runs it); a file
                                          edited by hand is kept and named
    gh-sync.py --self-test
    common: --target <repo>   (default .)

Exit codes: 0 in sync or applied cleanly; 1 conflicts or findings that need a person (work that
could be applied was applied); 2 usage or configuration error; 3 GitHub unreachable, not
authenticated or rate limited (nothing lost: actions stay in the outbox).
"""
from __future__ import annotations

import argparse
import contextlib
import copy
import hashlib
import importlib.util
import io
import json
import os
import pathlib
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.parse

# Importing task.py must not leave bytecode in .claude/scripts/ (an untracked .pyc there is a
# change verify-plan.py would ask to review).
sys.dont_write_bytecode = True

HERE = pathlib.Path(__file__).resolve().parent

# The public template project `setup --create-from-template` copies (section 9 of the design):
# https://github.com/users/nguyenhx2/projects/7 - Status, Priority, Task ID, Owner seat and seven
# views, "By phase" grouped by Parent issue. When it is not reachable, setup builds the project
# from scratch instead of copying. Set TEMPLATE_PROJECT to 0 to always build from scratch.
TEMPLATE_OWNER = "nguyenhx2"
TEMPLATE_PROJECT = 7

SCHEMA = 1
STATES = ("Planned", "Active", "Blocked", "Pending", "Done")
PRIORITIES = ("P0", "P1", "P2")
CONFIG_REL = ".claude/gh-sync.json"
MAP_REL = "docs/tasks/.github-map.json"
OUTBOX_REL = ".claude/state/gh-outbox.jsonl"
WHO = "gh-sync"

BATCH_FIELDS = True          # field writes for one item in one aliased request; the live test decides
READ_PAGE = 100              # issues per Read page; cost is charged on this size, not on rows
RESOLVE_BATCH = 100
MUTATION_GAP = 1.0           # seconds between mutation requests (GitHub's guidance: never concurrent)
RETRY_GAP = 5.0              # one retry of a query after a 502/504
CREATE_CAP = 400             # creations per run, under the 500-per-hour content limit
RATE_FLOOR = 200             # stop before the push half below this many remaining points
NOTES_LAST = 20
PHASE_SUB_CAP = 100          # sub-issues per parent (documented GitHub limit)
BOARD_GATE = True            # board-check.py must pass before a sync (the self-test runs it once)
CAPS = {"labels": 20, "blockedBy": 20, "assignees": 10}
DONE_WORDS = {"done", "complete", "completed", "closed"}

# TASK-048b is a task of its own, split off TASK-048. task.py and board-check.py read the same shape.
CODE = r"TASK-\d+(?:[a-z](?![0-9A-Za-z]))?"
MARKER_RE = re.compile(
    rf"^<!-- harness-sync:v1 repo=(\S+) kind=(task|phase) id=({CODE}|PHASE-\S+) rev=(\d+) "
    r"status=(\w+|-) title=([0-9a-f]{12}) body=([0-9a-f]{12}) closed=([01]) -->$")
BEGIN = ("<!-- harness-sync:begin generated from docs/tasks; edits between these markers are "
         "overwritten -->")
END = "<!-- harness-sync:end -->"
NOTE_RE = re.compile(r"^<!-- harness-sync:note kind=\S+ id=\S+ about=\S+ rev=\d+ -->$")
TASK_RE = re.compile(rf"^{CODE}$")
TOKEN_RE = re.compile(r"(gh[pousr]_[A-Za-z0-9]{16,}|github_pat_[A-Za-z0-9_]{16,})")
# An Authorization header gh prints with GH_DEBUG, and credentials inside a URL.
AUTH_RE = re.compile(r"(?i)\b(authorization\s*[:=]\s*)(?:(?:bearer|token|basic)\s+)?[^\s\"',;]+")
URL_CRED_RE = re.compile(r"(://)[^/\s:@]+:[^/\s@]+@")

# Fields whose values the engine writes; every other project field is GitHub's.
FIELD_TYPES = {"status": "SINGLE_SELECT", "priority": "SINGLE_SELECT", "task_id": "TEXT",
               "owner_seat": "TEXT"}
# Findings that need a person: they make the run exit 1. The others are printed and do not.
EXIT1_FINDINGS = {"remote-deleted", "remote-moved", "local-missing", "duplicate-marker",
                  "base-mismatch", "mixed-signal", "task-collision", "phase-overflow"}
# Execution order across the whole run: phases before tasks, creates before items before fields
# before parents before state, and the marker last, so a marker never claims a state GitHub does
# not have yet.
RANK = {"create_issue": 0, "add_item": 1, "set_status": 2, "set_field": 2, "add_label": 3,
        "remove_label": 3, "set_parent": 4, "add_blocked_by": 5, "remove_blocked_by": 5,
        "close": 6, "reopen": 6, "update_issue": 7, "comment": 8, "strip_marker": 9}
OPS = set(RANK)


class SyncError(Exception):
    """One-line failure; `code` is the exit code (2 config, 3 unreachable, 1 anything else)."""

    def __init__(self, msg: str, code: int = 1, kind: str = "fatal") -> None:
        super().__init__(redact(msg))
        self.code, self.kind = code, kind


def redact(s: str) -> str:
    s = TOKEN_RE.sub("<redacted>", str(s))
    s = AUTH_RE.sub(r"\1<redacted>", s)
    return URL_CRED_RE.sub(r"\1<redacted>@", s)


def say(*parts, err: bool = False) -> None:
    """Every line this script prints goes through here: what gh or GitHub said can carry a token."""
    print(redact(" ".join(str(x) for x in parts)), file=sys.stderr if err else sys.stdout)


# ------------------------------------------------------------------------------------ text utils

def norm(text: str) -> str:
    lines = [l.rstrip() for l in (text or "").replace("\r\n", "\n").split("\n")]
    return "\n".join(lines).strip("\n") + "\n"


def h12(text: str) -> str:
    return hashlib.sha256(norm(text).encode("utf-8")).hexdigest()[:12]


def write_atomic(p: pathlib.Path, text: str) -> None:
    p.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=p.parent, prefix=".gh-sync-", suffix=".tmp")
    with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    os.replace(tmp, p)


def code_num(key: str) -> tuple:
    m = re.match(r"^(TASK|PHASE)-(.+)$", key)
    if not m:
        return (2, 0, key)
    tail = m.group(2)
    # TASK-048b stands right after TASK-048.
    n = tail if tail.isdigit() else tail[:-1] if m.group(1) == "TASK" and TASK_RE.match(key) else ""
    return (0 if m.group(1) == "PHASE" else 1, int(n) if n else 10**9, tail)


def load_task_module():
    f = HERE / "task.py"
    if not f.is_file():
        raise SyncError("task.py is not next to gh-sync.py", 2)
    spec = importlib.util.spec_from_file_location("harness_task_for_sync", f)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


# --------------------------------------------------------------------------------- the transport

def classify(rc: int, out: str, err: str, allow_not_found: bool = False) -> dict:
    """Parse what `gh api graphql` returned. It exits 1 whenever the response has `errors`, and
    still prints the full JSON with partial data, so stdout is read first and the exit code last.
    NOT_FOUND is data only for a read that expects it (`allow_not_found`): an owner that is a user
    and not an organization, a deleted issue in Resolve. Anywhere else it is a failure."""
    low = (err or "").lower()
    try:
        parsed = json.loads(out) if (out or "").strip() else None
    except ValueError:
        parsed = None
    if not isinstance(parsed, dict):
        parsed = None
    if parsed is None or ("errors" not in parsed and "data" not in parsed):
        msg = (parsed or {}).get("message", "") if parsed else ""
        both = low + " " + str(msg).lower()
        if "http 502" in both or "http 504" in both or "bad gateway" in both \
                or "gateway timeout" in both:
            raise SyncError("GitHub timed out (HTTP 502/504)", 3, "timeout")
        if "gh auth login" in both or "http 401" in both or "bad credentials" in both:
            raise SyncError("gh is not authenticated: run `gh auth status`", 3, "unauth")
        if "rate limit" in both:
            raise SyncError("GitHub rate limit reached; the outbox is kept", 3, "rate")
        if "resource not accessible" in both or "http 403" in both:
            raise SyncError(scope_message(), 2, "scope")
        if any(s in low for s in ("error connecting", "dial tcp", "no such host", "timeout",
                                  "timed out", "connection refused", "network is unreachable")) \
                or parsed is None:
            line = next((l for l in (err or "").splitlines() if l.strip()), "no response")
            raise SyncError(f"GitHub unreachable: {line.strip()}", 3, "offline")
        raise SyncError(f"unexpected response from gh: {str(msg) or (err or '').strip()}")
    errors = parsed.get("errors") or []
    if errors:
        types = {str(e.get("type") or "") for e in errors}
        text = " ".join(str(e.get("message") or "") for e in errors)
        if "RATE_LIMITED" in types or "rate limit" in text.lower():
            raise SyncError("GitHub rate limit reached; the outbox is kept", 3, "rate")
        if types & {"INSUFFICIENT_SCOPES", "FORBIDDEN"} or "Resource not accessible" in text:
            raise SyncError(scope_message(), 2, "scope")
        if types != {"NOT_FOUND"} or not allow_not_found:
            raise SyncError(f"GitHub refused the request: {text.strip()}")
    return parsed


def scope_message() -> str:
    if os.environ.get("GITHUB_ACTIONS") == "true":
        return ("the token cannot reach the project. In CI, set the PROJECT_TOKEN secret: a "
                "classic PAT with `project` and `repo` for a user-owned project, or a "
                "fine-grained PAT (organization Projects read/write, Issues read/write) or a "
                "GitHub App token for an organization project. GITHUB_TOKEN cannot access projects.")
    return "the gh login lacks the `project` scope: run `gh auth refresh -s project`"


class Gh:
    """The only place a subprocess is started."""

    def __init__(self) -> None:
        self.reset_at = ""
        self.mutations: list[tuple[str, dict]] = []

    def _exec(self, args: list[str], stdin: str | None = None) -> tuple[int, str, str]:
        exe = shutil.which("gh")
        if not exe:
            raise SyncError("the GitHub CLI `gh` is not installed: https://cli.github.com", 2)
        try:
            r = subprocess.run([exe, *args], input=stdin, capture_output=True, encoding="utf-8",
                               errors="replace", timeout=60)
        except subprocess.TimeoutExpired:
            return 124, "", "timeout: gh did not answer within 60 s"
        except OSError as e:
            raise SyncError(f"could not run gh: {e}", 2)
        return r.returncode, r.stdout or "", r.stderr or ""

    def graphql(self, query: str, variables: dict, mutation: bool = False,
                allow_not_found: bool = False) -> dict:
        payload = json.dumps({"query": query, "variables": variables}, ensure_ascii=False)
        for attempt in (0, 1):
            rc, out, err = self._exec(["api", "graphql", "--input", "-"], payload)
            try:
                data = classify(rc, out, err, allow_not_found and not mutation)
            except SyncError as e:
                if e.kind == "rate" and self.reset_at:
                    e.args = (f"{e.args[0]}; resets at {self.reset_at}",)
                if e.kind == "timeout" and not mutation and attempt == 0:
                    time.sleep(RETRY_GAP)
                    continue
                raise
            rl = (data.get("data") or {}).get("rateLimit") if isinstance(data.get("data"), dict) else None
            if rl:
                self.reset_at = rl.get("resetAt") or self.reset_at
            if mutation:
                self.mutations.append((op_name(query), variables))
            return data
        raise SyncError("GitHub timed out twice", 3, "timeout")

    def cli(self, args: list[str]) -> tuple[int, str, str]:
        return self._exec(args)


class DryRun(Gh):
    """Same code path, but a mutation never leaves the machine."""

    def __init__(self, inner: Gh) -> None:
        super().__init__()
        self.inner = inner

    def graphql(self, query: str, variables: dict, mutation: bool = False,
                allow_not_found: bool = False) -> dict:
        if mutation:
            raise SyncError("dry run: mutation not sent", 0, "dry")
        return self.inner.graphql(query, variables, allow_not_found=allow_not_found)

    def cli(self, args: list[str]) -> tuple[int, str, str]:
        raise SyncError("dry run: gh command not run", 0, "dry")


def op_name(query: str) -> str:
    m = re.search(r"\b(?:query|mutation)\s+(\w+)", query)
    return m.group(1) if m else "?"


# ------------------------------------------------------------------------------- GraphQL queries

Q_DISCOVER = """query Discover($login:String!,$number:Int!,$owner:String!,$name:String!){
  rateLimit{cost remaining resetAt}
  viewer{login id}
  repository(owner:$owner,name:$name){id nameWithOwner viewerPermission hasIssuesEnabled
    defaultBranchRef{name}
    labels(first:100){nodes{id name}}}
  user(login:$login){id projectV2(number:$number){...P}}
  organization(login:$login){id projectV2(number:$number){...P}}
}
fragment P on ProjectV2{
  id title number closed url viewerCanUpdate
  fields(first:50){nodes{__typename
    ... on ProjectV2Field{id name dataType}
    ... on ProjectV2SingleSelectField{id name dataType options{id name color description}}}}
  views(first:30){nodes{id name number layout filter}}
}"""

Q_READ = """query Read($owner:String!,$name:String!,$labels:[String!],$after:String,$n:Int!,$fv:Int!){
  rateLimit{cost remaining resetAt nodeCount}
  repository(owner:$owner,name:$name){
    id
    issues(first:$n,after:$after,labels:$labels,states:[OPEN,CLOSED],orderBy:{field:CREATED_AT,direction:ASC}){
      totalCount pageInfo{hasNextPage endCursor}
      nodes{
        id number title body state stateReason url
        parent{id number}
        labels(first:20){nodes{id name}}
        assignees(first:10){nodes{login}}
        blockedBy(first:20){nodes{id number}}
        subIssuesSummary{total completed percentCompleted}
        closedByPullRequestsReferences(first:5,includeClosedPrs:true){nodes{number state merged url}}
        projectItems(first:5,includeArchived:true){nodes{
          id isArchived project{id}
          fieldValues(first:$fv){nodes{__typename
            ... on ProjectV2ItemFieldSingleSelectValue{optionId name field{... on ProjectV2FieldCommon{id name}}}
            ... on ProjectV2ItemFieldTextValue{text field{... on ProjectV2FieldCommon{id name}}}
            ... on ProjectV2ItemFieldDateValue{date field{... on ProjectV2FieldCommon{id name}}}}}}}
      }
    }
  }
}"""

Q_WIDE = """query Wide($id:ID!){node(id:$id){... on Issue{id
  labels(first:100){nodes{id name}} assignees(first:100){nodes{login}}
  blockedBy(first:100){nodes{id number}}}}}"""

Q_RESOLVE = """query Resolve($ids:[ID!]!){
  nodes(ids:$ids){__typename id
    ... on Issue{number state stateReason title body url repository{id nameWithOwner}
      parent{id number} labels(first:20){nodes{id name}}
      projectItems(first:5,includeArchived:true){nodes{id isArchived project{id}}}}}
}"""

Q_NOTES = """query Notes($id:ID!){node(id:$id){... on Issue{comments(last:20){nodes{id body}}}}}"""

M = {
    "CreateIssue": "mutation CreateIssue($input:CreateIssueInput!){createIssue(input:$input){issue{id number url parent{id number}}}}",
    "AddItem": "mutation AddItem($input:AddProjectV2ItemByIdInput!){addProjectV2ItemById(input:$input){item{id}}}",
    "ClearField": "mutation ClearField($input:ClearProjectV2ItemFieldValueInput!){clearProjectV2ItemFieldValue(input:$input){projectV2Item{id}}}",
    "UpdateIssue": "mutation UpdateIssue($input:UpdateIssueInput!){updateIssue(input:$input){issue{id title}}}",
    "AddSubIssue": "mutation AddSubIssue($input:AddSubIssueInput!){addSubIssue(input:$input){subIssue{id parent{number}}}}",
    "CloseIssue": "mutation CloseIssue($input:CloseIssueInput!){closeIssue(input:$input){issue{state stateReason}}}",
    "ReopenIssue": "mutation ReopenIssue($input:ReopenIssueInput!){reopenIssue(input:$input){issue{state}}}",
    "AddLabels": "mutation AddLabels($input:AddLabelsToLabelableInput!){addLabelsToLabelable(input:$input){labelable{__typename}}}",
    "RemoveLabels": "mutation RemoveLabels($input:RemoveLabelsFromLabelableInput!){removeLabelsFromLabelable(input:$input){labelable{__typename}}}",
    "AddBlockedBy": "mutation AddBlockedBy($input:AddBlockedByInput!){addBlockedBy(input:$input){issue{id}}}",
    "RemoveBlockedBy": "mutation RemoveBlockedBy($input:RemoveBlockedByInput!){removeBlockedBy(input:$input){issue{id}}}",
    "AddComment": "mutation AddComment($input:AddCommentInput!){addComment(input:$input){commentEdge{node{id}}}}",
    "CreateField": "mutation CreateField($input:CreateProjectV2FieldInput!){createProjectV2Field(input:$input){projectV2Field{... on ProjectV2FieldCommon{id name}}}}",
    "CreateView": "mutation CreateView($input:CreateProjectV2ViewInput!){createProjectV2View(input:$input){projectV2View{id name}}}",
    "UpdateView": "mutation UpdateView($input:UpdateProjectV2ViewInput!){updateProjectV2View(input:$input){projectV2View{id}}}",
}


def confirmed(res: dict, *path: str):
    """The value at `path` under `data`, or None: what a mutation returns when it really applied."""
    x = res.get("data") if isinstance(res, dict) else None
    for k in path:
        x = x.get(k) if isinstance(x, dict) else None
    return x


def must(res: dict, what: str, *path: str):
    """A mutation is only done when GitHub returned what it changed; otherwise the action stays
    queued and no state is written from it."""
    x = confirmed(res, *path)
    if not x:
        raise SyncError(f"{what}: GitHub did not confirm the change; it stays queued")
    return x


def fields_mutation(n: int) -> str:
    """One request, n aliased field writes (section 8.5)."""
    args = ",".join(f"$f{i}:UpdateProjectV2ItemFieldValueInput!" for i in range(n))
    body = " ".join(f"f{i}:updateProjectV2ItemFieldValue(input:$f{i}){{projectV2Item{{id}}}}"
                    for i in range(n))
    return f"mutation Fields({args}){{{body}}}"


# ------------------------------------------------------------------------------- config and map

def load_config(root: pathlib.Path) -> dict:
    p = root / CONFIG_REL
    if not p.is_file():
        raise SyncError(f"{CONFIG_REL} is missing: run `gh-sync.py setup` first", 2)
    try:
        cfg = json.loads(p.read_text(encoding="utf-8"))
    except ValueError as e:
        raise SyncError(f"{CONFIG_REL} does not parse: {e}", 2)
    probs = config_problems(cfg)
    if probs:
        raise SyncError(f"{CONFIG_REL}: {probs[0]}", 2)
    return cfg


def config_text(cfg: dict) -> str:
    """The exact bytes `setup` writes; `forget` deletes a config only when it still reads so."""
    return json.dumps(cfg, indent=2, ensure_ascii=False) + "\n"


def config_problems(cfg: dict) -> list[str]:
    out = []
    if not isinstance(cfg, dict) or cfg.get("schema") != SCHEMA:
        return [f"schema must be {SCHEMA}"]
    for k in ("owner", "project", "repo", "status_options", "fields", "labels"):
        if k not in cfg:
            out.append(f"missing key `{k}`")
    if out:
        return out
    if not re.match(r"^[^/\s]+/[^/\s]+$", str(cfg["repo"])):
        out.append("`repo` must be owner/name")
    if str(cfg["owner"]) == "@me":
        out.append("`owner` is still @me: run `gh-sync.py setup`, which stores the login")
    if cfg.get("status_winner", "repo") not in ("repo", "github"):
        out.append("`status_winner` must be repo or github")
    if cfg.get("milestones"):
        out.append("`milestones: true` is not in this version")
    so = cfg["status_options"]
    if not isinstance(so, dict) or set(so) != set(STATES):
        out.append(f"`status_options` must map exactly the five states {', '.join(STATES)}")
    else:
        names = list(so.values())
        dup = sorted({n for n in names if names.count(n) > 1})
        if dup:
            out.append(f"`status_options` names option {dup[0]} for several states")
    if set(cfg["fields"]) != set(FIELD_TYPES):
        out.append(f"`fields` must name {', '.join(sorted(FIELD_TYPES))}")
    if set(cfg["labels"]) != {"task", "phase", "human_gate"}:
        out.append("`labels` must name task, phase and human_gate")
    return out


def empty_map() -> dict:
    return {"schema": SCHEMA, "repo_id": None, "project_id": None, "phases": {}, "tasks": {}}


def load_map(root: pathlib.Path) -> dict:
    p = root / MAP_REL
    if not p.is_file():
        return empty_map()
    try:
        m = json.loads(p.read_text(encoding="utf-8"))
        if not isinstance(m, dict) or m.get("schema") != SCHEMA or \
                not isinstance(m.get("tasks"), dict) or not isinstance(m.get("phases"), dict):
            raise ValueError("unexpected shape")
    except ValueError as e:
        raise SyncError(f"{MAP_REL} does not parse ({e}): resolve the merge conflict, or run "
                        "`gh-sync.py pull --rebuild-map`", 2)
    return m


def dump_map(m: dict) -> str:
    """Fixed layout so the file diffs and merges: one line per entry, entries sorted, no time."""
    def block(d: dict) -> str:
        if not d:
            return "{}"
        rows = [f"    {json.dumps(k)}: {json.dumps(d[k], sort_keys=True, ensure_ascii=False)}"
                for k in sorted(d, key=lambda k: code_num(k if k.startswith("TASK-") else "PHASE-" + k))]
        return "{\n" + ",\n".join(rows) + "\n  }"
    return ("{\n"
            f'  "schema": {SCHEMA},\n'
            f'  "repo_id": {json.dumps(m.get("repo_id"))},\n'
            f'  "project_id": {json.dumps(m.get("project_id"))},\n'
            f'  "phases": {block(m.get("phases") or {})},\n'
            f'  "tasks": {block(m.get("tasks") or {})}\n'
            "}\n")


def op_id(op: str, key: str, args: dict) -> str:
    raw = json.dumps([op, key, args], sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()[:16]


def make_op(op: str, key: str, **args) -> dict:
    return {"id": op_id(op, key, args), "op": op, "key": key, "args": args}


class Outbox:
    def __init__(self, root: pathlib.Path, write: bool) -> None:
        self.path = root / OUTBOX_REL
        self.write = write
        self.lines: list[dict] = []
        self.bad = 0
        if self.path.is_file():
            for raw in self.path.read_text(encoding="utf-8").splitlines():
                if not raw.strip():
                    continue
                try:
                    o = json.loads(raw)
                    if o.get("op") in OPS and isinstance(o.get("args"), dict):
                        self.lines.append(o)
                        continue
                except ValueError:
                    pass
                self.bad += 1

    def ids(self) -> set[str]:
        return {o["id"] for o in self.lines}

    def append(self, ops: list[dict]) -> int:
        have, n = self.ids(), 0
        for o in ops:
            if o["id"] not in have:
                self.lines.append(o)
                have.add(o["id"])
                n += 1
        self.save()
        return n

    def drop(self, oid: str) -> None:
        before = len(self.lines)
        self.lines = [o for o in self.lines if o["id"] != oid]
        if len(self.lines) != before:
            self.save()

    def save(self) -> None:
        if not self.write:
            return
        if not self.lines:
            if self.path.is_file():
                self.path.unlink()
            return
        write_atomic(self.path, "".join(json.dumps(o, sort_keys=True, ensure_ascii=False) + "\n"
                                        for o in self.lines))


# --------------------------------------------------------------------------------- the local side

class Local:
    """What the repo says now: tasks from their files, phases from the board's Phases table."""

    def __init__(self, root: pathlib.Path, T) -> None:
        self.root, self.T = root, T
        self.board = T.Board(root)
        self.tasks: dict[str, dict] = {}
        self.phases: dict[str, dict] = {}
        self.collisions: dict[str, list[str]] = {}
        self.load()

    def load(self) -> None:
        T, b = self.T, self.board
        files: dict[str, list[pathlib.Path]] = {}
        for p in b.files():
            m = re.match(rf"^({CODE})", p.name)
            if m:
                files.setdefault(m.group(1), []).append(p)
        self.tasks, self.collisions = {}, {}
        for code, paths in files.items():
            if len(paths) > 1:
                self.collisions[code] = [b.rel(p) for p in paths]
                continue
            p = paths[0]
            text = T.read(p)
            try:
                fm = {k: T.fm_get(text, k) for k in ("status", "title", "owner", "priority",
                                                     "phase", "fr", "deps", "human_gate")}
            except T.Refused:
                continue
            title = (fm["title"] or "").strip().strip('"').strip("'")
            if title.startswith(code + ":"):
                title = title[len(code) + 1:].strip()
            span = T.section(text, "## Acceptance criteria")
            crit = re.findall(r"(?m)^- \[([ xX])\] (?!<)(.+)$", text[span[0]:span[1]]) if span else []
            gspan = T.section(text, "## Goal")
            goal = "-"
            if gspan:
                para = []
                for line in text[gspan[0]:gspan[1]].split("\n"):
                    s = line.strip()
                    if not s:
                        if para:
                            break
                        continue
                    if s.startswith("<!--") or s.startswith("<"):
                        continue
                    para.append(s)
                goal = " ".join(para) or "-"
            deps = [d for d in re.split(r"[,\s]+", fm["deps"] or "") if TASK_RE.match(d)]
            self.tasks[code] = {
                "code": code, "rel": b.rel(p), "status": fm["status"] or "Planned", "title": title,
                "owner": clean(fm["owner"]), "priority": clean(fm["priority"]),
                "phase": clean(fm["phase"]), "fr": clean(fm["fr"]), "deps": deps,
                "human_gate": (fm["human_gate"] or "").strip() or None, "goal": goal,
                "criteria": [(mark.lower() == "x", c.strip()) for mark, c in crit],
            }
        self.phases = {}
        if b.index.is_file():
            text = T.read(b.index)
            span = T.section(text, "## Phases")
            if span:
                for line in text[span[0]:span[1]].splitlines():
                    s = line.strip()
                    if not s.startswith("|"):
                        continue
                    cells = [c.strip() for c in s.strip("|").split("|")]
                    if len(cells) < 3 or cells[0].lower() == "phase" or set(cells[0]) <= set("-: "):
                        continue
                    num, goal, st = cells[0], cells[1], cells[-1]
                    if not re.match(r"^\S+$", num) or goal.startswith("<"):
                        continue
                    self.phases[num] = {"num": num, "goal": goal, "status": st,
                                        "closed": st.strip().lower() in DONE_WORDS}


def clean(v: str | None) -> str:
    v = (v or "").strip().strip('"').strip("'")
    return "-" if not v or v.startswith("<") else v


# -------------------------------------------------------------------------------- managed bodies

def parse_body(body: str) -> dict:
    """Split an issue body into marker, managed block and the people's tail (kept byte for byte)."""
    raw = body or ""
    lines = raw.split("\n")
    first = lines[0].rstrip("\r") if lines else ""
    mm = MARKER_RE.match(first)
    marker = None
    if mm:
        marker = {"repo": mm.group(1), "kind": mm.group(2), "id": mm.group(3),
                  "rev": int(mm.group(4)), "status": mm.group(5), "title": mm.group(6),
                  "body": mm.group(7), "closed": mm.group(8) == "1", "line": first}
    bi = next((i for i, l in enumerate(lines) if l.rstrip("\r") == BEGIN), None)
    ei = next((i for i, l in enumerate(lines) if bi is not None and i > bi
               and l.rstrip("\r") == END), None)
    if bi is not None and ei is not None:
        block = "\n".join(l.rstrip("\r") for l in lines[bi + 1:ei])
        tail = "".join("\n" + l for l in lines[ei + 1:])
        return {"marker": marker, "block": block, "tail": tail, "wrapped": True, "prev": ""}
    rest = lines[1:] if marker else lines
    prev = "\n".join(l for l in rest if l.rstrip("\r") not in (BEGIN, END)).strip("\n")
    return {"marker": marker, "block": prev, "tail": "", "wrapped": False, "prev": prev}


def marker_line(repo_id: str, kind: str, key: str, rev: int, base: dict) -> str:
    st = base.get("status") or "-" if kind == "task" else "-"
    return (f"<!-- harness-sync:v1 repo={repo_id} kind={kind} id={key} rev={rev} status={st} "
            f"title={base['title']} body={base['body']} closed={1 if base['closed'] else 0} -->")


def compose(marker: str, block: str, parsed: dict | None) -> str:
    if parsed and parsed["wrapped"]:
        tail = parsed["tail"]
    elif parsed and parsed["prev"].strip():
        tail = "\n\n" + parsed["prev"]
    else:
        tail = ""
    return f"{marker}\n{BEGIN}\n{block}\n{END}{tail}"


def strip_managed(body: str) -> str:
    keep = [l for l in (body or "").split("\n")
            if not MARKER_RE.match(l.rstrip("\r")) and l.rstrip("\r") not in (BEGIN, END)]
    return "\n".join(keep).strip("\n")


def note_line(kind: str, key: str, about: str, rev: int) -> str:
    return f"<!-- harness-sync:note kind={kind} id={key} about={about} rev={rev} -->"


# ------------------------------------------------------------------------------- the remote side

def norm_issue(n: dict, project_id: str | None, partial: bool = False) -> dict:
    item = None
    fields: dict[str, str | None] = {}
    for it in ((n.get("projectItems") or {}).get("nodes") or []):
        if (it.get("project") or {}).get("id") == project_id:
            item = {"id": it["id"], "archived": bool(it.get("isArchived"))}
            for v in ((it.get("fieldValues") or {}).get("nodes") or []):
                f = v.get("field") or {}
                if not f.get("name"):
                    continue
                if "name" in v and "optionId" in v:
                    fields[f["name"]] = v.get("name")
                elif "text" in v:
                    fields[f["name"]] = v.get("text")
    repo = n.get("repository") or {}
    return {
        "node": n["id"], "number": n.get("number"), "title": n.get("title") or "",
        "body": n.get("body") or "", "state": n.get("state") or "OPEN",
        "reason": n.get("stateReason"), "url": n.get("url") or "",
        "repo_id": repo.get("id"), "parent": (n.get("parent") or {}).get("id"),
        "labels": {l["name"]: l["id"] for l in ((n.get("labels") or {}).get("nodes") or [])},
        "assignees": [a["login"] for a in ((n.get("assignees") or {}).get("nodes") or [])],
        "blocked_by": {b["id"]: b.get("number") for b in ((n.get("blockedBy") or {}).get("nodes") or [])},
        "prs": [(p.get("number"), bool(p.get("merged")))
                for p in ((n.get("closedByPullRequestsReferences") or {}).get("nodes") or [])],
        "item": item, "fields": fields, "partial": partial or "blockedBy" not in n,
        "parsed": parse_body(n.get("body") or ""), "comments": None,
        "caps": {k: len(((n.get(k) or {}).get("nodes") or [])) for k in CAPS},
    }


class Remote:
    def __init__(self, gh: Gh, cfg: dict) -> None:
        self.gh, self.cfg = gh, cfg
        self.owner, self.name = cfg["repo"].split("/", 1)
        self.disc: dict = {}
        self.issues: dict[str, dict] = {}      # node -> issue
        self.deleted: set[str] = set()
        self.remaining = None

    def discover(self) -> None:
        cfg = self.cfg
        d = self.gh.graphql(Q_DISCOVER, {"login": cfg["owner"], "number": int(cfg["project"]),
                                         "owner": self.owner, "name": self.name},
                            allow_not_found=True)
        data = d.get("data") or {}
        repo = data.get("repository")
        holder = data.get("organization") if cfg.get("owner_type") == "organization" else data.get("user")
        holder = holder or data.get("user") or data.get("organization") or {}
        proj = holder.get("projectV2")
        need = "run `gh-sync.py setup`"
        if not repo:
            raise SyncError(f"repository {cfg['repo']} not found or not visible to this login", 2)
        if repo.get("viewerPermission") not in ("WRITE", "MAINTAIN", "ADMIN"):
            raise SyncError(f"this login cannot write issues in {cfg['repo']} "
                            f"(permission {repo.get('viewerPermission')})", 2)
        if not repo.get("hasIssuesEnabled"):
            raise SyncError(f"issues are disabled in {cfg['repo']}", 2)
        if not proj:
            raise SyncError(f"project {cfg['project']} of {cfg['owner']} not found: {need}", 2)
        if proj.get("closed"):
            raise SyncError(f"project {cfg['project']} is closed: reopen it or {need}", 2)
        if not proj.get("viewerCanUpdate"):
            raise SyncError(f"this login cannot update project {cfg['project']}", 2)
        fields = {f["name"]: f for f in proj["fields"]["nodes"] if f.get("name")}
        out_fields = {}
        for key, typ in FIELD_TYPES.items():
            name = cfg["fields"][key]
            f = fields.get(name)
            if not f or f.get("dataType") != typ:
                raise SyncError(f"project field `{name}` ({typ}) is missing: {need}", 2)
            out_fields[key] = {"id": f["id"], "name": name,
                               "options": {o["name"]: o["id"] for o in f.get("options") or []}}
        for st, opt in cfg["status_options"].items():
            if opt not in out_fields["status"]["options"]:
                raise SyncError(f"Status option `{opt}` (for {st}) is missing: {need}", 2)
        for p in PRIORITIES:
            if p not in out_fields["priority"]["options"]:
                raise SyncError(f"Priority option `{p}` is missing: {need}", 2)
        labels = {l["name"]: l["id"] for l in repo["labels"]["nodes"]}
        for lab in cfg["labels"].values():
            if lab not in labels:
                raise SyncError(f"label `{lab}` is missing in {cfg['repo']}: {need}", 2)
        self.disc = {"repo_id": repo["id"], "project_id": proj["id"], "fields": out_fields,
                     "labels": labels, "nfields": len(fields),
                     "branch": (repo.get("defaultBranchRef") or {}).get("name") or "main",
                     "viewer": (data.get("viewer") or {}).get("login")}
        self.opt2state = {v: k for k, v in cfg["status_options"].items()}

    def read(self) -> None:
        wide = self.disc["nfields"] > 20
        n = READ_PAGE // 2 if wide else READ_PAGE
        after, seen_cursors = None, set()
        labs = [self.cfg["labels"]["task"], self.cfg["labels"]["phase"]]
        for _ in range(1000):
            d = self.gh.graphql(Q_READ, {"owner": self.owner, "name": self.name, "labels": labs,
                                         "after": after, "n": n, "fv": 50 if wide else 20})
            data = d.get("data") or {}
            rl = data.get("rateLimit") or {}
            if "remaining" in rl:
                self.remaining = rl["remaining"]
            iss = ((data.get("repository") or {}).get("issues")) or {}
            for node in iss.get("nodes") or []:
                ni = norm_issue(node, self.disc["project_id"])
                ni["repo_id"] = self.disc["repo_id"]
                if any(ni["caps"][k] >= cap for k, cap in CAPS.items()):
                    self.widen(ni)
                self.issues[ni["node"]] = ni
            info = iss.get("pageInfo") or {}
            if not info.get("hasNextPage"):
                return
            after = info.get("endCursor")
            if not after or after in seen_cursors:
                raise SyncError("Read pagination did not advance; refusing to loop")
            seen_cursors.add(after)
        raise SyncError("Read did not finish within 1000 pages")

    def widen(self, ni: dict) -> None:
        d = self.gh.graphql(Q_WIDE, {"id": ni["node"]})
        n = (d.get("data") or {}).get("node") or {}
        if n:
            ni["labels"] = {l["name"]: l["id"] for l in n["labels"]["nodes"]}
            ni["assignees"] = [a["login"] for a in n["assignees"]["nodes"]]
            ni["blocked_by"] = {b["id"]: b.get("number") for b in n["blockedBy"]["nodes"]}

    def resolve(self, nodes: list[str]) -> None:
        todo = [n for n in nodes if n and n not in self.issues and n not in self.deleted]
        for i in range(0, len(todo), RESOLVE_BATCH):
            chunk = todo[i:i + RESOLVE_BATCH]
            d = self.gh.graphql(Q_RESOLVE, {"ids": chunk}, allow_not_found=True)
            got = (d.get("data") or {}).get("nodes") or []
            for nid, node in zip(chunk, got + [None] * (len(chunk) - len(got))):
                if not node or node.get("__typename") not in (None, "Issue"):
                    self.deleted.add(nid)
                    continue
                ni = norm_issue(node, self.disc["project_id"], partial=True)
                self.issues[nid] = ni

    def notes(self, issue: dict) -> list[str]:
        if issue.get("comments") is None:
            d = self.gh.graphql(Q_NOTES, {"id": issue["node"]})
            nodes = ((((d.get("data") or {}).get("node") or {}).get("comments") or {})
                     .get("nodes") or [])
            issue["comments"] = [c.get("body") or "" for c in nodes]
        return issue["comments"]


# -------------------------------------------------------------------------------------- reporting

class Report:
    def __init__(self) -> None:
        self.rows: list[tuple] = []
        self.counts = {"push": 0, "pull": 0, "conflict": 0, "reject": 0, "queued": 0}
        self.findings: list[dict] = []
        self.exit1 = False
        self.seq = 0

    def _add(self, key: str, line: str) -> None:
        self.seq += 1
        self.rows.append((code_num(key) if key else (3, 0, ""), self.seq, line))

    def push(self, key: str, field: str, text: str, number=None) -> None:
        self.counts["push"] += 1
        self._add(key, f"push  {key:<9} {field:<8} {text}" + (f"  (#{number})" if number else ""))

    def pull(self, key: str, field: str, text: str, number=None) -> None:
        self.counts["pull"] += 1
        self._add(key, f"pull  {key:<9} {field:<8} {text}" + (f"  (#{number})" if number else ""))

    def conflict(self, key: str, field: str, text: str) -> None:
        self.counts["conflict"] += 1
        self.exit1 = True
        self._add(key, f"CONFLICT {key} {field}  {text}")

    def reject(self, key: str, field: str, text: str) -> None:
        self.counts["reject"] += 1
        self.exit1 = True
        self._add(key, f"REJECT   {key} {field}  {text}")

    def info(self, key: str, text: str) -> None:
        self._add(key, f"info  {text}")

    def finding(self, name: str, key: str, text: str) -> None:
        self.findings.append({"finding": name, "key": key, "text": text})
        if name in EXIT1_FINDINGS:
            self.exit1 = True
        self._add(key, f"finding {name} {key}: {text}")

    def lines(self) -> list[str]:
        return [r[2] for r in sorted(self.rows, key=lambda r: (r[0], r[1]))]

    def summary(self) -> str:
        c = self.counts
        return (f"summary: {c['push']} push, {c['pull']} pull, {c['conflict']} conflict, "
                f"{c['reject']} reject, {c['queued']} queued")

    def emit(self) -> None:
        for line in self.lines():
            say(line)
        say(self.summary())


# ----------------------------------------------------------------------------------- predicates

def still_wanted(op: dict, want: dict | None) -> bool:
    """False when the repo no longer asks for `op` (status moved on, task gone): drop it."""
    if want is None or not want.get("exists"):
        return op["op"] == "strip_marker"
    o, a = op["op"], op["args"]
    if o == "create_issue":
        return True
    if o == "set_status":
        return want.get("status") == a.get("status")
    if o == "set_field":
        return (want.get("fields") or {}).get(a.get("field"), "\0") == a.get("value")
    if o == "close":
        return want.get("closed") is True
    if o == "reopen":
        return want.get("closed") is False
    if o == "add_label":
        return a.get("label") in want.get("labels_on", ())
    if o == "remove_label":
        return a.get("label") in want.get("labels_off", ())
    if o == "set_parent":
        return want.get("parent") == a.get("parent")
    if o == "add_blocked_by":
        return a.get("dep") in want.get("deps", ())
    if o == "remove_blocked_by":
        return a.get("dep") not in want.get("deps", ())
    return True


def already_true(op: dict, R: dict | None, node_of, field_names: dict, option_of) -> bool:
    """True when GitHub already shows what `op` would make it show: drop it, send nothing."""
    o, a = op["op"], op["args"]
    if o == "create_issue":
        return R is not None
    if R is None:
        return False
    if o == "add_item":
        return R["item"] is not None
    if o == "set_status":
        return R["item"] is not None and R["fields"].get(field_names["status"]) == option_of(a["status"])
    if o == "set_field":
        cur = R["fields"].get(field_names[a["field"]])
        return R["item"] is not None and (cur or None) == (a["value"] or None)
    if o == "close":
        return R["state"] == "CLOSED" and (a.get("reason") != "NOT_PLANNED" or R["reason"] == "NOT_PLANNED")
    if o == "reopen":
        return R["state"] == "OPEN"
    if o == "add_label":
        return a["label"] in R["labels"]
    if o == "remove_label":
        return a["label"] not in R["labels"]
    if o == "set_parent":
        return R["parent"] is not None and R["parent"] == node_of(a["parent"])
    if o == "add_blocked_by":
        return node_of(a["dep"]) in R["blocked_by"]
    if o == "remove_blocked_by":
        return node_of(a["dep"]) not in R["blocked_by"]
    if o == "update_issue":
        p = R["parsed"]
        return (R["title"] == a["title"] and p["wrapped"] and h12(p["block"]) == a["block"]
                and (p["marker"] or {}).get("line") == a["marker"])
    if o == "comment":
        line = note_line(a["kind"], op["key"], a["about"], a["rev"])
        return any((c or "").replace("\r\n", "\n").split("\n", 1)[0] == line
                   for c in (R.get("comments") or []))
    if o == "strip_marker":
        return R["parsed"]["marker"] is None and BEGIN not in R["body"]
    return False


# ---------------------------------------------------------------------------------------- engine

class Sync:
    def __init__(self, root: pathlib.Path, gh: Gh, mode: str, dry_run: bool = False) -> None:
        self.root, self.mode = root, mode
        self.T = load_task_module()
        self.cfg = load_config(root)
        self.map = load_map(root)
        self.write = not dry_run and mode != "plan"
        self.gh = gh if self.write else DryRun(gh)
        self.outbox = Outbox(root, self.write)
        self.rep = Report()
        self.main_rep = self.rep
        self._once: set = set()
        self.local = Local(root, self.T)
        self.remote = Remote(self.gh, self.cfg)
        self.pull_results: dict[tuple, tuple] = {}
        self.pulls: list[dict] = []
        self.ctx: dict[str, dict] = {}
        self.want: dict[str, dict] = {}
        self.recreate: set[str] = set()
        self.readd: set[str] = set()
        self.held: set[str] = set()
        self.stopped: SyncError | None = None

    def once(self, kind: str, *args) -> None:
        """A message about a planning side effect (an adoption, a flag written to the map): the
        planner runs twice in `sync`, the message is printed once, in the real report."""
        if (kind, args) not in self._once:
            self._once.add((kind, args))
            getattr(self.main_rep, kind)(*args)

    # ------------------------------------------------------------------ map access
    @staticmethod
    def is_phase(key: str) -> bool:
        return key.startswith("PHASE-")

    def entry(self, key: str) -> dict | None:
        if self.is_phase(key):
            return self.map["phases"].get(key[6:])
        return self.map["tasks"].get(key)

    def set_entry(self, key: str, e: dict | None) -> None:
        bucket = self.map["phases"] if self.is_phase(key) else self.map["tasks"]
        k = key[6:] if self.is_phase(key) else key
        if e is None:
            bucket.pop(k, None)
        else:
            bucket[k] = e
        self.save_map()

    def save_map(self) -> None:
        if self.write:
            self.map["repo_id"] = self.remote.disc.get("repo_id") or self.map.get("repo_id")
            self.map["project_id"] = self.remote.disc.get("project_id") or self.map.get("project_id")
            write_atomic(self.root / MAP_REL, dump_map(self.map))

    def node_of(self, key: str) -> str | None:
        e = self.entry(key)
        return e["node"] if e else None

    def issue_of(self, key: str) -> dict | None:
        n = self.node_of(key)
        return self.remote.issues.get(n) if n else None

    def option_of(self, state: str) -> str:
        return self.cfg["status_options"][state]

    def field_names(self) -> dict:
        return self.cfg["fields"]

    # ------------------------------------------------------------------ rendering
    def dep_ref(self, code: str) -> str:
        e = self.map["tasks"].get(code)
        return f"#{e['issue']} ({code})" if e and e.get("issue") else code

    def url(self, rel: str) -> str:
        return f"https://github.com/{self.cfg['repo']}/blob/HEAD/{urllib.parse.quote(rel)}"

    def render_task(self, L: dict) -> str:
        crit = "\n".join(f"- [{'x' if done else ' '}] {text}" for done, text in L["criteria"])
        deps = ", ".join(self.dep_ref(d) for d in L["deps"]) or "-"
        return (f"**Goal:** {L['goal']}\n\n### Acceptance criteria\n\n{crit or '- (none recorded)'}\n\n"
                f"**Owner seat:** {L['owner']} | **Priority:** {L['priority']} | "
                f"**Phase:** {L['phase']} | **FR:** {L['fr']} | **Depends on:** {deps}\n\n"
                f"Task file: [{L['rel']}]({self.url(L['rel'])})")

    def render_phase(self, P: dict) -> str:
        rel = "docs/tasks/master-plan.md"
        return f"{P['goal']}\n\nBoard: [{rel}]({self.url(rel)})"

    def block_for(self, key: str) -> str | None:
        if self.is_phase(key):
            P = self.local.phases.get(key[6:])
            return self.render_phase(P) if P else None
        L = self.local.tasks.get(key)
        return self.render_task(L) if L else None

    def title_for(self, key: str) -> str | None:
        if self.is_phase(key):
            P = self.local.phases.get(key[6:])
            return f"Phase {P['num']}: {P['goal']}" if P else None
        L = self.local.tasks.get(key)
        return f"{key}: {L['title']}" if L else None

    # ------------------------------------------------------------------ reading
    def load_remote(self) -> None:
        self.remote.discover()
        self.remote.read()
        nodes = [e["node"] for b in ("phases", "tasks") for e in self.map[b].values() if e.get("node")]
        self.remote.resolve(nodes)
        repo_id = self.remote.disc["repo_id"]
        self.markers: dict[str, list[dict]] = {}
        labs = self.cfg["labels"]
        for iss in sorted(self.remote.issues.values(), key=lambda i: i["number"] or 0):
            mk = iss["parsed"]["marker"]
            if mk and mk["repo"] != repo_id:
                self.rep.finding("foreign-marker", f"#{iss['number']}",
                                 f"carries a marker of another repository ({mk['repo']}); ignored")
                continue
            if mk:
                self.markers.setdefault(mk["id"], []).append(iss)
            elif iss["repo_id"] in (None, repo_id) and not self.managed_node(iss["node"]):
                for lab in (labs["task"], labs["phase"]):
                    if lab in iss["labels"]:
                        tail = (f" Register it with /new-task (requested_by: issue #{iss['number']})"
                                if lab == labs["task"] else "")
                        self.rep.info("", f"#{iss['number']} has label {lab} and no marker: not "
                                          f"managed.{tail}")
                        break

    def managed_node(self, node: str) -> bool:
        return any(e.get("node") == node for b in ("phases", "tasks") for e in self.map[b].values())

    def bind(self, key: str) -> tuple[dict | None, str]:
        """-> (remote issue, how): ok | deleted | moved | adopt | none."""
        e = self.entry(key)
        cands = self.markers.get(key, [])
        if len(cands) > 1:
            self.rep.finding("duplicate-marker", key, "issues " + ", ".join(f"#{c['number']}" for c in cands)
                             + f" carry the same marker; #{cands[0]['number']} is managed, the others "
                             "are left alone - unlink or close them by hand")
        mk = cands[0] if cands else None
        if e:
            node = e.get("node")
            iss = self.remote.issues.get(node)
            if iss is None or node in self.remote.deleted:
                if mk and mk["node"] != node:
                    return mk, "adopt"
                return None, "deleted"
            if iss["repo_id"] and iss["repo_id"] != self.remote.disc["repo_id"]:
                return iss, "moved"
            return iss, "ok"
        if mk:
            return mk, "adopt"
        return None, "none"

    # ------------------------------------------------------------------ base (section 4.4)
    def pick_base(self, key: str, e: dict, R: dict) -> tuple[dict, int, bool]:
        """-> (base, rev, entry rewritten from the marker)."""
        mk = R["parsed"]["marker"]
        if mk and mk["id"] != key:
            mk = None
        base = e.get("base") or {}
        m = int(e.get("rev") or 0)
        if mk is None:
            self.rep.finding("marker-missing", key, f"#{R['number']} lost its marker; it is "
                             "restored at the next push")
            return base, m, False
        if mk["rev"] > m:
            return self.base_from_marker(key, mk, base, R), mk["rev"], True
        if mk["rev"] < m:
            return base, m, False
        same = all(base.get(k) == mk[k] for k in ("title", "body", "closed")) and \
            (self.is_phase(key) or base.get("status") == mk["status"])
        if not same:
            self.rep.finding("base-mismatch", key, f"map and marker of #{R['number']} share rev {m} "
                             "but disagree; the map is used")
        return base, m, False

    @staticmethod
    def behind(L: dict, old: dict, new: dict) -> list[str]:
        """Fields GitHub changed that this checkout has not received: the repo still equals the
        stale map's base and the marker's base differs."""
        out = []
        if old.get("title") and h12(L["title"]) == old["title"] != new.get("title"):
            out.append("title")
        if old.get("status") and L["status"] == old["status"] != new.get("status"):
            out.append("status")
        return out

    def base_from_marker(self, key: str, mk: dict, old: dict, R: dict) -> dict:
        b = {"title": mk["title"], "body": mk["body"], "closed": mk["closed"]}
        if not self.is_phase(key):
            text = R["title"][len(key) + 2:] if R["title"].startswith(key + ": ") else R["title"]
            b["status"] = mk["status"] if mk["status"] in STATES else None
            b["title_text"] = (old.get("title_text") if old.get("title") == mk["title"]
                               else text if h12(text) == mk["title"] else None)
            b["close_reason"] = R["reason"] if (R["state"] == "CLOSED") == mk["closed"] and mk["closed"] else None
        return b

    # ------------------------------------------------------------------ planning
    def plan_all(self, report: Report) -> list[dict]:
        saved, self.rep = self.rep, report
        try:
            keys = set()
            keys |= {f"PHASE-{n}" for n in self.local.phases}
            keys |= {f"PHASE-{n}" for n in self.map["phases"]}
            keys |= set(self.local.tasks) | set(self.map["tasks"]) | set(self.local.collisions)
            keys |= {k for k in self.markers}
            ops: list[dict] = []
            self.phase_children = {}
            for code in sorted(self.local.tasks, key=code_num):
                ph = self.local.tasks[code]["phase"]
                if ph != "-":
                    self.phase_children.setdefault(ph, []).append(code)
            for ph, kids in self.phase_children.items():
                if len(kids) > PHASE_SUB_CAP and ph in self.local.phases:
                    self.rep.finding("phase-overflow", f"PHASE-{ph}", f"{len(kids)} tasks; GitHub "
                                     f"holds {PHASE_SUB_CAP} sub-issues per parent, the rest are "
                                     "left unparented")
            for key in sorted(keys, key=code_num):
                ops += self.plan_entity(key)
            return ops
        finally:
            self.rep = saved

    def plan_entity(self, key: str) -> list[dict]:
        phase = self.is_phase(key)
        if not phase and key in self.local.collisions:
            self.rep.finding("task-collision", key, "several files claim this code: "
                             + ", ".join(self.local.collisions[key]) + "; skipped")
            return []
        L = self.local.phases.get(key[6:]) if phase else self.local.tasks.get(key)
        e = self.entry(key)
        R, how = self.bind(key)
        self.want[key] = {"exists": L is not None, "linked": e is not None or how == "adopt"}
        if L is None:
            if e is None:
                if R is not None:
                    self.rep.finding("orphan-marker", key, f"#{R['number']} carries the marker of a "
                                     "task this repo does not have; not adopted")
                return []
            if how == "deleted":
                self.once("info", key, f"{key}: task file and issue both gone; map entry dropped")
                if self.write and self.mode != "pull":
                    self.set_entry(key, None)
                return []
            fix = f"restore the {'phase row' if phase else 'task file'} or `gh-sync.py unlink {key} --close`"
            self.rep.finding("local-missing", key, f"the issue #{e.get('issue')} exists but the "
                             f"{'phase row' if phase else 'task file'} does not; fix: {fix}")
            return []
        if key in self.recreate and how == "deleted":
            self.once("info", key, f"{key}: recreating the deleted issue #{e.get('issue')}")
            if self.write:
                self.set_entry(key, None)
            e, R, how = None, None, "none"
            self.want[key]["linked"] = False
        if how == "deleted":
            self.rep.finding("remote-deleted", key, f"issue #{e.get('issue')} no longer exists; fix: "
                             f"`gh-sync.py push --recreate {key}` or `gh-sync.py unlink {key}`")
            return []
        if how == "moved":
            self.rep.finding("remote-moved", key, f"issue #{e.get('issue')} now lives in another "
                             f"repository; fix: `gh-sync.py unlink {key}`")
            return []
        if e is None and R is None:
            return self.plan_create(key, L)
        if how == "adopt":
            mk = R["parsed"]["marker"]
            e = {"issue": R["number"], "node": R["node"], "item": (R["item"] or {}).get("id"),
                 "rev": mk["rev"], "base": self.base_from_marker(key, mk, {}, R)}
            self.once("info", key, f"{key}: adopted #{R['number']} by its marker")
            if self.write and self.mode != "pull":
                self.set_entry(key, e)
        return self.plan_existing(key, L, e, R)

    # -- creation (X2)
    def plan_create(self, key: str, L: dict) -> list[dict]:
        phase = self.is_phase(key)
        title = self.title_for(key)
        self.rep.push(key, "create", f"\"{title}\"")
        ops = [make_op("create_issue", key, nonce=secrets.token_hex(4)), make_op("add_item", key)]
        want = self.want[key]
        want.update(fields={}, labels_on=set(), labels_off=set(), deps=set())
        fields = {"task_id": key}
        if phase:
            closed = L["closed"]
            status = None
        else:
            status = L["status"]
            want["status"] = status
            ops.append(make_op("set_status", key, status=status))
            if L["priority"] in PRIORITIES:
                fields["priority"] = L["priority"]
            fields["owner_seat"] = None if L["owner"] == "-" else L["owner"]
            closed = status == "Done"
            parent = self.parent_key(key, L)
            want["parent"] = parent
            if parent:
                ops.append(make_op("set_parent", key, parent=parent))
            deps = {d for d in L["deps"] if d in self.local.tasks}
            want["deps"] = deps
            for d in sorted(deps, key=code_num):
                ops.append(make_op("add_blocked_by", key, dep=d))
            if L["human_gate"]:
                want["labels_on"].add(self.cfg["labels"]["human_gate"])
            if L["deps"]:
                ops.append(make_op("update_issue", key, title=title, block="", marker="deps"))
        for f, v in fields.items():
            if v is not None:
                ops.append(make_op("set_field", key, field=f, value=v))
        want["fields"] = fields
        want["closed"] = closed
        if closed:
            ops.append(make_op("close", key, reason="COMPLETED"))
            ops.append(make_op("update_issue", key, title=title, block="", marker="closed"))
        self.ctx[key] = {"status": status, "touch_status": True, "title_pending": False,
                         "status_pending": False, "base": None, "rev": 0}
        return ops

    def parent_key(self, key: str, L: dict) -> str | None:
        ph = L["phase"]
        if ph == "-" or ph not in self.local.phases:
            return None
        kids = self.phase_children.get(ph, [])
        if key in kids and kids.index(key) >= PHASE_SUB_CAP:
            return None
        return f"PHASE-{ph}"

    # -- an issue that exists
    def plan_existing(self, key: str, L: dict, e: dict, R: dict) -> list[dict]:
        phase = self.is_phase(key)
        e = copy.deepcopy(e)
        base, rev, rewritten = self.pick_base(key, e, R)
        if rewritten and not phase:
            behind = self.behind(L, e.get("base") or {}, base)
            if behind:
                # The marker moved on and this checkout still holds what the stale map holds: the
                # change was pulled on another branch - the board PR - that has not merged. Pushing
                # the old value back would undo it, so the task waits for that PR.
                self.held.add(key)
                self.once("info", key, f"{key}: #{R['number']} has a {' and '.join(behind)} change "
                          f"from GitHub that waits in a board PR not merged yet (marker rev {rev}, "
                          f"map rev {int(e.get('rev') or 0)}); left alone until it merges. No such "
                          "PR? `gh-sync.py pull --rebuild-map`")
                return []
        entry_changed = rewritten
        if rewritten:
            e["rev"], e["base"] = rev, base
        ops: list[dict] = []
        want = self.want[key]
        want.update(fields={}, labels_on=set(), labels_off=set(), deps=set())
        labs = self.cfg["labels"]
        # project item (X6, X7)
        item = R["item"]
        if item is None and e.get("item") and not e.get("removed"):
            self.once("finding", "item-removed", key, f"#{R['number']} was removed from the project; it "
                             f"is not re-added. Fix: `gh-sync.py push --readd {key}`")
            e["item"], e["removed"] = None, True
            entry_changed = True
        if key in self.readd and e.get("removed"):
            e.pop("removed", None)
            entry_changed = True
        if item is not None and e.get("item") != item["id"]:
            e["item"] = item["id"]
            e.pop("removed", None)
            entry_changed = True
        add_item = item is None and not e.get("removed")
        if add_item:
            ops.append(make_op("add_item", key))
        if item is not None and item["archived"]:
            if not e.get("archived"):
                self.once("info", key, f"{key}: #{R['number']} is archived on the project; its fields "
                          "are no longer written")
                e["archived"] = True
                entry_changed = True
        elif e.get("archived"):
            e.pop("archived", None)
            entry_changed = True
        can_fields = (item is not None and not item["archived"]) or add_item
        ctx = {"status": None, "touch_status": False, "title_pending": False,
               "status_pending": False, "base": base, "rev": rev, "add_item": add_item,
               "archived": bool(item and item["archived"])}
        self.ctx[key] = ctx
        # labels: ours are one-way (X15)
        kind_label = labs["phase"] if phase else labs["task"]
        want["labels_on"].add(kind_label)
        if kind_label not in R["labels"]:
            ops.append(make_op("add_label", key, label=kind_label))
            self.rep.push(key, "label", f"{kind_label} restored", R["number"])
        fields = {"task_id": key}
        if phase:
            closed = L["closed"]
            if (R["state"] == "CLOSED") != closed:
                ops.append(make_op("close", key, reason="COMPLETED") if closed else make_op("reopen", key))
                self.rep.push(key, "state", "closed" if closed else "reopened", R["number"])
            want["closed"] = closed
            ops += self.plan_title_phase(key, L, base, R)
        else:
            ops += self.plan_status(key, L, base, R, item, can_fields, ctx)
            ops += self.plan_title_task(key, L, base, R, ctx)
            if L["priority"] in PRIORITIES:
                fields["priority"] = L["priority"]
            fields["owner_seat"] = None if L["owner"] == "-" else L["owner"]
            hg = labs["human_gate"]
            if L["human_gate"]:
                want["labels_on"].add(hg)
                if hg not in R["labels"]:
                    ops.append(make_op("add_label", key, label=hg))
                    self.rep.push(key, "label", f"{hg} added", R["number"])
            else:
                want["labels_off"].add(hg)
                if hg in R["labels"]:
                    ops.append(make_op("remove_label", key, label=hg))
                    self.rep.push(key, "label", f"{hg} removed", R["number"])
            parent = self.parent_key(key, L)
            want["parent"] = parent
            if parent and (R["parent"] is None or R["parent"] != self.node_of(parent)):
                ops.append(make_op("set_parent", key, parent=parent))
                self.rep.push(key, "parent", parent, R["number"])
            deps = {d for d in L["deps"] if d in self.local.tasks}
            want["deps"] = deps
            if not R["partial"]:
                managed = {en["node"]: c for c, en in self.map["tasks"].items() if en.get("node")}
                for d in sorted(deps, key=code_num):
                    dn = self.node_of(d)
                    if dn is None or dn not in R["blocked_by"]:
                        ops.append(make_op("add_blocked_by", key, dep=d))
                        self.rep.push(key, "deps", f"blocked by {d}", R["number"])
                for bn in sorted(R["blocked_by"]):
                    c = managed.get(bn)
                    if c and c not in deps:
                        ops.append(make_op("remove_blocked_by", key, dep=c))
                        self.rep.push(key, "deps", f"no longer blocked by {c}", R["number"])
        want["fields"] = fields
        if can_fields:
            names = self.field_names()
            for f, v in fields.items():
                cur = None if add_item else R["fields"].get(names[f])
                if (cur or None) != (v or None):
                    ops.append(make_op("set_field", key, field=f, value=v))
                    if not add_item and f != "task_id":
                        self.rep.push(key, f.replace("_seat", ""), f"{cur or '-'} -> {v or '-'}", R["number"])
        # body (section 6.3) and the marker
        block = self.block_for(key)
        lb = h12(block)
        p = R["parsed"]
        if not p["wrapped"]:
            self.rep.info(key, f"{key}: #{R['number']} lost its managed-block markers; re-wrapped, the "
                          "previous body kept below them")
        elif h12(p["block"]) != base.get("body"):
            only_ticks = re.sub(r"(?m)^- \[[xX]\]", "- [ ]", p["block"]) == \
                re.sub(r"(?m)^- \[[xX]\]", "- [ ]", block)
            self.rep.conflict(key, "body", "edited on GitHub inside the managed block - overwritten"
                              + ("; tick criteria in the task file, not on the issue" if only_ticks else ""))
        elif lb != base.get("body"):
            self.rep.push(key, "body", "managed block updated", R["number"])
        new_base = self.predict_base(key, base, ctx, R, lb)
        new_rev = rev + (1 if self.base_moved(key, base, new_base) else 0)
        title = R["title"] if ctx["title_pending"] else self.title_for(key)
        mline = marker_line(self.remote.disc["repo_id"], "phase" if phase else "task", key, new_rev, new_base)
        up = make_op("update_issue", key, title=title, block=lb, marker=mline)
        if not already_true(up, R, self.node_of, self.field_names(), self.option_of):
            ops.append(up)
        if self.write and entry_changed and self.mode != "pull":
            self.set_entry(key, e)
        ctx["entry"] = e
        return ops

    def base_moved(self, key: str, old: dict, new: dict) -> bool:
        keys = ("title", "body", "closed") if self.is_phase(key) else ("status", "title", "body", "closed")
        return any(old.get(k) != new.get(k) for k in keys)

    def predict_base(self, key: str, base: dict, ctx: dict, R: dict, lb: str) -> dict:
        if self.is_phase(key):
            P = self.local.phases[key[6:]]
            return {"title": h12(self.title_for(key)), "body": lb, "closed": P["closed"]}
        L = self.local.tasks[key]
        nb = dict(base)
        nb["body"] = lb
        if not ctx["title_pending"]:
            nb["title_text"], nb["title"] = L["title"], h12(L["title"])
        if not ctx["status_pending"]:
            T = ctx["status"]
            nb["status"] = T
            closed, reason = predict_state(T, R["state"], R["reason"]) if ctx["touch_status"] \
                else (R["state"] == "CLOSED", R["reason"] if R["state"] == "CLOSED" else None)
            nb["closed"], nb["close_reason"] = closed, reason
        if R["item"] is not None or ctx.get("add_item"):
            cur = R["fields"].get(self.field_names()["status"]) if R["item"] is not None else None
            nb["option"] = self.option_of(ctx["status"]) if ctx["touch_status"] and \
                not ctx["status_pending"] and not ctx.get("archived") else cur
        return nb

    # -- status (section 6.1)
    def plan_status(self, key: str, L: dict, base: dict, R: dict, item, can_fields: bool,
                    ctx: dict) -> list[dict]:
        names = self.field_names()
        B = base.get("status")
        Lst = L["status"]
        if item is None:
            S = "none"
        else:
            opt = R["fields"].get(names["status"])
            S = self.remote.opt2state.get(opt) if opt is not None else "empty"
            if S is None:
                S = "unmapped"
        opt_changed = None
        if item is not None and "option" in base:
            opt_changed = R["fields"].get(names["status"]) != base["option"]
        Rs, sig = derive_status(B, bool(base.get("closed")), R["state"], R["reason"], S, opt_changed)
        if sig:
            self.rep.finding(sig, key, f"#{R['number']} was closed and its Status set to {S}; "
                             f"{S} is used")
        winner = self.cfg.get("status_winner", "repo")
        n = R["number"]
        res = self.pull_results.get((key, "status"))
        T, touch_option, comment = Lst, True, None
        if B is None:                                                   # S12
            if Rs in STATES and Lst == Rs:
                T = Lst
            else:
                self.rep.push(key, "status", f"-> {Lst}", n)
        elif Rs == "reopened":
            if B == "Done" and Lst == B:                                # S10
                T = "Done"
                self.rep.reject(key, "status", f"github=reopened refused: {key} is Done in the repo "
                                "-> GitHub reset, comment")
                comment = ("reject", "reopened", f"Reopened on GitHub; {key} is Done in the repo - "
                           f"`task.py move {key} Active` resumes it. The issue was closed again.")
            elif Lst == B:
                T = B
            elif Lst == "Done":
                self.rep.conflict(key, "status", f"repo={Lst} github=reopened base={B} -> repo wins, GitHub reset")
                comment = ("conflict", Lst, self.conflict_text(key, Lst, "reopened", B))
            else:
                self.rep.push(key, "status", f"{B} -> {Lst}", n)
        elif Rs == "unmapped":
            if Lst == B:                                                # S8
                T, touch_option = B, False
                self.rep.finding("unmapped-status", key, f"#{n} has a Status option that maps to no "
                                 "state; left as it is")
            else:                                                       # S9
                self.rep.push(key, "status", f"{B} -> {Lst}", n)
                self.rep.info(key, f"{key}: its unmapped Status option was replaced")
        elif Lst == B and Rs == B:                                      # S1
            T = B
        elif Lst != B and Rs == B:                                      # S2
            self.rep.push(key, "status", f"{B} -> {Lst}", n)
        elif Lst == B:                                                  # S3 / S4
            if res and res[0] == "refused":
                T = B
                comment = ("reject", Rs, f"GitHub moved this issue to {Rs}, but the repo refused "
                           f"it: {res[1]}. Status was set back to {B}; change it in the repo with "
                           f"`task.py move {key} <state>`.")
            else:
                self.request_pull(key, "status", Rs, L, R, B)
                ctx.update(status=B, status_pending=True)
                return []
        elif Lst == Rs:                                                 # S5
            T = Lst
            self.rep.info(key, f"{key}: status {Lst} on both sides; base updated")
        elif winner == "github" and not (res and res[0] == "refused"):  # S7
            self.request_pull(key, "status", Rs, L, R, B, conflict=True)
            ctx.update(status=B, status_pending=True)
            return []
        else:                                                           # S6 (and S7 refused)
            if not res:
                self.rep.conflict(key, "status", f"repo={Lst} github={Rs} base={B} -> repo wins, GitHub reset")
            comment = ("conflict", Lst, self.conflict_text(key, Lst, Rs, B))
        ctx.update(status=T, touch_status=True)
        self.want[key]["status"] = T
        ops = []
        if touch_option and can_fields:
            if item is None or R["fields"].get(names["status"]) != self.option_of(T):
                ops.append(make_op("set_status", key, status=T))
        elif not touch_option:
            self.want[key]["status"] = None
        closed, _ = predict_state(T, R["state"], R["reason"])
        self.want[key]["closed"] = closed
        if closed and R["state"] != "CLOSED":
            ops.append(make_op("close", key, reason="COMPLETED"))
        elif not closed and R["state"] == "CLOSED":
            ops.append(make_op("reopen", key))
        if comment:
            ops.append(make_op("comment", key, kind=comment[0], about=comment[1],
                               rev=int(ctx["rev"]), text=comment[2]))
        return ops

    def conflict_text(self, key: str, Lst: str, Rs: str, B: str) -> str:
        return (f"Status changed on both sides since the last sync: the repo says {Lst}, GitHub said "
                f"{Rs} (last agreed: {B}). The repo wins, so Status was set back to {Lst}. Change "
                f"it in the repo with `task.py move {key} <state>`.")

    def request_pull(self, key: str, field: str, value: str, L: dict, R: dict, B,
                     conflict: bool = False) -> None:
        n = R["number"]
        if field == "status":
            if value == "Blocked":
                note = (f"moved to Blocked on GitHub (issue #{n}); the blocker and who clears it are "
                        "in the issue discussion")
            elif value == "Pending":
                note = (f"closed as not planned on GitHub (issue #{n})"
                        if R["state"] == "CLOSED" else f"parked on GitHub (issue #{n})")
            elif value == "Done":
                pr = next((p for p, merged in R["prs"] if merged), None)
                note = (f"closed on GitHub (issue #{n})" if R["state"] == "CLOSED"
                        else f"moved to Done on GitHub (issue #{n})") + (f", PR #{pr}" if pr else "")
            else:
                note = f"moved to {value} on GitHub (issue #{n})"
        else:
            note = ""
        self.pulls.append({"key": key, "field": field, "value": value, "note": note, "number": n,
                           "local": L["status"] if field == "status" else L["title"],
                           "base": B, "conflict": conflict})
        if self.mode == "plan":
            if conflict:
                self.rep.conflict(key, field, f"repo={L['status']} github={value} base={B} -> github wins")
            else:
                self.rep.pull(key, field, f"{B} -> {value}" if field == "status" else f"-> \"{value}\"", n)
        elif self.mode == "push":
            self.rep.info(key, f"{key}: {field} changed on GitHub ({value}); `gh-sync.py pull` or "
                          "`sync` applies it")

    # -- titles (section 6.2)
    def plan_title_task(self, key: str, L: dict, base: dict, R: dict, ctx: dict) -> list[dict]:
        prefix = key + ": "
        lost = not R["title"].startswith(prefix)
        rt = R["title"] if lost else R["title"][len(prefix):]
        bt = base.get("title")
        lc, rc = h12(L["title"]) != bt, h12(rt) != bt
        n = R["number"]
        res = self.pull_results.get((key, "title"))
        if lc and not rc:                                               # T2
            self.rep.push(key, "title", f"\"{base.get('title_text') or '?'}\" -> \"{L['title']}\"", n)
        elif rc and not lc:                                             # T3
            if not (res and res[0] == "refused"):
                self.request_pull(key, "title", rt, L, R, bt)
                ctx["title_pending"] = True
        elif lc and rc and h12(L["title"]) != h12(rt):                  # T5
            self.rep.conflict(key, "title", f"repo=\"{L['title']}\" github=\"{rt}\" -> repo wins")
        return []

    def plan_title_phase(self, key: str, P: dict, base: dict, R: dict) -> list[dict]:
        want = self.title_for(key)
        if R["title"] != want:
            if h12(R["title"]) != base.get("title"):
                self.rep.info(key, f"{key}: title edited on GitHub - overwritten from the Phases table")
            else:
                self.rep.push(key, "title", f"-> \"{want}\"", R["number"])
        return []

    # ------------------------------------------------------------------ pulling
    def run_pulls(self, dry: bool) -> None:
        T = self.T
        for p in sorted(self.pulls, key=lambda p: (code_num(p["key"]), p["field"])):
            key, field, value, n = p["key"], p["field"], p["value"], p["number"]
            if dry:
                self.rep.pull(key, field, f"-> {value}", n)
                continue
            buf = io.StringIO()
            try:
                with contextlib.redirect_stdout(buf):
                    if field == "status":
                        T.cmd_move(self.local.board, argparse.Namespace(
                            code=key, state=value, note=p["note"], who=WHO, human_gate=None,
                            force=False))
                    else:
                        if not hasattr(T, "cmd_retitle"):
                            raise T.Refused("this task.py has no `retitle` verb")
                        T.cmd_retitle(self.local.board, argparse.Namespace(
                            code=key, title=value, who=WHO))
                result, why = "ok", ""
            except T.Refused as ex:
                msg = str(ex)
                result, why = ("already", msg) if "is already" in msg else ("refused", msg)
            self.pull_results[(key, field)] = (result, why)
            if result in ("ok", "already"):
                self.local.load()
                e = copy.deepcopy(self.entry(key))
                R = self.issue_of(key)
                b = e["base"]
                if field == "status":
                    b["status"] = value
                    b["closed"] = R["state"] == "CLOSED"
                    b["close_reason"] = R["reason"] if b["closed"] else None
                    if R["item"] is not None:
                        b["option"] = R["fields"].get(self.field_names()["status"])
                else:
                    text = self.local.tasks[key]["title"]
                    b["title_text"], b["title"] = text, h12(text)
                e["rev"] = int(e.get("rev") or 0) + 1
                self.set_entry(key, e)
                if p["conflict"]:
                    self.rep.conflict(key, field, f"repo={p['local']} github={value} base={p['base']} "
                                      "-> github wins")
                elif result == "ok":
                    old = p["base"] if field == "status" else p["local"]
                    self.rep.pull(key, field, f"{old} -> {value}" if field == "status"
                                  else f"\"{old}\" -> \"{value}\"", n)
            elif field == "status" and p["conflict"]:
                self.rep.conflict(key, field, f"repo={p['local']} github={value} base={p['base']} -> "
                                  f"github refused by task.py ({why}); repo wins, GitHub reset")
            elif field == "status":
                self.rep.reject(key, field, f"github={value} refused by task.py: {why} -> GitHub "
                                "reset, comment")
            else:
                self.rep.info(key, f"{key}: title from GitHub refused by task.py ({why}); GitHub "
                              "reset to the repo title")

    # ------------------------------------------------------------------ pushing
    def execute(self, ops: list[dict]) -> None:
        ops = sorted(ops, key=lambda o: (RANK[o["op"]], code_num(o["key"])))
        creates = [o for o in ops if o["op"] == "create_issue"]
        if len(creates) > CREATE_CAP:
            late = {o["key"] for o in creates[CREATE_CAP:]}
            ops = [o for o in ops if o["key"] not in late]
            self.rep.info("", f"{len(late)} more issues to create: run push again in an hour "
                          f"(GitHub allows about 500 per hour)")
        if self.write:
            self.outbox.append(ops)
        left: dict[str, int] = {}
        for o in ops:
            left[o["key"]] = left.get(o["key"], 0) + 1
        first = True

        def done(o: dict) -> None:
            self.outbox.drop(o["id"])
            left[o["key"]] -= 1
            if left[o["key"]] == 0:
                self.finalize(o["key"])

        i = 0
        while i < len(ops):
            o = ops[i]
            i += 1
            want = self.want.get(o["key"])
            if not still_wanted(o, want):
                self.rep.info(o["key"], f"{o['key']}: queued {o['op']} {json.dumps(o['args'], sort_keys=True)} is obsolete; dropped")
                done(o)
                continue
            if o["op"] == "update_issue":
                o = self.refresh_update(o)
            if o["op"] == "comment":
                R = self.issue_of(o["key"])
                if R is not None:
                    try:
                        self.remote.notes(R)
                    except SyncError as ex:
                        self.stopped = ex
                        return
            if already_true(o, self.issue_of(o["key"]) if o["op"] != "create_issue"
                            else self.marker_issue(o["key"]), self.node_of, self.field_names(),
                            self.option_of):
                if o["op"] == "create_issue" and self.entry(o["key"]) is None:
                    self.adopt_now(o["key"])
                done(o)
                continue
            group = [o]
            if o["op"] in ("set_status", "set_field") and BATCH_FIELDS and not self.is_clear(o):
                while i < len(ops) and ops[i]["key"] == o["key"] and ops[i]["op"] in ("set_status", "set_field") \
                        and not self.is_clear(ops[i]):
                    nxt = ops[i]
                    if still_wanted(nxt, want) and not already_true(
                            nxt, self.issue_of(nxt["key"]), self.node_of, self.field_names(), self.option_of):
                        group.append(nxt)
                    else:
                        done(nxt)
                    i += 1
            if isinstance(self.gh, DryRun):
                for g in group:
                    left[g["key"]] -= 1
                continue
            if not first and MUTATION_GAP:
                time.sleep(MUTATION_GAP)
            first = False
            try:
                self.mutate(group)
            except SyncError as ex:
                if ex.kind == "dry":
                    for g in group:
                        left[g["key"]] -= 1
                    continue
                self.stopped = ex
                return
            for g in group:
                done(g)

    def is_clear(self, o: dict) -> bool:
        return o["op"] == "set_field" and not o["args"].get("value")

    def marker_issue(self, key: str) -> dict | None:
        for iss in self.markers.get(key, []):
            return iss
        return self.issue_of(key)

    def adopt_now(self, key: str) -> None:
        R = self.marker_issue(key)
        mk = R["parsed"]["marker"]
        e = {"issue": R["number"], "node": R["node"], "item": (R["item"] or {}).get("id"),
             "rev": mk["rev"], "base": self.base_from_marker(key, mk, {}, R)}
        self.set_entry(key, e)

    def refresh_update(self, o: dict) -> dict:
        """The body is rendered when it is sent, so a dependency created earlier in this run is
        linked by number, and the marker carries the state GitHub has now."""
        key = o["key"]
        R = self.issue_of(key)
        ctx = self.ctx.get(key) or {}
        if R is None or ctx.get("base") is None:
            return o
        block = self.block_for(key)
        lb = h12(block)
        nb = self.final_base(key, R, lb)
        rev = int(ctx["rev"]) + (1 if self.base_moved(key, ctx["base"], nb) else 0)
        title = R["title"] if ctx.get("title_pending") else self.title_for(key)
        mline = marker_line(self.remote.disc["repo_id"], "phase" if self.is_phase(key) else "task",
                            key, rev, nb)
        out = make_op("update_issue", key, title=title, block=lb, marker=mline)
        out["id"] = o["id"]
        out["render"] = (title, compose(mline, block, R["parsed"]), rev, nb)
        return out

    def final_base(self, key: str, R: dict, lb: str) -> dict:
        ctx = self.ctx[key]
        base = ctx["base"]
        if self.is_phase(key):
            return {"title": h12(self.title_for(key)), "body": lb, "closed": R["state"] == "CLOSED"}
        L = self.local.tasks[key]
        nb = dict(base)
        nb["body"] = lb
        if not ctx["title_pending"]:
            nb["title_text"], nb["title"] = L["title"], h12(L["title"])
        if not ctx["status_pending"]:
            nb["status"] = ctx["status"]
            nb["closed"] = R["state"] == "CLOSED"
            nb["close_reason"] = R["reason"] if nb["closed"] else None
        if R["item"] is not None:
            nb["option"] = R["fields"].get(self.field_names()["status"])
        return nb

    def finalize(self, key: str) -> None:
        """All of an entity's actions are confirmed: write its map entry from what GitHub has now."""
        if not self.write or self.mode == "pull":
            return
        R = self.issue_of(key)
        ctx = self.ctx.get(key)
        e = copy.deepcopy(self.entry(key))
        if R is None or ctx is None or e is None or ctx.get("base") is None:
            return
        p = R["parsed"]
        lb = h12(p["block"]) if p["wrapped"] else h12(self.block_for(key) or "")
        nb = self.final_base(key, R, lb)
        rev = int(ctx["rev"]) + (1 if self.base_moved(key, ctx["base"], nb) else 0)
        e.update(issue=R["number"], node=R["node"], rev=rev, base=nb)
        if R["item"]:
            e["item"] = R["item"]["id"]
        self.set_entry(key, e)

    def mutate(self, group: list[dict]) -> None:
        o = group[0]
        key, op, a = o["key"], o["op"], o["args"]
        d = self.remote.disc
        R = self.issue_of(key)
        node = R["node"] if R else None
        gq = lambda name, inp: self.gh.graphql(M[name], {"input": inp}, mutation=True)
        if op == "create_issue":
            self.create(key)
            return
        if node is None:
            raise SyncError(f"{key}: no issue to apply {op} to")
        if op == "add_item":
            res = gq("AddItem", {"projectId": d["project_id"], "contentId": node})
            iid = (((res.get("data") or {}).get("addProjectV2ItemById") or {}).get("item") or {}).get("id")
            if not iid:
                raise SyncError(f"{key}: addProjectV2ItemById returned no item")
            R["item"] = {"id": iid, "archived": False}
            R["fields"] = {}
            e = copy.deepcopy(self.entry(key))
            e["item"] = iid
            self.set_entry(key, e)
        elif op in ("set_status", "set_field"):
            if R["item"] is None:
                raise SyncError(f"{key}: not on the project, cannot set a field")
            inputs = []
            for g in group:
                f, val = self.field_value(g)
                fid = d["fields"][f]["id"]
                if val is None:
                    must(gq("ClearField", {"projectId": d["project_id"], "itemId": R["item"]["id"],
                                           "fieldId": fid}),
                         f"{key} clear {f}", "clearProjectV2ItemFieldValue", "projectV2Item", "id")
                    R["fields"][self.field_names()[f]] = None
                    continue
                if d["fields"][f]["options"]:
                    value = {"singleSelectOptionId": d["fields"][f]["options"][val]}
                else:
                    value = {"text": val}
                inputs.append({"projectId": d["project_id"], "itemId": R["item"]["id"],
                               "fieldId": fid, "value": value})
            if inputs:
                q = fields_mutation(len(inputs))
                res = self.gh.graphql(q, {f"f{i}": v for i, v in enumerate(inputs)}, mutation=True)
                got = res.get("data") or {}
                if len([k for k in got if (got[k] or {}).get("projectV2Item")]) != len(inputs):
                    raise SyncError(f"{key}: a field write was not confirmed")
                for g in group:
                    f, val = self.field_value(g)
                    if val is not None:
                        R["fields"][self.field_names()[f]] = val
        elif op == "update_issue":
            title, body, rev, nb = o.get("render") or (None, None, None, None)
            if title is None:
                return
            res = gq("UpdateIssue", {"id": node, "title": title, "body": body})
            if not ((res.get("data") or {}).get("updateIssue") or {}).get("issue"):
                raise SyncError(f"{key}: updateIssue was not confirmed")
            R["title"], R["body"], R["parsed"] = title, body, parse_body(body)
        elif op == "set_parent":
            pn = self.node_of(a["parent"])
            if pn is None:
                raise SyncError(f"{key}: parent {a['parent']} has no issue yet")
            must(gq("AddSubIssue", {"issueId": pn, "subIssueId": node, "replaceParent": True}),
                 f"{key} parent", "addSubIssue", "subIssue", "id")
            R["parent"] = pn
        elif op == "close":
            res = gq("CloseIssue", {"issueId": node, "stateReason": a.get("reason") or "COMPLETED"})
            iss = must(res, f"{key} close", "closeIssue", "issue")
            if iss.get("state") != "CLOSED":
                raise SyncError(f"{key} close: GitHub reports the issue {iss.get('state')}; it stays queued")
            R["state"], R["reason"] = "CLOSED", iss.get("stateReason") or a.get("reason")
        elif op == "reopen":
            res = gq("ReopenIssue", {"issueId": node})
            if must(res, f"{key} reopen", "reopenIssue", "issue").get("state") != "OPEN":
                raise SyncError(f"{key} reopen: GitHub did not reopen the issue; it stays queued")
            R["state"], R["reason"] = "OPEN", None
        elif op in ("add_label", "remove_label"):
            lid = d["labels"][a["label"]]
            if op == "add_label":
                must(gq("AddLabels", {"labelableId": node, "labelIds": [lid]}),
                     f"{key} label", "addLabelsToLabelable", "labelable")
                R["labels"][a["label"]] = lid
            else:
                must(gq("RemoveLabels", {"labelableId": node, "labelIds": [lid]}),
                     f"{key} label", "removeLabelsFromLabelable", "labelable")
                R["labels"].pop(a["label"], None)
        elif op in ("add_blocked_by", "remove_blocked_by"):
            dn = self.node_of(a["dep"])
            if dn is None:
                raise SyncError(f"{key}: dependency {a['dep']} has no issue yet")
            if op == "add_blocked_by":
                must(gq("AddBlockedBy", {"issueId": node, "blockingIssueId": dn}),
                     f"{key} blocked-by", "addBlockedBy", "issue", "id")
                R["blocked_by"][dn] = (self.entry(a["dep"]) or {}).get("issue")
            else:
                must(gq("RemoveBlockedBy", {"issueId": node, "blockingIssueId": dn}),
                     f"{key} blocked-by", "removeBlockedBy", "issue", "id")
                R["blocked_by"].pop(dn, None)
        elif op == "comment":
            body = note_line(a["kind"], key, a["about"], a["rev"]) + "\n\n" + a["text"]
            must(gq("AddComment", {"subjectId": node, "body": body}),
                 f"{key} comment", "addComment", "commentEdge", "node", "id")
            R.setdefault("comments", []).append(body)
        elif op == "strip_marker":
            body = strip_managed(R["body"])
            must(gq("UpdateIssue", {"id": node, "body": body}),
                 f"{key} unlink", "updateIssue", "issue", "id")
            R["body"], R["parsed"] = body, parse_body(body)
        else:
            raise SyncError(f"unknown action {op}")

    def field_value(self, o: dict) -> tuple[str, str | None]:
        if o["op"] == "set_status":
            return "status", self.option_of(o["args"]["status"])
        return o["args"]["field"], o["args"].get("value")

    def create(self, key: str) -> None:
        phase = self.is_phase(key)
        d = self.remote.disc
        L = self.local.phases.get(key[6:]) if phase else self.local.tasks.get(key)
        title = self.title_for(key)
        block = self.block_for(key)
        status = None if phase else L["status"]
        base = {"title": h12(title) if phase else h12(L["title"]), "body": h12(block), "closed": False}
        if not phase:
            base.update(status=status, title_text=L["title"], close_reason=None)
        mline = marker_line(d["repo_id"], "phase" if phase else "task", key, 1, base)
        body = compose(mline, block, None)
        labels = [d["labels"][self.cfg["labels"]["phase" if phase else "task"]]]
        if not phase and L["human_gate"]:
            labels.append(d["labels"][self.cfg["labels"]["human_gate"]])
        inp = {"repositoryId": d["repo_id"], "title": title, "body": body, "labelIds": labels}
        parent = None if phase else self.parent_key(key, L)
        if parent and self.node_of(parent):
            inp["parentIssueId"] = self.node_of(parent)
        res = self.gh.graphql(M["CreateIssue"], {"input": inp}, mutation=True)
        iss = ((res.get("data") or {}).get("createIssue") or {}).get("issue") or {}
        if not iss.get("id"):
            raise SyncError(f"{key}: createIssue returned no issue")
        R = {"node": iss["id"], "number": iss.get("number"), "title": title, "body": body,
             "state": "OPEN", "reason": None, "url": iss.get("url") or "", "repo_id": d["repo_id"],
             "parent": (iss.get("parent") or {}).get("id"),
             "labels": {self.cfg["labels"]["phase" if phase else "task"]: labels[0]},
             "assignees": [], "blocked_by": {}, "prs": [], "item": None, "fields": {},
             "partial": False, "parsed": parse_body(body), "comments": [], "caps": {}}
        if len(labels) > 1:
            R["labels"][self.cfg["labels"]["human_gate"]] = labels[1]
        self.remote.issues[R["node"]] = R
        self.set_entry(key, {"issue": R["number"], "node": R["node"], "item": None, "rev": 1,
                             "base": base})
        self.ctx[key].update(base=base, rev=1)

    # ------------------------------------------------------------------ offline
    def offline_ops(self) -> list[dict]:
        ops = []
        queued_create = {o["key"] for o in self.outbox.lines if o["op"] == "create_issue"}
        for code in sorted(self.local.tasks, key=code_num):
            L = self.local.tasks[code]
            e = self.map["tasks"].get(code)
            if e is None:
                if code not in queued_create:
                    ops.append(make_op("create_issue", code, nonce=secrets.token_hex(4)))
                continue
            B = e.get("base") or {}
            if L["status"] != B.get("status"):
                ops.append(make_op("set_status", code, status=L["status"]))
            lb = h12(self.render_task(L))
            if h12(L["title"]) != B.get("title") or lb != B.get("body"):
                ops.append(make_op("update_issue", code, title=f"{code}: {L['title']}", block=lb,
                                   marker=""))
        return ops


def derive_status(B, b_closed: bool, state: str, reason, S: str,
                  opt_changed: bool | None = None) -> tuple[str, str | None]:
    """Section 6.1: the remote status R from the issue state and the Status option, against base.
    `opt_changed` compares the option with the one last agreed (kept in the map); without it, the
    option's state is compared with the base state."""
    closed_now = state == "CLOSED"
    if opt_changed is None:
        opt_changed = S != "none" and S != B
    is_state = S in STATES
    if closed_now == b_closed:
        if not opt_changed:
            return B, None
        return (S, None) if is_state else ("unmapped", None)
    if closed_now:
        want = "Pending" if reason in ("NOT_PLANNED", "DUPLICATE") else "Done"
        if not opt_changed or S == want or not is_state:
            return want, None
        return S, "mixed-signal"
    if opt_changed and is_state:
        return S, None
    return "reopened", None


def predict_state(T: str, state: str | None, reason) -> tuple[bool, str | None]:
    """Section 6.1.1: the issue state push leaves behind for local status T."""
    closed = state == "CLOSED"
    if T in ("Planned", "Active", "Blocked"):
        return False, None
    if T == "Pending":
        if closed and reason not in ("NOT_PLANNED", "DUPLICATE"):
            return False, None
        return closed, reason if closed else None
    if T == "Done":
        return True, (reason if closed else "COMPLETED") or "COMPLETED"
    return closed, reason if closed else None


# ------------------------------------------------------------------------------------ self-test
#
# No network and no `gh`: FakeGh serves the recorded responses below by operation name, applies
# mutations to an in-memory copy of the remote, and records every mutation sent. The recordings
# come from a read-only spike against a real project, trimmed, with every id replaced by a
# shape-true fake and every title and body by neutral text.

FIXTURES = {
    'discover_user': r'''{"data":{"rateLimit":{"cost":1,"remaining":4181,"resetAt":"2030-01-01T00:00:00Z"},"viewer":{"login":"example-user","id":"U_kgDOFAKE0001"},"repository":{"id":"R_kgDOFAKE001","nameWithOwner":"example-user/example-repo","viewerPermission":"ADMIN","hasIssuesEnabled":true,"defaultBranchRef":{"name":"main"},"labels":{"nodes":[{"id":"LA_kwDOFAKE001zBUG","name":"bug"},{"id":"LA_kwDOFAKE001zPHASE","name":"phase"},{"id":"LA_kwDOFAKE001zTASK","name":"task"},{"id":"LA_kwDOFAKE001zHUMAN","name":"needs-human"},{"id":"LA_kwDOFAKE001zAREA","name":"area:example"}]}},"user":{"id":"U_kgDOFAKE0001","projectV2":{"id":"PVT_kwHOFAKE0001","title":"Example tasks","number":1,"closed":false,"url":"https://github.com/users/example-user/projects/1","viewerCanUpdate":true,"fields":{"nodes":[{"__typename":"ProjectV2Field","id":"PVTF_lAHOFAKE0001zTITLE01","name":"Title","dataType":"TITLE"},{"__typename":"ProjectV2Field","id":"PVTF_lAHOFAKE0001zASSIGN1","name":"Assignees","dataType":"ASSIGNEES"},{"__typename":"ProjectV2SingleSelectField","id":"PVTSSF_lAHOFAKE0001zSTATUS","name":"Status","dataType":"SINGLE_SELECT","options":[{"id":"000000b0","name":"Planned","color":"GRAY","description":""},{"id":"000000b1","name":"Active","color":"GRAY","description":""},{"id":"000000b2","name":"Blocked","color":"GRAY","description":""},{"id":"000000b3","name":"Pending","color":"GRAY","description":""},{"id":"000000b4","name":"Done","color":"GRAY","description":""}]},{"__typename":"ProjectV2SingleSelectField","id":"PVTSSF_lAHOFAKE0001zPRIO01","name":"Priority","dataType":"SINGLE_SELECT","options":[{"id":"000000a0","name":"P0","color":"GRAY","description":""},{"id":"000000a1","name":"P1","color":"GRAY","description":""},{"id":"000000a2","name":"P2","color":"GRAY","description":""}]},{"__typename":"ProjectV2Field","id":"PVTF_lAHOFAKE0001zTASKID1","name":"Task ID","dataType":"TEXT"},{"__typename":"ProjectV2Field","id":"PVTF_lAHOFAKE0001zOWNER01","name":"Owner seat","dataType":"TEXT"}]},"views":{"nodes":[{"id":"PVTV_lAHOFAKE0001zVIEW01","name":"View 1","number":1,"layout":"TABLE_LAYOUT","filter":""}]}}},"organization":null},"errors":[{"type":"NOT_FOUND","path":["organization"],"locations":[{"line":8,"column":3}],"message":"Could not resolve to an Organization with the login of 'example-user'."}]}''',
    'discover_foreign_status': r'''{"data":{"rateLimit":{"cost":1,"remaining":4181,"resetAt":"2030-01-01T00:00:00Z"},"viewer":{"login":"example-user","id":"U_kgDOFAKE0001"},"repository":{"id":"R_kgDOFAKE001","nameWithOwner":"example-user/example-repo","viewerPermission":"ADMIN","hasIssuesEnabled":true,"defaultBranchRef":{"name":"main"},"labels":{"nodes":[{"id":"LA_kwDOFAKE001zBUG","name":"bug"},{"id":"LA_kwDOFAKE001zPHASE","name":"phase"},{"id":"LA_kwDOFAKE001zTASK","name":"task"},{"id":"LA_kwDOFAKE001zHUMAN","name":"needs-human"},{"id":"LA_kwDOFAKE001zAREA","name":"area:example"}]}},"user":{"id":"U_kgDOFAKE0001","projectV2":{"id":"PVT_kwHOFAKE0001","title":"Example tasks","number":1,"closed":false,"url":"https://github.com/users/example-user/projects/1","viewerCanUpdate":true,"fields":{"nodes":[{"__typename":"ProjectV2Field","id":"PVTF_lAHOFAKE0001zTITLE01","name":"Title","dataType":"TITLE"},{"__typename":"ProjectV2Field","id":"PVTF_lAHOFAKE0001zASSIGN1","name":"Assignees","dataType":"ASSIGNEES"},{"__typename":"ProjectV2SingleSelectField","id":"PVTSSF_lAHOFAKE0001zSTATUS","name":"Status","dataType":"SINGLE_SELECT","options":[{"id":"000000b0","name":"Backlog","color":"GRAY","description":""},{"id":"000000b1","name":"Ready","color":"GRAY","description":""},{"id":"000000b2","name":"In progress","color":"GRAY","description":""},{"id":"000000b3","name":"In review","color":"GRAY","description":""},{"id":"000000b4","name":"Done","color":"GRAY","description":""},{"id":"000000b5","name":"Blocked","color":"GRAY","description":""},{"id":"000000b6","name":"Pending","color":"GRAY","description":""}]},{"__typename":"ProjectV2SingleSelectField","id":"PVTSSF_lAHOFAKE0001zPRIO01","name":"Priority","dataType":"SINGLE_SELECT","options":[{"id":"000000a0","name":"P0","color":"GRAY","description":""},{"id":"000000a1","name":"P1","color":"GRAY","description":""},{"id":"000000a2","name":"P2","color":"GRAY","description":""}]},{"__typename":"ProjectV2Field","id":"PVTF_lAHOFAKE0001zTASKID1","name":"Task ID","dataType":"TEXT"},{"__typename":"ProjectV2Field","id":"PVTF_lAHOFAKE0001zOWNER01","name":"Owner seat","dataType":"TEXT"}]},"views":{"nodes":[{"id":"PVTV_lAHOFAKE0001zVIEW01","name":"View 1","number":1,"layout":"TABLE_LAYOUT","filter":""}]}}},"organization":null},"errors":[{"type":"NOT_FOUND","path":["organization"],"locations":[{"line":8,"column":3}],"message":"Could not resolve to an Organization with the login of 'example-user'."}]}''',
    'read_page_1': r'''{"data":{"rateLimit":{"cost":10,"remaining":4188,"resetAt":"2030-01-01T00:00:00Z","nodeCount":16100},"repository":{"id":"R_kgDOFAKE001","issues":{"totalCount":5,"pageInfo":{"hasNextPage":true,"endCursor":"Y3Vyc29yOnYyOjQ="},"nodes":[{"id":"I_kwDOFAKE001z000101","number":101,"title":"Phase 0: an example phase","body":"An example phase recorded before sync was set up.","state":"OPEN","stateReason":null,"url":"https://github.com/example-user/example-repo/issues/101","parent":null,"labels":{"nodes":[{"id":"LA_kwDOFAKE001zPHASE","name":"phase"}]},"assignees":{"nodes":[]},"blockedBy":{"nodes":[]},"subIssuesSummary":{"total":4,"completed":0,"percentCompleted":0},"closedByPullRequestsReferences":{"nodes":[]},"projectItems":{"nodes":[{"id":"PVTI_lAHOFAKE0001z000101","isArchived":false,"project":{"id":"PVT_kwHOFAKE0001"},"fieldValues":{"nodes":[{"__typename":"ProjectV2ItemFieldRepositoryValue"},{"__typename":"ProjectV2ItemFieldLabelValue"},{"__typename":"ProjectV2ItemFieldMilestoneValue"},{"__typename":"ProjectV2ItemFieldTextValue","text":"Phase 0: an example phase","field":{"id":"PVTF_lAHOFAKE0001zTITLE01","name":"Title"}},{"__typename":"ProjectV2ItemFieldSingleSelectValue","optionId":"000000b1","name":"Active","field":{"id":"PVTSSF_lAHOFAKE0001zSTATUS","name":"Status"}}]}}]}},{"id":"I_kwDOFAKE001z000102","number":102,"title":"An example issue 102","body":"An example issue recorded before sync was set up.","state":"OPEN","stateReason":null,"url":"https://github.com/example-user/example-repo/issues/102","parent":{"id":"I_kwDOFAKE001z000101","number":101},"labels":{"nodes":[{"id":"LA_kwDOFAKE001zTASK","name":"task"},{"id":"LA_kwDOFAKE001zAREA","name":"area:example"}]},"assignees":{"nodes":[]},"blockedBy":{"nodes":[]},"subIssuesSummary":{"total":0,"completed":0,"percentCompleted":0},"closedByPullRequestsReferences":{"nodes":[]},"projectItems":{"nodes":[{"id":"PVTI_lAHOFAKE0001z000102","isArchived":false,"project":{"id":"PVT_kwHOFAKE0001"},"fieldValues":{"nodes":[{"__typename":"ProjectV2ItemFieldRepositoryValue"},{"__typename":"ProjectV2ItemFieldLabelValue"},{"__typename":"ProjectV2ItemFieldMilestoneValue"},{"__typename":"ProjectV2ItemFieldTextValue","text":"An example issue 102","field":{"id":"PVTF_lAHOFAKE0001zTITLE01","name":"Title"}},{"__typename":"ProjectV2ItemFieldSingleSelectValue","optionId":"000000b1","name":"Active","field":{"id":"PVTSSF_lAHOFAKE0001zSTATUS","name":"Status"}}]}}]}},{"id":"I_kwDOFAKE001z000103","number":103,"title":"An example issue 103","body":"An example issue recorded before sync was set up.","state":"OPEN","stateReason":null,"url":"https://github.com/example-user/example-repo/issues/103","parent":{"id":"I_kwDOFAKE001z000101","number":101},"labels":{"nodes":[{"id":"LA_kwDOFAKE001zTASK","name":"task"},{"id":"LA_kwDOFAKE001zAREA","name":"area:example"}]},"assignees":{"nodes":[]},"blockedBy":{"nodes":[]},"subIssuesSummary":{"total":0,"completed":0,"percentCompleted":0},"closedByPullRequestsReferences":{"nodes":[]},"projectItems":{"nodes":[{"id":"PVTI_lAHOFAKE0001z000103","isArchived":false,"project":{"id":"PVT_kwHOFAKE0001"},"fieldValues":{"nodes":[{"__typename":"ProjectV2ItemFieldRepositoryValue"},{"__typename":"ProjectV2ItemFieldLabelValue"},{"__typename":"ProjectV2ItemFieldMilestoneValue"},{"__typename":"ProjectV2ItemFieldTextValue","text":"An example issue 103","field":{"id":"PVTF_lAHOFAKE0001zTITLE01","name":"Title"}},{"__typename":"ProjectV2ItemFieldSingleSelectValue","optionId":"000000b1","name":"Active","field":{"id":"PVTSSF_lAHOFAKE0001zSTATUS","name":"Status"}}]}}]}},{"id":"I_kwDOFAKE001z000104","number":104,"title":"An example issue 104","body":"An example issue recorded before sync was set up.","state":"OPEN","stateReason":null,"url":"https://github.com/example-user/example-repo/issues/104","parent":{"id":"I_kwDOFAKE001z000101","number":101},"labels":{"nodes":[{"id":"LA_kwDOFAKE001zTASK","name":"task"},{"id":"LA_kwDOFAKE001zAREA","name":"area:example"}]},"assignees":{"nodes":[]},"blockedBy":{"nodes":[]},"subIssuesSummary":{"total":0,"completed":0,"percentCompleted":0},"closedByPullRequestsReferences":{"nodes":[]},"projectItems":{"nodes":[{"id":"PVTI_lAHOFAKE0001z000104","isArchived":false,"project":{"id":"PVT_kwHOFAKE0001"},"fieldValues":{"nodes":[{"__typename":"ProjectV2ItemFieldRepositoryValue"},{"__typename":"ProjectV2ItemFieldLabelValue"},{"__typename":"ProjectV2ItemFieldMilestoneValue"},{"__typename":"ProjectV2ItemFieldTextValue","text":"An example issue 104","field":{"id":"PVTF_lAHOFAKE0001zTITLE01","name":"Title"}},{"__typename":"ProjectV2ItemFieldSingleSelectValue","optionId":"000000b1","name":"Active","field":{"id":"PVTSSF_lAHOFAKE0001zSTATUS","name":"Status"}}]}}]}}]}}}}''',
    'read_page_2': r'''{"data":{"rateLimit":{"cost":10,"remaining":4188,"resetAt":"2030-01-01T00:00:00Z","nodeCount":16100},"repository":{"id":"R_kgDOFAKE001","issues":{"totalCount":5,"pageInfo":{"hasNextPage":false,"endCursor":"Y3Vyc29yOnYyOjU="},"nodes":[{"id":"I_kwDOFAKE001z000105","number":105,"title":"An example issue 105","body":"An example issue recorded before sync was set up.","state":"OPEN","stateReason":null,"url":"https://github.com/example-user/example-repo/issues/105","parent":{"id":"I_kwDOFAKE001z000101","number":101},"labels":{"nodes":[{"id":"LA_kwDOFAKE001zTASK","name":"task"},{"id":"LA_kwDOFAKE001zAREA","name":"area:example"}]},"assignees":{"nodes":[]},"blockedBy":{"nodes":[]},"subIssuesSummary":{"total":0,"completed":0,"percentCompleted":0},"closedByPullRequestsReferences":{"nodes":[]},"projectItems":{"nodes":[{"id":"PVTI_lAHOFAKE0001z000105","isArchived":false,"project":{"id":"PVT_kwHOFAKE0001"},"fieldValues":{"nodes":[{"__typename":"ProjectV2ItemFieldRepositoryValue"},{"__typename":"ProjectV2ItemFieldLabelValue"},{"__typename":"ProjectV2ItemFieldMilestoneValue"},{"__typename":"ProjectV2ItemFieldTextValue","text":"An example issue 105","field":{"id":"PVTF_lAHOFAKE0001zTITLE01","name":"Title"}},{"__typename":"ProjectV2ItemFieldSingleSelectValue","optionId":"000000b1","name":"Active","field":{"id":"PVTSSF_lAHOFAKE0001zSTATUS","name":"Status"}}]}}]}}]}}}}''',
    'resolve_deleted': r'''{"data":{"nodes":[null]},"errors":[{"type":"NOT_FOUND","path":["nodes",0],"locations":[{"line":2,"column":3}],"message":"Could not resolve to a node with the global id of 'I_kwDOFAKE001z000999'"}]}''',
    'error_not_found': r'''{"data":{"repository":{"issue":null}},"errors":[{"type":"NOT_FOUND","path":["repository","issue"],"locations":[{"line":1,"column":63}],"message":"Could not resolve to an Issue with the number of 99999."}]}''',
    'error_scope': r'''{"errors":[{"type":"INSUFFICIENT_SCOPES","locations":[{"line":1,"column":1}],"message":"Your token has not been granted the required scopes to execute this query. The 'id' field requires one of the following scopes: ['read:project'], but your token has only been granted the: ['repo'] scopes."}]}''',
    'error_rate': r'''{"errors":[{"type":"RATE_LIMITED","message":"API rate limit exceeded for user ID 1."}]}''',
    'offline': r'''{"returncode":1,"stdout":"","stderr":"error connecting to api.github.com\ncheck your internet connection or https://githubstatus.com\n"}''',
}

FAKE_UPDATES: list[dict] = []     # every updateIssue input of the whole suite (M-A2)


class FakeGh(Gh):
    def __init__(self, discover: str = "discover_user") -> None:
        super().__init__()
        self.disc = json.loads(FIXTURES[discover])
        data = self.disc["data"]
        self.repo_id = data["repository"]["id"]
        self.repo_name = data["repository"]["nameWithOwner"]
        self.project = data["user"]["projectV2"]
        self.label_by_id = {l["id"]: l["name"] for l in data["repository"]["labels"]["nodes"]}
        self.issues: dict[str, dict] = {}
        for page in ("read_page_1", "read_page_2"):
            for n in json.loads(FIXTURES[page])["data"]["repository"]["issues"]["nodes"]:
                x = copy.deepcopy(n)
                x["_comments"], x["_repo"] = [], self.repo_id
                self.issues[x["id"]] = x
        self.sent: list[tuple[str, dict]] = []
        self.queries: list[str] = []
        self.fail: dict[str, str] = {}
        self.offline = False
        self.offline_stderr = None
        self.cli_calls: list[list[str]] = []
        self.ignore_after = False
        self.cli_err = ""

    # -- transport
    def _exec(self, args: list[str], stdin: str | None = None) -> tuple[int, str, str]:
        if args[:2] != ["api", "graphql"]:
            return self.fake_cli(args)
        if self.offline:
            o = json.loads(FIXTURES["offline"])
            return o["returncode"], o["stdout"], self.offline_stderr or o["stderr"]
        req = json.loads(stdin)
        q, v = req["query"], req["variables"]
        name = op_name(q)
        mode = self.fail.pop(name, None)
        if mode in FIXTURES:
            return 1, FIXTURES[mode], "gh: request failed"
        if mode == "before":
            return 1, "", "gh: HTTP 504: Gateway Timeout"
        if mode == "unconfirmed":
            return 0, json.dumps({"data": {}}), ""
        if not q.lstrip().startswith("mutation"):
            self.queries.append(name)
            resp = self.query(name, v)
            return (1 if resp.get("errors") else 0), json.dumps(resp), ""
        self.sent.append((name, copy.deepcopy(v)))
        resp = self.apply(name, v)
        if mode == "after":
            return 1, "", "gh: HTTP 502: Bad Gateway"
        return 0, json.dumps(resp), ""

    def fake_cli(self, args: list[str]) -> tuple[int, str, str]:
        self.cli_calls.append(list(args))
        if args[:2] == ["auth", "status"]:
            return 0, "", ("github.com\n  - Logged in to github.com account example-user\n"
                           "  - Token scopes: 'gist', 'project', 'read:org', 'repo'\n")
        if args[:2] == ["repo", "view"]:
            return 0, self.repo_name + "\n", ""
        if args[:2] == ["label", "create"]:
            return 0, "", ""
        if args[:2] == ["project", "create"]:
            return 0, json.dumps({"number": 1}), ""
        return 1, "", self.cli_err or "unsupported in the fake"

    # -- reads
    def out_node(self, x: dict) -> dict:
        return {k: copy.deepcopy(v) for k, v in x.items() if not k.startswith("_")}

    def query(self, name: str, v: dict) -> dict:
        if name == "Discover":
            return copy.deepcopy(self.disc)
        if name == "Owner":
            return {"data": {"viewer": {"login": self.disc["data"]["viewer"]["login"]},
                             "repositoryOwner": {"__typename": "User", "login": v["login"]}}}
        if name == "Read":
            labs = set(v.get("labels") or [])
            pool = sorted((x for x in self.issues.values() if x["_repo"] == self.repo_id
                           and labs & {l["name"] for l in x["labels"]["nodes"]}),
                          key=lambda x: x["number"])
            start = 0 if (self.ignore_after or not v.get("after")) else int(v["after"][1:])
            page = pool[start:start + v["n"]]
            more = start + v["n"] < len(pool)
            return {"data": {"rateLimit": {"cost": 10, "remaining": 4188,
                                           "resetAt": "2030-01-01T00:00:00Z", "nodeCount": 16100},
                             "repository": {"id": self.repo_id, "issues": {
                                 "totalCount": len(pool),
                                 "pageInfo": {"hasNextPage": more, "endCursor": f"c{start + len(page)}"},
                                 "nodes": [self.out_node(x) for x in page]}}}}
        if name == "Resolve":
            if not v["ids"]:
                return {"data": {"nodes": []}}
            out, errs = [], []
            for i, nid in enumerate(v["ids"]):
                x = self.issues.get(nid)
                if x is None:
                    out.append(None)
                    errs.append({"type": "NOT_FOUND", "path": ["nodes", i],
                                 "message": f"Could not resolve to a node with the global id of '{nid}'"})
                    continue
                n = {"__typename": "Issue", "id": nid}
                for k in ("number", "state", "stateReason", "title", "body", "url"):
                    n[k] = x[k]
                n["repository"] = {"id": x["_repo"], "nameWithOwner": self.repo_name}
                n["parent"] = copy.deepcopy(x["parent"])
                n["labels"] = copy.deepcopy(x["labels"])
                n["projectItems"] = {"nodes": [{"id": it["id"], "isArchived": it["isArchived"],
                                                "project": it["project"]}
                                               for it in x["projectItems"]["nodes"]]}
                out.append(n)
            resp = {"data": {"nodes": out}}
            if errs:
                resp["errors"] = errs
            return resp
        if name == "Notes":
            x = self.issues.get(v["id"]) or {"_comments": []}
            return {"data": {"node": {"comments": {"nodes": [
                {"id": f"IC_{i}", "body": b} for i, b in enumerate(x["_comments"][-20:])]}}}}
        if name == "Wide":
            x = self.issues[v["id"]]
            return {"data": {"node": {"id": x["id"], "labels": x["labels"],
                                      "assignees": x["assignees"], "blockedBy": x["blockedBy"]}}}
        raise AssertionError(f"FakeGh: unknown query {name}")

    # -- writes
    def item(self, x: dict) -> dict | None:
        for it in x["projectItems"]["nodes"]:
            if it["project"]["id"] == self.project["id"]:
                return it
        return None

    def field(self, fid: str) -> dict:
        return next(f for f in self.project["fields"]["nodes"] if f["id"] == fid)

    def set_value(self, it: dict, fid: str, value: dict | None) -> None:
        f = self.field(fid)
        nodes = [n for n in it["fieldValues"]["nodes"] if (n.get("field") or {}).get("id") != fid]
        if value is not None:
            if "singleSelectOptionId" in value:
                opt = next(o for o in f["options"] if o["id"] == value["singleSelectOptionId"])
                nodes.append({"__typename": "ProjectV2ItemFieldSingleSelectValue", "optionId": opt["id"],
                              "name": opt["name"], "field": {"id": fid, "name": f["name"]}})
            else:
                nodes.append({"__typename": "ProjectV2ItemFieldTextValue", "text": value["text"],
                              "field": {"id": fid, "name": f["name"]}})
        it["fieldValues"]["nodes"] = nodes

    def apply(self, name: str, v: dict) -> dict:
        inp = v.get("input") or {}
        if name == "CreateIssue":
            num = max(x["number"] for x in self.issues.values()) + 1
            nid = f"I_kwDOFAKE001z{num:06d}"
            par = inp.get("parentIssueId")
            pnode = {"id": par, "number": self.issues[par]["number"]} if par else None
            self.issues[nid] = {
                "id": nid, "number": num, "title": inp["title"], "body": inp["body"],
                "state": "OPEN", "stateReason": None,
                "url": f"https://github.com/{self.repo_name}/issues/{num}", "parent": pnode,
                "labels": {"nodes": [{"id": i, "name": self.label_by_id[i]} for i in inp.get("labelIds") or []]},
                "assignees": {"nodes": []}, "blockedBy": {"nodes": []},
                "subIssuesSummary": {"total": 0, "completed": 0, "percentCompleted": 0},
                "closedByPullRequestsReferences": {"nodes": []}, "projectItems": {"nodes": []},
                "_comments": [], "_repo": self.repo_id}
            return {"data": {"createIssue": {"issue": {"id": nid, "number": num,
                                                       "url": self.issues[nid]["url"], "parent": pnode}}}}
        if name == "AddItem":
            x = self.issues[inp["contentId"]]
            it = self.item(x)
            if it is None:
                it = {"id": f"PVTI_lAHOFAKE0001z{x['number']:06d}", "isArchived": False,
                      "project": {"id": self.project["id"]}, "fieldValues": {"nodes": [
                          {"__typename": "ProjectV2ItemFieldTextValue", "text": x["title"],
                           "field": {"id": self.project["fields"]["nodes"][0]["id"], "name": "Title"}}]}}
                x["projectItems"]["nodes"].append(it)
            return {"data": {"addProjectV2ItemById": {"item": {"id": it["id"]}}}}
        if name in ("Fields", "ClearField"):
            out = {}
            pairs = [(k, val) for k, val in v.items()] if name == "Fields" else [("c", inp)]
            for k, val in pairs:
                it = next(i for x in self.issues.values() for i in x["projectItems"]["nodes"]
                          if i["id"] == val["itemId"])
                self.set_value(it, val["fieldId"], val.get("value") if name == "Fields" else None)
                out[k] = {"projectV2Item": {"id": it["id"]}}
            return {"data": out if name == "Fields" else {"clearProjectV2ItemFieldValue": out["c"]}}
        if name == "UpdateIssue":
            FAKE_UPDATES.append(copy.deepcopy(inp))
            x = self.issues[inp["id"]]
            for k in ("title", "body"):
                if k in inp:
                    x[k] = inp[k]
            return {"data": {"updateIssue": {"issue": {"id": x["id"], "title": x["title"]}}}}
        if name == "AddSubIssue":
            x = self.issues[inp["subIssueId"]]
            x["parent"] = {"id": inp["issueId"], "number": self.issues[inp["issueId"]]["number"]}
            return {"data": {"addSubIssue": {"subIssue": {"id": x["id"], "parent": {"number": x["parent"]["number"]}}}}}
        if name == "CloseIssue":
            x = self.issues[inp["issueId"]]
            x["state"], x["stateReason"] = "CLOSED", inp.get("stateReason") or "COMPLETED"
            return {"data": {"closeIssue": {"issue": {"state": "CLOSED", "stateReason": x["stateReason"]}}}}
        if name == "ReopenIssue":
            x = self.issues[inp["issueId"]]
            x["state"], x["stateReason"] = "OPEN", "REOPENED"
            return {"data": {"reopenIssue": {"issue": {"state": "OPEN"}}}}
        if name in ("AddLabels", "RemoveLabels"):
            x = self.issues[inp["labelableId"]]
            names = {self.label_by_id[i] for i in inp["labelIds"]}
            keep = [l for l in x["labels"]["nodes"] if l["name"] not in names]
            if name == "AddLabels":
                keep += [{"id": i, "name": self.label_by_id[i]} for i in inp["labelIds"]]
            x["labels"]["nodes"] = keep
            field = "addLabelsToLabelable" if name == "AddLabels" else "removeLabelsFromLabelable"
            return {"data": {field: {"labelable": {"__typename": "Issue"}}}}
        if name in ("AddBlockedBy", "RemoveBlockedBy"):
            x = self.issues[inp["issueId"]]
            b = inp["blockingIssueId"]
            nodes = [n for n in x["blockedBy"]["nodes"] if n["id"] != b]
            if name == "AddBlockedBy":
                nodes.append({"id": b, "number": self.issues[b]["number"]})
            x["blockedBy"]["nodes"] = nodes
            field = "addBlockedBy" if name == "AddBlockedBy" else "removeBlockedBy"
            return {"data": {field: {"issue": {"id": x["id"]}}}}
        if name == "AddComment":
            self.issues[inp["subjectId"]]["_comments"].append(inp["body"])
            return {"data": {"addComment": {"commentEdge": {"node": {"id": "IC_new"}}}}}
        if name == "CreateField":
            fid = f"PVTF_lAHOFAKE0001zNEW{len(self.project['fields']['nodes']):03d}"
            f = {"__typename": "ProjectV2Field", "id": fid, "name": inp["name"], "dataType": inp["dataType"]}
            if inp.get("singleSelectOptions"):
                f["__typename"] = "ProjectV2SingleSelectField"
                f["options"] = [dict(o, id=f"{0xc0 + i:08x}") for i, o in enumerate(inp["singleSelectOptions"])]
            self.project["fields"]["nodes"].append(f)
            return {"data": {"createProjectV2Field": {"projectV2Field": {"id": fid, "name": f["name"]}}}}
        if name == "CreateView":
            vid = f"PVTV_lAHOFAKE0001z{len(self.project['views']['nodes']):03d}"
            self.project["views"]["nodes"].append({"id": vid, "name": inp["name"], "number": 99,
                                                   "layout": inp["layout"], "filter": None})
            return {"data": {"createProjectV2View": {"projectV2View": {"id": vid, "name": inp["name"]}}}}
        if name == "UpdateView":
            return {"data": {"updateProjectV2View": {"projectV2View": {"id": inp["viewId"]}}}}
        raise AssertionError(f"FakeGh: unknown mutation {name}")

    # -- what a person does on GitHub, for the cases
    def status_of(self, node: str) -> str | None:
        it = self.item(self.issues[node])
        for n in (it or {}).get("fieldValues", {}).get("nodes", []):
            if (n.get("field") or {}).get("name") == "Status":
                return n["name"]
        return None

    def set_status(self, node: str, option: str) -> None:
        f = next(f for f in self.project["fields"]["nodes"] if f["name"] == "Status")
        oid = next(o["id"] for o in f["options"] if o["name"] == option)
        self.set_value(self.item(self.issues[node]), f["id"], {"singleSelectOptionId": oid})

    def names(self) -> list[str]:
        return [n for n, _ in self.sent]


class Scn:
    """A temp repository with three tasks on phase 1, a config, and a fake GitHub."""

    def __init__(self, discover: str = "discover_user", winner: str = "repo") -> None:
        self._td = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self._td.name)
        self.T = load_task_module()
        r = self.root
        (r / "docs/templates").mkdir(parents=True)
        (r / "docs/tasks/active").mkdir(parents=True)
        (r / "docs/templates/TASK.md").write_text(self.T.TEMPLATE, encoding="utf-8")
        index = self.T.INDEX.replace("## Task index", "## Phases\n\n| Phase | Goal | Status |\n"
                                     "|-------|------|--------|\n| 1 | Ship billing | Active |\n\n"
                                     "## Task index")
        (r / "docs/tasks/master-plan.md").write_text(index, encoding="utf-8")
        for title, extra in (("Split billing", ["--priority", "P1"]),
                             ("Render invoices", ["--priority", "P0", "--deps", "TASK-001"]),
                             ("Totals report", ["--priority", "P2"])):
            self.task("new", title, "--owner", "dev", "--requested-by", f"user: {title.lower()}",
                      "--criterion", "invoices render", "--criterion", "totals match",
                      "--phase", "1", *extra)
        foreign = discover == "discover_foreign_status"
        cfg = {"schema": SCHEMA, "owner": "example-user", "owner_type": "user", "project": 1,
               "repo": "example-user/example-repo", "status_winner": winner, "milestones": False,
               "link_prs": True,
               "fields": {"status": "Status", "priority": "Priority", "task_id": "Task ID",
                          "owner_seat": "Owner seat"},
               "status_options": ({"Planned": "Backlog", "Active": "In progress",
                                   "Blocked": "Blocked", "Pending": "Pending", "Done": "Done"}
                                  if foreign else {s: s for s in STATES}),
               "labels": {"task": "task", "phase": "phase", "human_gate": "needs-human"}}
        write_atomic(r / CONFIG_REL, json.dumps(cfg, indent=2) + "\n")
        self.gh = FakeGh(discover)

    def close(self) -> None:
        self._td.cleanup()

    def task(self, *argv: str) -> int:
        ns = self.T.build_parser().parse_args(list(argv))
        try:
            with contextlib.redirect_stdout(io.StringIO()):
                return ns.fn(self.T.Board(self.root), ns)
        except self.T.Refused:
            return 1

    def run(self, *argv: str) -> tuple[int, str]:
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = main([*argv, "--target", str(self.root)], gh=self.gh)
        return rc, out.getvalue() + err.getvalue()

    def map(self) -> dict:
        return json.loads((self.root / MAP_REL).read_text(encoding="utf-8"))

    def map_bytes(self) -> bytes:
        return (self.root / MAP_REL).read_bytes()

    def node(self, key: str) -> str:
        m = self.map()
        return (m["phases"][key[6:]] if key.startswith("PHASE-") else m["tasks"][key])["node"]

    def issue(self, key: str) -> dict:
        return self.gh.issues[self.node(key)]

    def file(self, code: str) -> pathlib.Path:
        return self.T.Board(self.root).find(code)

    def text(self, code: str) -> str:
        return self.file(code).read_text(encoding="utf-8")

    def edit(self, code: str, old: str, new: str) -> None:
        p = self.file(code)
        p.write_text(p.read_text(encoding="utf-8").replace(old, new), encoding="utf-8")

    def tick(self, code: str) -> None:
        self.edit(code, "- [ ] invoices render", "- [x] invoices render")
        self.edit(code, "- [ ] totals match", "- [x] totals match")

    def status(self, code: str) -> str | None:
        return self.T.fm_get(self.text(code), "status")

    def snapshot(self) -> dict:
        return {p.relative_to(self.root).as_posix(): p.read_bytes()
                for p in self.root.rglob("*") if p.is_file()}


def self_test() -> list[str]:
    global MUTATION_GAP, RETRY_GAP, READ_PAGE, BOARD_GATE
    saved = (MUTATION_GAP, RETRY_GAP, READ_PAGE, BOARD_GATE)
    MUTATION_GAP = RETRY_GAP = 0
    BOARD_GATE = False
    dead: list[str] = []
    try:
        _self_test(dead)
    finally:
        MUTATION_GAP, RETRY_GAP, READ_PAGE, BOARD_GATE = saved
    return dead


def _self_test(dead: list[str]) -> None:
    def ok(cond, msg: str) -> None:
        if not cond:
            dead.append(msg)

    del FAKE_UPDATES[:]
    T = load_task_module()
    has_retitle = hasattr(T, "cmd_retitle")
    ok(has_retitle, "task.py has no `retitle` verb: GitHub title edits cannot be pulled (T3)")

    # -- pure pieces -------------------------------------------------------------------------
    ok(derive_status("Active", False, "OPEN", None, "Active") == ("Active", None), "6.1 unchanged")
    ok(derive_status("Active", False, "OPEN", None, "Done") == ("Done", None), "6.1 option changed")
    ok(derive_status("Active", False, "OPEN", None, "unmapped") == ("unmapped", None), "6.1 unmapped")
    ok(derive_status("Active", False, "CLOSED", "COMPLETED", "Active") == ("Done", None),
       "6.1 closed COMPLETED must read as Done")
    ok(derive_status("Active", False, "CLOSED", "NOT_PLANNED", "Active") == ("Pending", None),
       "6.1 closed NOT_PLANNED must read as Pending")
    ok(derive_status("Active", False, "CLOSED", "COMPLETED", "Blocked") == ("Blocked", "mixed-signal"),
       "6.1 closed with another option must be a mixed signal")
    ok(derive_status("Done", True, "OPEN", "REOPENED", "Done") == ("reopened", None), "6.1 reopened")
    ok(predict_state("Pending", "CLOSED", "NOT_PLANNED") == (True, "NOT_PLANNED"),
       "6.1.1 Pending accepts CLOSED NOT_PLANNED")
    ok(predict_state("Pending", "CLOSED", "COMPLETED") == (False, None), "6.1.1 Pending reopens COMPLETED")
    ok(predict_state("Done", "OPEN", None) == (True, "COMPLETED"), "6.1.1 Done closes")
    want = {"exists": True, "status": "Active", "closed": False, "fields": {"priority": "P1"},
            "labels_on": {"task"}, "labels_off": {"needs-human"}, "parent": "PHASE-1", "deps": {"TASK-001"}}
    ok(still_wanted(make_op("set_status", "TASK-002", status="Active"), want), "still_wanted: same status")
    ok(not still_wanted(make_op("set_status", "TASK-002", status="Done"), want),
       "still_wanted kept a status the repo moved away from")
    ok(not still_wanted(make_op("close", "TASK-002"), want), "still_wanted kept a close of an open task")
    ok(not still_wanted(make_op("comment", "TASK-002", kind="x", about="y", rev=1, text="t"), None),
       "still_wanted kept an action for a task that is gone")
    ok(not still_wanted(make_op("add_blocked_by", "TASK-002", dep="TASK-009"), want),
       "still_wanted kept a dependency the task no longer has")
    R = {"item": {"id": "i", "archived": False}, "fields": {"Status": "Active", "Priority": "P1"},
         "state": "OPEN", "reason": None, "labels": {"task": "L"}, "parent": "N1",
         "blocked_by": {"N2": 2}, "title": "t", "parsed": parse_body(""), "body": "", "comments": []}
    fn = {"status": "Status", "priority": "Priority", "task_id": "Task ID", "owner_seat": "Owner seat"}
    node_of = {"PHASE-1": "N1", "TASK-001": "N2"}.get
    ok(already_true(make_op("set_status", "TASK-002", status="Active"), R, node_of, fn, lambda s: s),
       "already_true: status already set")
    ok(not already_true(make_op("set_status", "TASK-002", status="Done"), R, node_of, fn, lambda s: s),
       "already_true claimed a status GitHub does not show")
    ok(already_true(make_op("set_parent", "TASK-002", parent="PHASE-1"), R, node_of, fn, lambda s: s)
       and already_true(make_op("add_blocked_by", "TASK-002", dep="TASK-001"), R, node_of, fn, lambda s: s),
       "already_true: parent and dependency already in place")
    ok(not already_true(make_op("close", "TASK-002"), R, node_of, fn, lambda s: s),
       "already_true claimed an open issue is closed")
    m1 = dump_map({"schema": 1, "repo_id": "R", "project_id": "P", "phases": {},
                   "tasks": {"TASK-010": {"rev": 1}, "TASK-9": {"rev": 2}}})
    ok(m1.index('"TASK-9"') < m1.index('"TASK-010"'), "map entries are not sorted by numeric code")

    # -- a code with a letter is a task of its own ----------------------------------------------
    ok(sorted(["TASK-049", "TASK-048b", "TASK-9", "TASK-048"], key=code_num)
       == ["TASK-9", "TASK-048", "TASK-048b", "TASK-049"], "TASK-048b does not sort after TASK-048")
    s = Scn()
    try:
        split = s.file("TASK-001").read_text(encoding="utf-8")
        split = split.replace("TASK-001", "TASK-001b").replace("Split billing", "Split refunds")
        split = re.sub(r"(?m)^deps:.*$", "deps: TASK-001", split)
        (s.root / "docs/tasks/active/TASK-001b-split-refunds.md").write_text(split, encoding="utf-8")
        p3 = s.file("TASK-003")
        p3.write_text(re.sub(r"(?m)^deps:.*$", "deps: TASK-001b", p3.read_text(encoding="utf-8")),
                      encoding="utf-8")
        index = s.root / "docs/tasks/master-plan.md"
        rows = index.read_text(encoding="utf-8").split("\n")
        at = next(i for i, l in enumerate(rows) if l.startswith("| TASK-001 "))
        rows.insert(at + 1, rows[at].replace("TASK-001", "TASK-001b").replace("Split billing", "Split refunds"))
        index.write_text("\n".join(rows), encoding="utf-8")
        rc, out = s.run("push")
        got = set(s.map()["tasks"])
        ok(rc == 0 and got == {"TASK-001", "TASK-001b", "TASK-002", "TASK-003"},
           f"TASK-001b is not a task of its own: {rc} {sorted(got)} {out[-300:]}")
        if "TASK-001b" in got:
            ok(s.issue("TASK-001b")["title"] == "TASK-001b: Split refunds", "TASK-001b title not pushed")
            ok({b["id"] for b in s.issue("TASK-003")["blockedBy"]["nodes"]} == {s.node("TASK-001b")},
               "a dependency on TASK-001b was not pushed as blockedBy")
            mk = parse_body(s.issue("TASK-001b")["body"])["marker"]
            ok(mk is not None and mk["id"] == "TASK-001b", "the marker of TASK-001b is not read back")
            nsent = len(s.gh.sent)
            rc, out = s.run("sync")
            ok(rc == 0 and len(s.gh.sent) == nsent, f"a second sync with TASK-001b sent something: {out[-300:]}")
    finally:
        s.close()

    # -- B0: the first push creates everything; unmanaged issues are only listed ----------------
    s = Scn()
    try:
        rc, out = s.run("push")
        names = s.gh.names()
        ok(rc == 0, f"first push exit {rc}: {out[-400:]}")
        ok(names.count("CreateIssue") == 4, f"first push sent {names.count('CreateIssue')} creates, want 4")
        ok(names.count("Fields") == 4, f"field writes not batched one request per item: {names.count('Fields')}")
        ok("#102 has label task and no marker" in out and "/new-task" in out,
           "an unmanaged issue with label task was not listed (X11)")
        ok(not any(n == "UpdateIssue" for n in names), "first push sent an avoidable updateIssue")
        m = s.map()
        ok(set(m["tasks"]) == {"TASK-001", "TASK-002", "TASK-003"} and set(m["phases"]) == {"1"},
           "map does not hold the three tasks and the phase")
        t2 = s.issue("TASK-002")
        ok(MARKER_RE.match(t2["body"].split("\n")[0]) is not None, "created issue has no marker")
        ok({b["id"] for b in t2["blockedBy"]["nodes"]} == {s.node("TASK-001")}, "deps not pushed as blockedBy")
        ok(t2["parent"] and t2["parent"]["id"] == s.node("PHASE-1"), "task is not a sub-issue of its phase")
        ok(f"#{s.issue('TASK-001')['number']} (TASK-001)" in t2["body"], "dependency not linked by number")
        ok(s.gh.status_of(s.node("TASK-001")) == "Planned", "Status option not set on create")
        txt = (s.root / MAP_REL).read_text(encoding="utf-8")
        ok(not re.search(r"\d{4}-\d{2}-\d{2}|T\d{2}:\d{2}", txt), "map carries a date or time (I-10)")
        ok(sum(1 for l in txt.splitlines() if l.strip().startswith('"TASK-')) == 3,
           "map is not one line per task entry (I-10)")
        ok(dump_map(json.loads(txt)) == txt, "map serialisation is not stable (I-10)")
        ok(len(s.gh.sent) > 0, "meta: the fake recorded no mutation in a push case")
        # I-1: a second sync with nothing changed sends nothing and leaves the map as it was
        before, nsent = s.map_bytes(), len(s.gh.sent)
        rc, out = s.run("sync")
        ok(rc == 0 and len(s.gh.sent) == nsent, f"I-1 second sync sent {s.gh.names()[nsent:]}")
        ok(s.map_bytes() == before, "I-1 second sync changed the map")
        # offline commands
        rc, out = s.run("check")
        ok(rc == 0 and "check: ok" in out, f"check on a clean board: {out}")
        rc, out = s.run("status")
        ok(rc == 0 and out.strip() == "", f"status printed on a clean board: {out}")
        rc, out = s.run("issue", "TASK-002")
        ok(rc == 0 and out.strip() == str(t2["number"]), "issue did not print the number")
        ok(s.run("issue", "TASK-099")[0] == 1, "issue of an unknown task did not exit 1")
        # M-A1: assignees are GitHub's: never written, never stored
        s.issue("TASK-001")["assignees"]["nodes"].append({"login": "example-assignee"})
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok(len(s.gh.sent) == nsent and "example-assignee" not in s.map_bytes().decode(),
           "M-A1 an assignee change caused a write or was stored")
        rc, out = s.run("plan", "--json")
        ok(rc == 0 and json.loads(out)["assignees"].get("TASK-001") == ["example-assignee"],
           "plan --json does not show assignees read-only")
        # M-S2: local Done pushes the option, closes, and bumps the marker rev
        rev0 = s.map()["tasks"]["TASK-001"]["rev"]
        s.tick("TASK-001")
        s.task("move", "TASK-001", "Done", "--note", "PR 7")
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        new = s.gh.names()[nsent:]
        iss = s.issue("TASK-001")
        ok(rc == 0 and s.gh.status_of(s.node("TASK-001")) == "Done", f"M-S2 Done not pushed: {out}")
        ok(iss["state"] == "CLOSED" and iss["stateReason"] == "COMPLETED", "M-S2 issue not closed COMPLETED")
        mk = parse_body(iss["body"])["marker"]
        ok("UpdateIssue" in new and mk and mk["rev"] == rev0 + 1 and mk["status"] == "Done",
           f"M-S2 marker not rewritten with rev+1 ({mk and mk['rev']} vs {rev0})")
        ok(s.map()["tasks"]["TASK-001"]["base"]["status"] == "Done", "M-S2 base not Done")
        # status command sees a local change
        s.task("log", "TASK-003", "worked", "ok")
        s.edit("TASK-003", "Totals report", "Totals report v2")
        rc, out = s.run("status")
        ok("1 local changes not pushed" in out, f"status missed a local change: {out}")
        s.edit("TASK-003", "Totals report v2", "Totals report")
        # M-S10: reopened on GitHub while Done in the repo
        s.gh.issues[s.node("TASK-001")].update(state="OPEN", stateReason="REOPENED")
        rc, out = s.run("sync")
        ok(rc == 1 and s.issue("TASK-001")["state"] == "CLOSED" and s.status("TASK-001") == "Done"
           and "REJECT" in out and any("kind=reject" in c for c in s.issue("TASK-001")["_comments"]),
           f"M-S10 reopen not rejected: {out}")
        # M-S3: a GitHub move the repo accepts is pulled through task.py
        s.gh.set_status(s.node("TASK-002"), "Active")
        rc, out = s.run("sync")
        ok(rc == 0 and s.status("TASK-002") == "Active"
           and s.T.Board(s.root).row_status("TASK-002") == "Active", f"M-S3 not pulled: {out}")
        ok("gh-sync" in s.text("TASK-002") and "issue #" in s.text("TASK-002"), "M-S3 no log row by gh-sync")
        ok(s.map()["tasks"]["TASK-002"]["base"]["status"] == "Active", "M-S3 base not Active")
        # M-S4: a GitHub move task.py refuses is rejected; I-6: its comment is posted once
        s.gh.set_status(s.node("TASK-003"), "Done")
        rc, out = s.run("sync")
        c3 = s.issue("TASK-003")["_comments"]
        ok(rc == 1 and s.status("TASK-003") == "Planned" and s.gh.status_of(s.node("TASK-003")) == "Planned"
           and "REJECT" in out and len(c3) == 1 and "kind=reject" in c3[0], f"M-S4 not rejected: {out}")
        s.gh.set_status(s.node("TASK-003"), "Done")
        rc, out = s.run("sync")
        ok(len(s.issue("TASK-003")["_comments"]) == 1, "I-6 the same reject comment was posted twice")
        s.run("sync")
        # M-S5: both sides moved to the same state
        s.gh.set_status(s.node("TASK-003"), "Active")
        s.task("move", "TASK-003", "Active")
        rev3, nsent = s.map()["tasks"]["TASK-003"]["rev"], len(s.gh.sent)
        rc, out = s.run("sync")
        ok(not any(n == "Fields" for n in s.gh.names()[nsent:]) and
           s.map()["tasks"]["TASK-003"]["rev"] == rev3 + 1, f"M-S5 converge wrote a field or kept rev: {out}")
        # M-S6: changed on both sides, repo wins
        s.task("move", "TASK-003", "Blocked", "--note", "waiting on the pricing team")
        s.gh.set_status(s.node("TASK-003"), "Done")
        s.gh.issues[s.node("TASK-003")].update(state="CLOSED", stateReason="COMPLETED")
        rc, out = s.run("sync")
        i3 = s.issue("TASK-003")
        ok(rc == 1 and s.gh.status_of(s.node("TASK-003")) == "Blocked" and i3["state"] == "OPEN"
           and "CONFLICT TASK-003 status" in out and any("kind=conflict" in c for c in i3["_comments"]),
           f"M-S6 not resolved repo-wins: {out}")
        # M-ONE: one-way fields
        p = s.root / "docs/tasks/master-plan.md"
        p.write_text(p.read_text(encoding="utf-8").replace("| 1 | Ship billing | Active |",
                     "| 1 | Ship billing | Active |\n| 2 | Report totals | Active |"), encoding="utf-8")
        f3 = s.file("TASK-003")
        t3 = f3.read_text(encoding="utf-8")
        t3 = re.sub(r"(?m)^priority: .*$", "priority: P0", t3)
        t3 = re.sub(r"(?m)^owner: .*$", "owner: qa", t3)
        t3 = re.sub(r"(?m)^phase: .*$", "phase: 2", t3)
        t3 = re.sub(r"(?m)^deps: .*$", "deps: TASK-001", t3)
        t3 = re.sub(r"(?m)^status: .*$", "status: Blocked\nhuman_gate: pricing decision", t3)
        f3.write_text(t3, encoding="utf-8")
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        sent = s.gh.sent[nsent:]
        n3 = s.node("TASK-003")
        item3 = s.gh.item(s.gh.issues[n3])["id"]
        f3req = [v for n, v in sent if n == "Fields" and any(x["itemId"] == item3 for x in v.values())]
        ok(len(f3req) == 1 and len(f3req[0]) == 2, f"M-ONE priority and owner not one Fields request: {f3req}")
        ok(any(n == "AddLabels" and v["input"]["labelableId"] == n3 for n, v in sent), "M-ONE needs-human not added")
        ok(any(n == "AddBlockedBy" and v["input"]["issueId"] == n3 for n, v in sent), "M-ONE blockedBy not added")
        ok(any(n == "AddSubIssue" and v["input"]["subIssueId"] == n3 and v["input"]["replaceParent"]
               for n, v in sent), "M-ONE parent not moved with replaceParent")
        ok(s.issue("TASK-003")["parent"]["id"] == s.node("PHASE-2"), "M-ONE parent is not phase 2")
        # unlink --close
        rc, out = s.run("unlink", "TASK-003", "--close")
        i3 = s.gh.issues[n3]
        ok(rc == 0 and "TASK-003" not in s.map()["tasks"] and parse_body(i3["body"])["marker"] is None
           and BEGIN not in i3["body"] and i3["stateReason"] == "NOT_PLANNED", f"unlink --close: {out}")
    finally:
        s.close()

    # -- rebuild-map reproduces the map from the markers -----------------------------------------
    s = Scn()
    try:
        s.run("push")
        s.task("move", "TASK-002", "Active")
        s.run("sync")
        def no_option(m: dict) -> dict:
            for b in ("phases", "tasks"):
                for e in m[b].values():
                    e["base"].pop("option", None)
            return m
        before = no_option(s.map())
        (s.root / MAP_REL).unlink()
        rc, out = s.run("pull", "--rebuild-map")
        ok(rc == 0 and s.map() == before, f"rebuild-map did not reproduce the map: {out}")
        s.run("sync")
        # I-8 (a) k > m: a map older than the marker takes the marker's base and is rewritten
        old = s.map_bytes()
        s.task("move", "TASK-002", "Blocked", "--note", "needs the pricing call")
        s.run("sync")
        rev_new = s.map()["tasks"]["TASK-002"]["rev"]
        (s.root / MAP_REL).write_bytes(old)
        rc, out = s.run("sync")
        ok(s.map()["tasks"]["TASK-002"]["rev"] == rev_new and s.status("TASK-002") == "Blocked",
           f"I-8 k>m: entry not rewritten from the marker: {out}")
        # I-8 (b) m > k: the marker is rewritten
        m = s.map()
        m["tasks"]["TASK-002"]["rev"] = 9
        write_atomic(s.root / MAP_REL, dump_map(m))
        s.run("sync")
        ok(parse_body(s.issue("TASK-002")["body"])["marker"]["rev"] == 9, "I-8 m>k: marker not rewritten")
        # I-8 (c) same rev, different content
        m = s.map()
        m["tasks"]["TASK-002"]["base"]["body"] = "000000000000"
        write_atomic(s.root / MAP_REL, dump_map(m))
        rc, out = s.run("plan")
        ok("base-mismatch TASK-002" in out, f"I-8 equal rev, different content not reported: {out}")
    finally:
        s.close()

    # -- I-9: the stale-map sequence CI produces between bot PR merges ---------------------------
    s = Scn()
    try:
        s.run("push")
        s.task("move", "TASK-001", "Active")
        s.run("sync")
        stale = s.map_bytes()
        s.tick("TASK-001")
        s.task("move", "TASK-001", "Done", "--note", "PR 9")
        s.run("sync")
        current = s.map_bytes()
        (s.root / MAP_REL).write_bytes(stale)
        s.task("move", "TASK-001", "Active")
        rc, out = s.run("sync")
        ok(s.status("TASK-001") == "Active" and s.gh.status_of(s.node("TASK-001")) == "Done"
           and "waits in a board PR" in out,
           f"I-9 a stale map did not hold the task until the board PR merges: {out}")
        (s.root / MAP_REL).write_bytes(current)
        rc, out = s.run("sync")
        ok(s.status("TASK-001") == "Active" and s.gh.status_of(s.node("TASK-001")) == "Active"
           and s.issue("TASK-001")["state"] == "OPEN",
           f"I-9 once the map caught up, the local change was not pushed: {out}")
    finally:
        s.close()

    # -- winner github (M-S7, M-S7b) -----------------------------------------------------------
    s = Scn(winner="github")
    try:
        s.run("push")
        s.tick("TASK-001")
        s.task("move", "TASK-001", "Active")
        s.gh.set_status(s.node("TASK-001"), "Done")
        rc, out = s.run("sync")
        ok(s.status("TASK-001") == "Done" and s.gh.status_of(s.node("TASK-001")) == "Done"
           and "github wins" in out, f"M-S7 GitHub did not win: {out}")
        s.task("move", "TASK-002", "Active")
        s.gh.set_status(s.node("TASK-002"), "Done")
        rc, out = s.run("sync")
        ok(rc == 1 and s.status("TASK-002") == "Active" and s.gh.status_of(s.node("TASK-002")) == "Active"
           and any("kind=conflict" in c for c in s.issue("TASK-002")["_comments"]),
           f"M-S7b a refused GitHub win did not fall back to repo wins: {out}")
    finally:
        s.close()

    # -- closing on GitHub (M-CL1, M-CL2) --------------------------------------------------------
    s = Scn()
    try:
        s.run("push")
        s.tick("TASK-002")
        x = s.issue("TASK-002")
        x.update(state="CLOSED", stateReason="COMPLETED")
        x["closedByPullRequestsReferences"]["nodes"].append(
            {"number": 77, "state": "MERGED", "merged": True, "url": "https://example.invalid/pull/77"})
        rc, out = s.run("sync")
        ok(s.status("TASK-002") == "Done" and "PR #77" in s.text("TASK-002"),
           f"M-CL1 closed COMPLETED not pulled as Done with the PR: {out}")
        s.issue("TASK-003").update(state="CLOSED", stateReason="NOT_PLANNED")
        rc, out = s.run("sync")
        ok(s.status("TASK-003") == "Pending" and s.file("TASK-003").parent.name == "pending",
           f"M-CL2 closed NOT_PLANNED not pulled as Pending: {out}")
        nsent = len(s.gh.sent)
        s.run("sync")
        ok(s.issue("TASK-003")["state"] == "CLOSED" and "ReopenIssue" not in s.gh.names()[nsent:],
           "M-CL2 a Pending task's not-planned issue was reopened")
    finally:
        s.close()

    # -- titles (M-T2..T6) and bodies (M-B2..B5) -------------------------------------------------
    s = Scn()
    try:
        s.run("push")
        s.issue("TASK-001")["title"] = "Split billing"
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok(s.issue("TASK-001")["title"] == "TASK-001: Split billing" and "title" not in out,
           f"M-T6 prefix not restored silently: {out}")
        if has_retitle:
            s.task("retitle", "TASK-001", "Split the billing module")
            s.run("sync")
            ok(s.issue("TASK-001")["title"] == "TASK-001: Split the billing module", "M-T2 title not pushed")
            s.issue("TASK-002")["title"] = "TASK-002: Render all invoices"
            rc, out = s.run("sync")
            t = s.text("TASK-002")
            ok('title: "TASK-002: Render all invoices"' in t and "# TASK-002: Render all invoices" in t
               and s.T.Board(s.root).rows()["TASK-002"][1] == "Render all invoices",
               f"M-T3 title not pulled into all three places: {out}")
            s.task("retitle", "TASK-001", "Billing split A")
            s.issue("TASK-001")["title"] = "TASK-001: Billing split B"
            rc, out = s.run("sync")
            ok(rc == 1 and "CONFLICT TASK-001 title" in out and
               s.issue("TASK-001")["title"] == "TASK-001: Billing split A", f"M-T5 repo did not win: {out}")
        tail = "\n\nNotes from the team.\r\nSecond line."
        x = s.issue("TASK-002")
        x["body"] += tail
        nsent = len(s.gh.sent)
        s.run("sync")
        ok(len(s.gh.sent) == nsent, "M-B6 text after the end marker caused a write")
        s.edit("TASK-002", "<One sentence describing the desired outcome.>", "Invoices render as PDF.")
        s.edit("TASK-002", "## Goal\n\nRender invoices", "## Goal\n\nInvoices render as PDF")
        s.run("sync")
        ok("Invoices render as PDF" in x["body"] and x["body"].endswith(tail),
           "M-B2 body not pushed, or the text after the end marker changed")
        x["body"] = x["body"].replace("- [ ] invoices render", "- [x] invoices render")
        rc, out = s.run("sync")
        ok(rc == 1 and "CONFLICT TASK-002 body" in out and "tick criteria in the task file" in out
           and "- [ ] invoices render" in x["body"], f"M-B3 managed-block edit not overwritten: {out}")
        rc, out = s.run("sync")
        ok(rc == 0 and "CONFLICT" not in out, f"M-B3 reported twice: {out}")
        x["body"] = x["body"].replace(BEGIN + "\n", "").replace("\n" + END, "")
        rc, out = s.run("sync")
        ok("re-wrapped" in out and BEGIN in x["body"] and END in x["body"], f"M-B5 not re-wrapped: {out}")
    finally:
        s.close()

    # -- deletion and removal (M-X3..X15) --------------------------------------------------------
    s = Scn()
    try:
        s.run("push")
        m = s.map()
        node2 = m["tasks"]["TASK-002"]["node"]
        del m["tasks"]["TASK-002"]
        write_atomic(s.root / MAP_REL, dump_map(m))
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok("adopted" in out and s.map()["tasks"]["TASK-002"]["node"] == node2
           and "CreateIssue" not in s.gh.names()[nsent:], f"M-X3 not adopted by marker: {out}")
        lab = [l for l in s.issue("TASK-001")["labels"]["nodes"] if l["name"] != "task"]
        s.issue("TASK-001")["labels"]["nodes"] = lab
        s.run("sync")
        ok("task" in {l["name"] for l in s.issue("TASK-001")["labels"]["nodes"]}, "M-X15 label not re-added")
        dup = copy.deepcopy(s.issue("TASK-001"))
        dup.update(id="I_kwDOFAKE001zDUP001", number=900, projectItems={"nodes": []})
        s.gh.issues[dup["id"]] = dup
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok(rc == 1 and "duplicate-marker TASK-001" in out and
           not any(v.get("input", {}).get("id") == dup["id"] for _, v in s.gh.sent[nsent:]),
           f"M-X13 duplicate marker not reported or touched: {out}")
        del s.gh.issues[dup["id"]]
        orphan = copy.deepcopy(s.issue("TASK-001"))
        orphan.update(id="I_kwDOFAKE001zORP001", number=901, projectItems={"nodes": []})
        orphan["body"] = orphan["body"].replace("id=TASK-001", "id=TASK-099")
        s.gh.issues[orphan["id"]] = orphan
        rc, out = s.run("plan")
        ok("orphan-marker TASK-099" in out, f"M-X10 orphan marker not reported: {out}")
        del s.gh.issues[orphan["id"]]
        s.issue("TASK-003")["projectItems"]["nodes"][0]["isArchived"] = True
        rc, out = s.run("sync")
        ok("archived" in out, "M-X7 archived item not reported")
        rc, out = s.run("sync")
        ok("archived" not in out, "M-X7 archived reported more than once")
        f3 = s.file("TASK-003")
        f3.write_text(re.sub(r"(?m)^priority: .*$", "priority: P0", f3.read_text(encoding="utf-8")),
                      encoding="utf-8")
        nsent = len(s.gh.sent)
        s.run("sync")
        ok(not any(n == "Fields" for n in s.gh.names()[nsent:]), "M-X7 a field of an archived item was written")
        s.issue("TASK-003")["projectItems"]["nodes"] = []
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok("item-removed TASK-003" in out and "AddItem" not in s.gh.names()[nsent:]
           and s.map()["tasks"]["TASK-003"]["item"] is None, f"M-X6 removed item re-added: {out}")
        rc, out = s.run("push", "--readd", "TASK-003")
        ok("AddItem" in s.gh.names(), f"M-X6 --readd did not add the item back: {out}")
        s.issue("TASK-003")["_repo"] = "R_kgDOOTHER1"
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok(rc == 1 and "remote-moved TASK-003" in out and len(s.gh.sent) == nsent, f"M-X5: {out}")
        s.issue("TASK-003")["_repo"] = s.gh.repo_id
        del s.gh.issues[s.node("TASK-003")]
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok(rc == 1 and "remote-deleted TASK-003" in out and "CreateIssue" not in s.gh.names()[nsent:],
           f"M-X4 a deleted issue was recreated or not reported: {out}")
        rc, out = s.run("push", "--recreate", "TASK-003")
        ok(s.gh.names()[nsent:].count("CreateIssue") == 1 and s.node("TASK-003") in s.gh.issues,
           f"M-X4 --recreate did not create once: {out}")
        board = s.root / "docs/tasks/master-plan.md"
        s.file("TASK-002").unlink()
        board.write_text("\n".join(l for l in board.read_text(encoding="utf-8").split("\n")
                                   if not l.startswith("| TASK-002 ")), encoding="utf-8")
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok(rc == 1 and "local-missing TASK-002" in out and "CloseIssue" not in s.gh.names()[nsent:],
           f"M-X8 a missing task file closed its issue or was not reported: {out}")
        del s.gh.issues[s.node("TASK-002")]
        rc, out = s.run("sync")
        ok("TASK-002" not in s.map()["tasks"], f"M-X9 entry not dropped: {out}")
    finally:
        s.close()

    # -- unmapped option on a project with its own Status names (M-S8) ---------------------------
    s = Scn(discover="discover_foreign_status")
    try:
        rc, out = s.run("push")
        ok(rc == 0 and s.gh.status_of(s.node("TASK-001")) == "Backlog", f"foreign mapping not used: {out}")
        s.gh.set_status(s.node("TASK-001"), "In review")
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok("unmapped-status TASK-001" in out and len(s.gh.sent) == nsent and s.status("TASK-001") == "Planned",
           f"M-S8 unmapped option changed something: {out}")
    finally:
        s.close()

    # -- outbox: offline, replay, obsolete, crashes (I-2..I-5, I-11) -----------------------------
    s = Scn()
    try:
        s.run("push")
        s.task("move", "TASK-001", "Active")
        s.task("new", "Fourth task", "--owner", "dev", "--requested-by", "user: a fourth",
               "--criterion", "one", "--criterion", "two", "--phase", "1")
        s.gh.offline = True
        s.gh.offline_stderr = "error connecting to api.github.com ghp_" + "a" * 36 + "\n"
        rc, out = s.run("push")
        ob = s.root / OUTBOX_REL
        ok(rc == 3 and ob.is_file() and "create_issue" in ob.read_text(encoding="utf-8"),
           f"I-2 offline push did not queue: {out}")
        ok("ghp_" not in out and "<redacted>" in out, "I-11 a token-shaped string reached the output")
        saved = ob.read_bytes()
        s.gh.offline = False
        rc, out = s.run("push")
        ok(rc == 0 and not ob.exists() and s.gh.status_of(s.node("TASK-001")) == "Active"
           and "TASK-004" in s.map()["tasks"], f"I-2 drain failed: {out}")
        before, nsent = s.map_bytes(), len(s.gh.sent)
        ob.write_bytes(saved)
        rc, out = s.run("push")
        ok(len(s.gh.sent) == nsent and s.map_bytes() == before and not ob.exists(),
           f"I-2 replaying a drained outbox sent {s.gh.names()[nsent:]}")
        # I-3: a queued Done the repo moved away from is dropped as obsolete
        s.tick("TASK-001")
        s.task("move", "TASK-001", "Done", "--note", "PR 3")
        s.gh.offline = True
        s.run("push")
        s.gh.offline = False
        s.task("move", "TASK-001", "Active")
        rc, out = s.run("push")
        ok("obsolete" in out and s.gh.status_of(s.node("TASK-001")) == "Active"
           and s.issue("TASK-001")["state"] == "OPEN", f"I-3 obsolete Done not dropped: {out}")
        # I-4: the transport fails after createIssue applied: the next run adopts, never twice
        s.task("new", "Fifth task", "--owner", "dev", "--requested-by", "user: a fifth",
               "--criterion", "one", "--criterion", "two")
        s.gh.fail["CreateIssue"] = "after"
        rc, out = s.run("push")
        ok(rc == 3 and "TASK-005" not in s.map()["tasks"], f"I-4 crash not reported as exit 3: {out}")
        rc, out = s.run("push")
        made = [v for n, v in s.gh.sent if n == "CreateIssue" and "id=TASK-005" in v["input"]["body"]]
        ok(len(made) == 1 and "TASK-005" in s.map()["tasks"], f"I-4 {len(made)} issues for one task: {out}")
        # I-5: createIssue times out without applying: the next run creates once
        s.task("new", "Sixth task", "--owner", "dev", "--requested-by", "user: a sixth",
               "--criterion", "one", "--criterion", "two")
        s.gh.fail["CreateIssue"] = "before"
        rc, out = s.run("push")
        rc2, out2 = s.run("push")
        made = [v for n, v in s.gh.sent if n == "CreateIssue" and "id=TASK-006" in v["input"]["body"]]
        ok(rc == 3 and rc2 == 0 and len(made) == 1, f"I-5 create after a timeout: {len(made)} ({out2})")
        # I-11: scope and rate errors
        s.gh.fail["Discover"] = "error_scope"
        rc, out = s.run("plan")
        # The advice depends on where it runs (a CI runner gets the PROJECT_TOKEN advice), so the
        # case asserts the advice for this environment, then both texts directly.
        ci = os.environ.get("GITHUB_ACTIONS") == "true"
        want = "PROJECT_TOKEN" if ci else "gh auth refresh -s project"
        ok(rc == 2 and want in out and "Traceback" not in out, f"I-11 scope: {out}")
        saved = os.environ.get("GITHUB_ACTIONS")
        try:
            os.environ["GITHUB_ACTIONS"] = "true"
            in_ci = scope_message()
            os.environ.pop("GITHUB_ACTIONS")
            local = scope_message()
        finally:
            if saved is None:
                os.environ.pop("GITHUB_ACTIONS", None)
            else:
                os.environ["GITHUB_ACTIONS"] = saved
        ok("PROJECT_TOKEN" in in_ci and "gh auth refresh -s project" in local,
           f"I-11 scope advice: CI {in_ci!r}, local {local!r}")
        s.task("move", "TASK-002", "Active")
        s.gh.fail["Read"] = "error_rate"
        rc, out = s.run("push")
        ok(rc == 3 and (s.root / OUTBOX_REL).is_file(), f"I-11 rate limit did not keep the outbox: {out}")
        s.run("push")
        # I-12: plan and --dry-run write nothing and send nothing
        s.task("move", "TASK-002", "Blocked", "--note", "waiting on the API team")
        s.gh.set_status(s.node("TASK-003"), "Active")
        snap, nsent = s.snapshot(), len(s.gh.sent)
        for argv in (["plan"], ["push", "--dry-run"], ["pull", "--dry-run"], ["plan", "--json"]):
            s.run(*argv)
        ok(len(s.gh.sent) == nsent, f"I-12 a dry run sent {s.gh.names()[nsent:]}")
        ok(s.snapshot() == snap, "I-12 a dry run wrote a file")
    finally:
        s.close()

    # -- a drifted board is not pushed ----------------------------------------------------------
    if (HERE / "board-check.py").is_file():
        s = Scn()
        try:
            global BOARD_GATE
            BOARD_GATE = True
            s.T.Board(s.root).set_row_status("TASK-001", "Done")
            rc, out = s.run("push")
            ok(rc == 2 and not s.gh.sent and "board-check" in out, f"a drifted board was pushed: {out}")
        finally:
            BOARD_GATE = False
            s.close()

    # -- I-7: two-page read ---------------------------------------------------------------------
    s = Scn()
    try:
        s.run("push")
        global READ_PAGE
        READ_PAGE = 4
        rc, out = s.run("plan")
        ok("#105 has label task" in out and "#102 has label task" in out,
           f"I-7 page 2 of the read was not merged: {out}")
    finally:
        s.close()

    # -- setup on an existing project -----------------------------------------------------------
    s = Scn()
    try:
        (s.root / CONFIG_REL).unlink()
        s.gh.project["fields"]["nodes"] = [f for f in s.gh.project["fields"]["nodes"]
                                           if f["name"] != "Task ID"]
        rc, out = s.run("setup", "--project", "1", "--repo", "example-user/example-repo", "--yes")
        cfg = json.loads((s.root / CONFIG_REL).read_text(encoding="utf-8"))
        ok(rc == 0 and cfg["owner"] == "example-user" and cfg["status_options"]["Done"] == "Done",
           f"setup did not write the config: {out}")
        ok([n for n, _ in s.gh.sent] == ["CreateField"] and s.gh.sent[0][1]["input"]["name"] == "Task ID",
           f"setup did not create exactly the missing field: {s.gh.names()}")
        ok(sum(1 for c in s.gh.cli_calls if c[:2] == ["label", "create"]) == 3, "setup did not create the labels")
        ok((s.root / MAP_REL).is_file(), "setup did not write an empty map")
        rc, out = s.run("push")
        ok(rc == 0, f"push after setup: {out}")
    finally:
        s.close()

    # -- N-2: a change pulled on the board PR branch is not pushed back from the default branch ----
    s = Scn()
    try:
        s.run("push")

        def docs() -> dict:
            return {k: v for k, v in s.snapshot().items() if k.startswith("docs/")}

        def restore(snap: dict) -> None:
            for k in docs():
                if k not in snap:
                    (s.root / k).unlink()
            for k, v in snap.items():
                (s.root / k).parent.mkdir(parents=True, exist_ok=True)
                (s.root / k).write_bytes(v)

        main_branch = docs()
        if has_retitle:
            s.issue("TASK-001")["title"] = "TASK-001: Split billing in two"
        s.gh.set_status(s.node("TASK-003"), "Active")
        s.run("sync")                                   # CI on the PR branch pulls both
        pr_branch = docs()
        ok(s.status("TASK-003") == "Active", "N-2 setup: the status was not pulled")
        restore(main_branch)                            # the next run happens on the default branch
        nsent = len(s.gh.sent)
        rc, out = s.run("sync")
        ok(len(s.gh.sent) == nsent and s.gh.status_of(s.node("TASK-003")) == "Active"
           and (not has_retitle or s.issue("TASK-001")["title"] == "TASK-001: Split billing in two")
           and "TASK-003: #" in out and "waits in a board PR" in out and rc == 0,
           f"N-2 a change waiting in the board PR was pushed back: {s.gh.names()[nsent:]} {out}")
        ok(docs() == main_branch, "N-2 the run on the default branch wrote the board")
        restore(pr_branch)                              # the PR merges
        rc, out = s.run("sync")
        ok(len(s.gh.sent) == nsent and rc == 0 and "waits" not in out,
           f"N-2 after the merge the board is not in sync: {s.gh.names()[nsent:]} {out}")
    finally:
        s.close()

    # -- N-1: a mutation is done only when GitHub confirms it ------------------------------------
    s = Scn()
    try:
        s.run("push")
        s.tick("TASK-001")
        s.task("move", "TASK-001", "Done", "--note", "PR 1")
        s.gh.fail["CloseIssue"] = "error_not_found"
        rc, out = s.run("push")
        ob = s.root / OUTBOX_REL
        e = s.map()["tasks"]["TASK-001"]
        ok(rc == 1 and e["base"].get("closed") is False and s.issue("TASK-001")["state"] == "OPEN"
           and ob.is_file() and '"close"' in ob.read_text(encoding="utf-8"),
           f"N-1 a close answered NOT_FOUND was taken as done: {out}")
        rc, out = s.run("push")
        ok(rc == 0 and s.issue("TASK-001")["state"] == "CLOSED"
           and s.map()["tasks"]["TASK-001"]["base"]["closed"] is True,
           f"N-1 the close kept in the outbox did not go out on the next run: {out}")
        s.task("move", "TASK-001", "Active")
        s.gh.fail["ReopenIssue"] = "unconfirmed"
        rc, out = s.run("push")
        ok(rc == 1 and s.map()["tasks"]["TASK-001"]["base"]["closed"] is True
           and '"reopen"' in ob.read_text(encoding="utf-8"),
           f"N-1 an unconfirmed reopen updated the map or left the outbox: {out}")
        s.run("push")
        s.task("move", "TASK-002", "Blocked", "--note", "waits on legal", "--human-gate", "legal sign-off")
        s.gh.fail["AddLabels"] = "unconfirmed"
        rc, out = s.run("push")
        ok(rc == 1 and '"add_label"' in ob.read_text(encoding="utf-8")
           and "needs-human" not in {l["name"] for l in s.issue("TASK-002")["labels"]["nodes"]},
           f"N-1 an unconfirmed label write was dropped from the outbox: {out}")
        for name in ("Discover", "Resolve"):
            ok(name in [op_name(q) for q in (Q_DISCOVER, Q_RESOLVE)], "N-1 query names")
        try:
            classify(1, FIXTURES["error_not_found"], "")
            ok(False, "N-1 classify accepted NOT_FOUND where no read expects it")
        except SyncError:
            pass
        ok(classify(1, FIXTURES["error_not_found"], "", allow_not_found=True)["errors"],
           "N-1 a read that expects NOT_FOUND lost its data")
    finally:
        s.close()

    # -- N-5: forget removes what sync wrote and keeps what a person edited ----------------------
    s = Scn()
    try:
        s.run("push")
        s.task("move", "TASK-001", "Active")
        s.gh.offline = True
        s.run("push")                                   # leaves a queued action
        s.gh.offline = False
        state = [s.root / CONFIG_REL, s.root / MAP_REL, s.root / OUTBOX_REL]
        ok(all(x.is_file() for x in state), "N-5 setup: config, map and outbox not all present")
        rc, out = s.run("forget", "--dry-run")
        ok(rc == 0 and all(x.is_file() for x in state) and out.count("  would remove ") == 3,
           f"N-5 forget --dry-run removed something or missed a file: {out}")
        mp = s.root / MAP_REL
        mp.write_text(mp.read_text(encoding="utf-8").replace("\n  }", "  }", 1), encoding="utf-8")
        rc, out = s.run("forget")
        ok(rc == 0 and not state[0].exists() and not state[2].exists() and mp.is_file()
           and f"KEPT     {MAP_REL}" in out and "never sent" in out,
           f"N-5 forget removed a hand-edited map, or left what sync wrote: {out}")
    finally:
        s.close()

    # -- N-4: what gh prints is redacted before it reaches the output -----------------------------
    for raw in ("ghp_" + "a" * 36, "gho_" + "b" * 36, "ghs_" + "c" * 36, "github_pat_" + "d" * 40,
                "Authorization: token sekrit123456", "authorization: Bearer sekrit123456",
                "https://x-access-token:sekrit123456@github.com/o/r"):
        red = redact(f"gh: failed {raw} here")
        ok("sekrit" not in red and not re.search(r"gh[pos]_[a-c]{8}|github_pat_d", red)
           and "<redacted>" in red, f"N-4 redact let through: {raw}")
    s = Scn()
    try:
        (s.root / CONFIG_REL).unlink()
        s.gh.cli_err = ("HTTP 403 > GET /graphql\n> Authorization: token ghp_" + "e" * 36
                        + "\n> Authorization: bearer sekrit123456\n")
        rc, out = s.run("setup", "--create-from-template", "--repo", "example-user/example-repo",
                        "--yes")
        ok(rc == 0 and "linking the project" in out and "ghp_" not in out and "sekrit" not in out
           and "<redacted>" in out, f"N-4 setup printed gh's stderr unredacted: {out}")
    finally:
        s.close()

    bad = [u for u in FAKE_UPDATES if set(u) - {"id", "title", "body"}]
    ok(FAKE_UPDATES and not bad, f"M-A2 updateIssue sent other keys: {bad[:1]}")


# ----------------------------------------------------------------------------------- the commands

OFFLINE_KINDS = ("offline", "unauth", "rate", "timeout")


def gate_board(root: pathlib.Path) -> None:
    """A drifted board is not pushed: board-check.py beside this script must pass first."""
    bc = HERE / "board-check.py"
    if not BOARD_GATE or not bc.is_file():
        return
    r = subprocess.run([sys.executable, str(bc), "--target", str(root)], capture_output=True,
                       encoding="utf-8", errors="replace")
    if r.returncode == 1:
        say((r.stdout + r.stderr).rstrip(), err=True)
        raise SyncError("board-check.py reports a malformed or drifted board; fix it before syncing", 2)


def merge_outbox(s: Sync, ops: list[dict]) -> list[dict]:
    """Queued comments and creates are kept; every other queued line is derivable and is
    recomputed - the outbox is intent, never replayed blindly."""
    held = [o for o in s.outbox.lines if o["key"] in s.held]
    carried = [o for o in s.outbox.lines if o["op"] in ("comment", "create_issue")
               and o["key"] not in s.held]
    for o in s.outbox.lines:
        if o not in carried and o not in held and not still_wanted(o, s.want.get(o["key"])):
            s.rep.info(o["key"], f"{o['key']}: queued {o['op']} "
                       f"{json.dumps(o['args'], sort_keys=True)} is obsolete; dropped")
    if s.write:
        s.outbox.lines = held + carried
        s.outbox.save()
    queued_creates = {o["key"] for o in carried if o["op"] == "create_issue"}
    ops = [o for o in ops if not (o["op"] == "create_issue" and o["key"] in queued_creates)]
    have = {o["id"] for o in carried}
    return carried + [o for o in ops if o["id"] not in have]


def go_offline(s: Sync, err: SyncError, mode: str) -> int:
    ops = s.offline_ops()
    if mode == "pull":
        say(f"gh-sync: {err}", err=True)
        return 3
    if s.write:
        n = s.outbox.append(ops)
        for o in ops:
            say(f"queued {o['key']} {o['op']} {json.dumps(o['args'], sort_keys=True)}")
        say(f"offline, {n} queued ({len(s.outbox.lines)} in the outbox): {err}")
    else:
        for o in ops:
            say(f"would queue {o['key']} {o['op']} {json.dumps(o['args'], sort_keys=True)}")
        say(f"offline, {len(ops)} would be queued: {err}")
    if err.kind == "unauth":
        say("run `gh auth status` to see why gh is not logged in")
    return 3


def cmd_run(root: pathlib.Path, gh: Gh, mode: str, a: argparse.Namespace) -> int:
    dry = bool(getattr(a, "dry_run", False))
    s = Sync(root, gh, mode, dry)
    for flag, bucket in (("recreate", s.recreate), ("readd", s.readd)):
        code = getattr(a, flag, None)
        if code:
            if s.entry(code) is None:
                raise SyncError(f"{code} has no map entry; --{flag} applies to a linked task", 2)
            bucket.add(code)
    gate_board(root)
    if s.outbox.bad:
        s.rep.info("", f"{s.outbox.bad} unreadable outbox lines ignored")
    try:
        s.load_remote()
        if mode in ("push", "sync") and s.remote.remaining is not None \
                and s.remote.remaining < RATE_FLOOR:
            raise SyncError(f"only {s.remote.remaining} GraphQL points left; resets at "
                            f"{s.gh.reset_at or s.remote.gh.reset_at or 'the top of the hour'}",
                            3, "rate")
    except SyncError as e:
        if e.kind in OFFLINE_KINDS:
            return go_offline(s, e, mode)
        raise
    if mode in ("pull", "sync"):
        s.plan_all(Report())
        s.run_pulls(dry)
        s.local.load()
        s.pulls = []
        if mode == "pull":
            refused = {k for (k, _f), (r, _w) in s.pull_results.items() if r == "refused"}
            keep = {"set_status", "close", "reopen", "comment", "update_issue"}
            ops = [o for o in s.plan_all(Report()) if o["key"] in refused and o["op"] in keep]
        else:
            ops = s.plan_all(s.rep)
    else:
        ops = s.plan_all(s.rep)
    if mode != "plan":
        ops = merge_outbox(s, ops)
        if ops:
            s.execute(ops)
        elif s.write:
            s.outbox.save()
    s.rep.counts["queued"] = len(s.outbox.lines)
    if getattr(a, "json", False):
        say(json.dumps({
            "lines": s.rep.lines(), "summary": s.rep.summary(), "findings": s.rep.findings,
            "actions": [{k: v for k, v in o.items() if k != "render"} for o in
                        sorted(ops, key=lambda o: (RANK[o["op"]], code_num(o["key"])))],
            "assignees": {k: s.issue_of(k)["assignees"] for k in sorted(
                set(s.map["tasks"]) | {f"PHASE-{n}" for n in s.map["phases"]}, key=code_num)
                if s.issue_of(k)},
        }, indent=2, ensure_ascii=False, sort_keys=True))
    else:
        s.rep.emit()
    if s.stopped:
        say(f"gh-sync: {s.stopped}", err=True)
        return s.stopped.code or 1
    return 1 if s.rep.exit1 else 0


def cmd_status(root: pathlib.Path) -> int:
    s = Sync(root, Gh(), "plan")
    n = 0
    for code, L in s.local.tasks.items():
        e = s.map["tasks"].get(code)
        B = (e or {}).get("base") or {}
        if e is None or L["status"] != B.get("status") or h12(L["title"]) != B.get("title") \
                or h12(s.render_task(L)) != B.get("body"):
            n += 1
    m = len(s.outbox.lines)
    if n or m:
        say(f"{n} local changes not pushed, {m} queued")
    return 0


def cmd_check(root: pathlib.Path) -> int:
    found: list[str] = []
    info: list[str] = []
    p = root / CONFIG_REL
    cfg = None
    if not p.is_file():
        found.append(f"sync is installed but {CONFIG_REL} is missing: run `gh-sync.py setup`")
    else:
        try:
            cfg = json.loads(p.read_text(encoding="utf-8"))
            found += [f"{CONFIG_REL}: {x}" for x in config_problems(cfg)]
        except ValueError as e:
            found.append(f"{CONFIG_REL} does not parse: {e}")
    try:
        m = load_map(root)
    except SyncError as e:
        found.append(str(e))
        m = None
    T = load_task_module()
    local = Local(root, T)
    if m is not None:
        for code in sorted(set(local.tasks) - set(m["tasks"]), key=code_num):
            info.append(f"{code} has no issue yet (the next push creates it)")
        for code in sorted(set(m["tasks"]) - set(local.tasks), key=code_num):
            found.append(f"{code}: map entry #{m['tasks'][code].get('issue')} has no task file "
                         f"(restore it, or `gh-sync.py unlink {code} --close`)")
        seen: dict = {}
        for b in ("phases", "tasks"):
            for k, e in m[b].items():
                key = k if b == "tasks" else f"PHASE-{k}"
                st = (e.get("base") or {}).get("status")
                if b == "tasks" and st not in STATES:
                    found.append(f"{key}: base status `{st}` is not a state")
                n = e.get("issue")
                if n in seen:
                    found.append(f"{key} and {seen[n]} both claim issue #{n}")
                seen[n] = key
    for code, paths in sorted(local.collisions.items()):
        found.append(f"{code}: several files claim this code: {', '.join(paths)}")
    ob = Outbox(root, False)
    if ob.lines:
        found.append(f"{len(ob.lines)} queued actions in {OUTBOX_REL}: run `gh-sync.py push`")
    for line in info:
        say(f"info  {line}")
    for line in found:
        say(f"finding {line}")
    say("check: " + (f"{len(found)} findings" if found else "ok"))
    return 1 if found else 0


def cmd_issue(root: pathlib.Path, code: str) -> int:
    m = load_map(root)
    e = m["tasks"].get(code) or (m["phases"].get(code[6:]) if code.startswith("PHASE-") else None)
    if not e or not e.get("issue"):
        say(f"gh-sync: {code} has no issue yet", err=True)
        return 1
    say(e["issue"])
    return 0


def cmd_forget(root: pathlib.Path, dry: bool) -> int:
    """Turning sync off: remove the local state this script wrote. A file it would not have
    written byte for byte was edited by hand, so it is kept and named, never guessed about."""
    verdicts: list[tuple[str, str | None]] = []
    p = root / CONFIG_REL
    if p.is_file():
        try:
            cfg = json.loads(p.read_text(encoding="utf-8"))
            why = None if (isinstance(cfg, dict) and not config_problems(cfg)
                           and p.read_text(encoding="utf-8") == config_text(cfg)) \
                else "not in the form `setup` writes"
        except ValueError:
            why = "does not parse"
        verdicts.append((CONFIG_REL, why))
    p = root / MAP_REL
    if p.is_file():
        try:
            why = None if p.read_text(encoding="utf-8") == dump_map(load_map(root)) \
                else "not in the layout this script writes (a merge resolved by hand?)"
        except SyncError:
            why = "does not parse"
        verdicts.append((MAP_REL, why))
    ob = Outbox(root, False)
    if ob.path.is_file():
        why = f"{ob.bad} line(s) are not queued actions" if ob.bad else None
        verdicts.append((OUTBOX_REL, why))
        if not why and ob.lines:
            say(f"  note     {len(ob.lines)} queued action(s) were never sent to GitHub")
    verb = "would remove" if dry else "removed"
    kept = 0
    for rel, why in verdicts:
        if why:
            kept += 1
            say(f"  KEPT     {rel}: {why} - delete it yourself if it is not needed")
            continue
        if not dry:
            (root / rel).unlink()
        say(f"  {verb:<8} {rel}")
    say(f"forget: {len(verdicts) - kept} {verb}, {kept} kept")
    return 0


def cmd_unlink(root: pathlib.Path, gh: Gh, a: argparse.Namespace) -> int:
    s = Sync(root, gh, "push")
    if a.all:
        keys = sorted(set(s.map["tasks"]) | {f"PHASE-{n}" for n in s.map["phases"]}, key=code_num)
    elif a.code:
        if s.entry(a.code) is None:
            raise SyncError(f"{a.code} is not linked to an issue", 2)
        keys = [a.code]
    else:
        raise SyncError("unlink needs TASK-NNN or --all", 2)
    s.load_remote()
    ops = []
    for key in keys:
        R = s.issue_of(key)
        s.want[key] = {"exists": True, "closed": True if a.close else None}
        if R is None:
            continue
        if a.close:
            ops.append(make_op("comment", key, kind="unlink", about="Pending", rev=int(s.entry(key).get("rev") or 0),
                               text="This issue is no longer managed by the repository's task board "
                                    "and was closed as not planned."))
            ops.append(make_op("close", key, reason="NOT_PLANNED"))
        ops.append(make_op("strip_marker", key))
        s.rep.push(key, "unlink", "marker removed" + (", closed as not planned" if a.close else ""),
                   R["number"])
    s.execute(ops)
    if s.stopped:
        s.rep.emit()
        say(f"gh-sync: {s.stopped}", err=True)
        return s.stopped.code or 1
    for key in keys:
        s.set_entry(key, None)
    s.rep.emit()
    if a.all:
        say("sync is unlinked; the PROJECT_TOKEN secret, if you created one, is yours to delete")
    return 0


def cmd_rebuild(root: pathlib.Path, gh: Gh) -> int:
    s = Sync(root, gh, "pull")
    s.load_remote()
    new = empty_map()
    for key, issues in sorted(s.markers.items(), key=lambda kv: code_num(kv[0])):
        if len(issues) > 1:
            s.rep.finding("duplicate-marker", key, "several issues carry this marker; the lowest "
                          "number is used")
        R = issues[0]
        mk = R["parsed"]["marker"]
        e = {"issue": R["number"], "node": R["node"], "item": (R["item"] or {}).get("id"),
             "rev": mk["rev"], "base": s.base_from_marker(key, mk, {}, R)}
        if R["item"] and R["item"]["archived"]:
            e["archived"] = True
        if key.startswith("PHASE-"):
            new["phases"][key[6:]] = e
        else:
            new["tasks"][key] = e
    s.map = new
    s.save_map()
    s.rep.emit()
    say(f"map rebuilt from {len(new['tasks'])} task and {len(new['phases'])} phase markers")
    return 1 if s.rep.exit1 else 0


# --------------------------------------------------------------------------------------- setup

Q_OWNER = "query Owner($login:String!){viewer{login} repositoryOwner(login:$login){__typename login}}"
M_UPDATE_FIELD = ("mutation UpdateField($input:UpdateProjectV2FieldInput!){updateProjectV2Field("
                  "input:$input){projectV2Field{... on ProjectV2SingleSelectField{id options{id name}}}}}")
VIEWS = (("Task board", "TABLE_LAYOUT", ""), ("Kanban", "BOARD_LAYOUT", ""),
         ("By phase", "TABLE_LAYOUT", ""), ("In progress", "TABLE_LAYOUT", "status:Active"),
         ("Blocked and pending", "TABLE_LAYOUT", "status:Blocked,Pending"),
         ("Done", "TABLE_LAYOUT", "status:Done"), ("Phases", "TABLE_LAYOUT", "label:phase"))
LABELS = (("task", "1D76DB", "A task on the repository's board"),
          ("phase", "5319E7", "A phase of the repository's board"),
          ("needs-human", "D93F0B", "Blocked on a human decision"))


def ask(prompt: str, default: str, yes: bool) -> str:
    if yes:
        return default
    try:
        got = input(f"{prompt} [{default}]: ").strip()
    except EOFError:
        return default
    return got or default


def cmd_setup(root: pathlib.Path, gh: Gh, a: argparse.Namespace) -> int:
    rc, out, err = gh.cli(["auth", "status"])
    text = out + err
    if rc != 0:
        raise SyncError("gh is not logged in: run `gh auth login`", 3, "unauth")
    scopes = re.search(r"Token scopes:\s*(.*)", text)
    if scopes and "project" not in scopes.group(1):
        say("The gh login lacks the `project` scope. Run: gh auth refresh -s project")
        return 2
    old = {}
    p = root / CONFIG_REL
    if p.is_file():
        try:
            old = json.loads(p.read_text(encoding="utf-8"))
        except ValueError:
            old = {}
    repo = a.repo or old.get("repo")
    if not repo:
        rc, out, _ = gh.cli(["repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner"])
        repo = out.strip() if rc == 0 else ""
    if not re.match(r"^[^/\s]+/[^/\s]+$", repo or ""):
        raise SyncError("cannot tell which repository the issues go to: pass --repo owner/name", 2)
    owner = a.owner or old.get("owner") or "@me"
    d = gh.graphql(Q_OWNER, {"login": owner if owner != "@me" else "ghost"}, allow_not_found=True)
    data = d.get("data") or {}
    if owner == "@me":
        owner = (data.get("viewer") or {}).get("login")
        d = gh.graphql(Q_OWNER, {"login": owner}, allow_not_found=True)
        data = d.get("data") or {}
    kind = ((data.get("repositoryOwner") or {}).get("__typename") or "User").lower()
    owner_type = "organization" if kind == "organization" else "user"
    number = a.project or old.get("project")
    fresh = False
    if not number and a.create_from_template:
        title = f"{repo.split('/', 1)[1]} tasks"
        if TEMPLATE_PROJECT:
            rc, out, err = gh.cli(["project", "copy", str(TEMPLATE_PROJECT), "--source-owner",
                                   TEMPLATE_OWNER, "--target-owner", owner, "--title", title,
                                   "--format", "json"])
            if rc == 0:
                number = json.loads(out).get("number")
            else:
                say(f"template copy failed ({((err or out).strip().splitlines() or ['?'])[-1]}); "
                    "building the project instead")
        else:
            say("the template project is not published yet; building the project instead")
        if not number:
            rc, out, err = gh.cli(["project", "create", "--owner", owner, "--title", title,
                                   "--format", "json"])
            if rc != 0:
                raise SyncError(f"gh project create failed: {redact(err.strip())}", 2)
            number, fresh = json.loads(out).get("number"), True
        rc, _, err = gh.cli(["project", "link", str(number), "--owner", owner, "--repo", repo])
        if rc != 0:
            say(f"note: linking the project to {repo} failed ({err.strip()}); link it in the "
                "project settings")
    if not number:
        raise SyncError("setup needs --project N (an existing project) or --create-from-template", 2)
    cfg = {"schema": SCHEMA, "owner": owner, "owner_type": owner_type, "project": int(number),
           "repo": repo, "status_winner": a.status_winner or old.get("status_winner", "repo"),
           "milestones": False, "link_prs": old.get("link_prs", True),
           "fields": old.get("fields") or {"status": "Status", "priority": "Priority",
                                           "task_id": "Task ID", "owner_seat": "Owner seat"},
           "status_options": old.get("status_options") or {s: s for s in STATES},
           "labels": old.get("labels") or {"task": "task", "phase": "phase",
                                           "human_gate": "needs-human"}}
    o_, n_ = repo.split("/", 1)
    d = gh.graphql(Q_DISCOVER, {"login": owner, "number": int(number), "owner": o_, "name": n_},
                   allow_not_found=True)
    data = d.get("data") or {}
    proj = ((data.get("organization") if owner_type == "organization" else data.get("user")) or {}).get("projectV2")
    if not proj:
        raise SyncError(f"project {number} of {owner} not found", 2)
    fields = {f["name"]: f for f in proj["fields"]["nodes"] if f.get("name")}
    pid = proj["id"]
    mut = lambda q, inp: gh.graphql(q, {"input": inp}, mutation=True)
    for key, name in cfg["fields"].items():
        if key == "status" or name in fields:
            continue
        inp = {"projectId": pid, "dataType": FIELD_TYPES[key], "name": name}
        if key == "priority":
            inp["singleSelectOptions"] = [{"name": x, "color": "GRAY", "description": ""}
                                          for x in PRIORITIES]
        must(mut(M["CreateField"], inp), f"create field {name}", "createProjectV2Field",
             "projectV2Field", "id")
        say(f"created field {name}")
    prio = fields.get(cfg["fields"]["priority"])
    if prio and set(PRIORITIES) - {o["name"] for o in prio.get("options") or []}:
        raise SyncError("the Priority field lacks P0, P1 or P2; add them in the project, then "
                        "run setup again", 2)
    status = fields.get(cfg["fields"]["status"])
    if not status:
        raise SyncError("the project has no Status field", 2)
    have = [o["name"] for o in status.get("options") or []]
    mapping = cfg["status_options"]
    if not all(v in have for v in mapping.values()):
        missing = [s for s in STATES if mapping[s] not in have]
        if fresh:
            add = True
        elif a.yes:
            raise SyncError("the Status field lacks options for " + ", ".join(missing)
                            + "; run setup without --yes to map or add them", 2)
        else:
            say("Status options in this project: " + ", ".join(have))
            for st in STATES:
                if mapping[st] not in have:
                    mapping[st] = ask(f"option for {st} (a new name adds it)", st, False)
            add = any(v not in have for v in mapping.values()) and ask(
                "add the missing options? The option list is rewritten with every existing "
                "option and its id kept (y/N)", "n", False).lower().startswith("y")
            if any(v not in have for v in mapping.values()) and not add:
                raise SyncError("Status mapping incomplete; nothing written", 2)
        if add:
            opts = [{"id": o["id"], "name": o["name"], "color": o.get("color") or "GRAY",
                     "description": o.get("description") or ""} for o in status["options"]]
            opts += [{"name": v, "color": "GRAY", "description": ""}
                     for v in dict.fromkeys(mapping.values()) if v not in have]
            must(mut(M_UPDATE_FIELD, {"fieldId": status["id"], "singleSelectOptions": opts}),
                 "add Status options", "updateProjectV2Field", "projectV2Field", "id")
            say("added Status options: " + ", ".join(v for v in mapping.values() if v not in have))
    names = list(mapping.values())
    if len(set(names)) != len(names):
        raise SyncError("two states map to one Status option; each state needs its own", 2)
    if fresh:
        for name, layout, filt in VIEWS:
            r = mut(M["CreateView"], {"projectId": pid, "name": name, "layout": layout})
            vid = must(r, f"create view {name}", "createProjectV2View", "projectV2View", "id")
            if filt:
                must(mut(M["UpdateView"], {"viewId": vid, "filter": filt}), f"filter view {name}",
                     "updateProjectV2View", "projectV2View", "id")
        say("one step by hand: open the view 'By phase' and group it by Parent issue")
    for name, color, desc in LABELS:
        label = {"task": cfg["labels"]["task"], "phase": cfg["labels"]["phase"],
                 "needs-human": cfg["labels"]["human_gate"]}[name]
        rc, _, err = gh.cli(["label", "create", label, "--repo", repo, "--force", "--color", color,
                             "--description", desc])
        if rc != 0:
            raise SyncError(f"could not create label {label}: {redact(err.strip())}", 2)
    write_atomic(p, config_text(cfg))
    mp = root / MAP_REL
    if not mp.is_file():
        write_atomic(mp, dump_map(empty_map()))
    say(f"wrote {CONFIG_REL}; next: {harness_py(root)} .claude/scripts/gh-sync.py plan")
    return 0


# ---------------------------------------------------------------------------------------- main

def build_parser() -> argparse.ArgumentParser:
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--target", dest="sub_target", type=pathlib.Path, default=None)
    ap = argparse.ArgumentParser(prog="gh-sync.py", description=__doc__.splitlines()[0])
    ap.add_argument("--target", type=pathlib.Path, default=None)
    sub = ap.add_subparsers(dest="cmd")
    s = sub.add_parser("setup", parents=[common])
    g = s.add_mutually_exclusive_group()
    g.add_argument("--create-from-template", action="store_true")
    g.add_argument("--project", type=int)
    s.add_argument("--owner")
    s.add_argument("--repo")
    s.add_argument("--status-winner", choices=("repo", "github"))
    s.add_argument("--yes", action="store_true")
    s = sub.add_parser("plan", parents=[common])
    s.add_argument("--json", action="store_true")
    s = sub.add_parser("push", parents=[common])
    s.add_argument("--dry-run", action="store_true")
    s.add_argument("--recreate", metavar="TASK-NNN")
    s.add_argument("--readd", metavar="TASK-NNN")
    s = sub.add_parser("pull", parents=[common])
    s.add_argument("--dry-run", action="store_true")
    s.add_argument("--rebuild-map", action="store_true")
    sub.add_parser("sync", parents=[common])
    sub.add_parser("status", parents=[common])
    sub.add_parser("check", parents=[common])
    s = sub.add_parser("issue", parents=[common])
    s.add_argument("code")
    s = sub.add_parser("forget", parents=[common])
    s.add_argument("--dry-run", action="store_true")
    s = sub.add_parser("unlink", parents=[common])
    s.add_argument("code", nargs="?")
    s.add_argument("--all", action="store_true")
    s.add_argument("--close", action="store_true")
    return ap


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


def main(argv: list[str] | None = None, gh: Gh | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    for stream in (sys.stdout, sys.stderr):
        with contextlib.suppress(AttributeError, ValueError):
            stream.reconfigure(encoding="utf-8", errors="replace")
    if argv[:1] == ["--self-test"]:
        dead = self_test()
        for d in dead:
            print(f"gh-sync.py self-test: DEAD - {d}")
        print("gh-sync.py self-test: " + ("FAILED" if dead else "ok"))
        return 1 if dead else 0
    ap = build_parser()
    try:
        a = ap.parse_args(argv)
    except SystemExit as e:
        return 2 if e.code else 0
    if not a.cmd:
        ap.print_help()
        return 2
    root = pathlib.Path(a.sub_target or a.target or ".").resolve()
    gh = gh or Gh()
    try:
        if a.cmd == "setup":
            return cmd_setup(root, gh, a)
        if a.cmd == "status":
            return cmd_status(root)
        if a.cmd == "check":
            return cmd_check(root)
        if a.cmd == "issue":
            return cmd_issue(root, a.code)
        if a.cmd == "unlink":
            return cmd_unlink(root, gh, a)
        if a.cmd == "forget":
            return cmd_forget(root, a.dry_run)
        if a.cmd == "pull" and a.rebuild_map:
            return cmd_rebuild(root, gh)
        return cmd_run(root, gh, a.cmd, a)
    except SyncError as e:
        say(f"gh-sync: {e}", err=True)
        return e.code or 1
    except KeyboardInterrupt:
        say("gh-sync: interrupted; what was not sent stays in the outbox", err=True)
        return 3
    except Exception as e:  # never a traceback: one line, the type and the message
        say(f"gh-sync: internal error: {type(e).__name__}: {redact(e)}", err=True)
        return 1


if __name__ == "__main__":
    sys.exit(main())
