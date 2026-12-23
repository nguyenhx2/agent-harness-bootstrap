#!/usr/bin/env bash
# guard-agent-spawn.sh
# Event: PreToolUse   Matcher: Agent|Task
# Enforces: .claude/rules/agent-guardrails.md
# The spawn boundary of the harness. Blocks two escapes:
#   1. Spawning an agent type that is not a roster seat (no .claude/agents/<type>.md) and not on
#      the explicit allowlist below. An agent the roster does not define runs with no scope, no
#      model budget, and no maxTurns - it is outside the harness by construction.
#   2. Overriding a roster seat's model at spawn time. The roster is where cost and capability are
#      decided; a per-spawn override silently re-prices a seat (a haiku seat billed at opus rates)
#      or downgrades a gate. Change the roster file, not the spawn.
# and, through .claude/scripts/verify-plan.py --dispatch-check, the ways a mission burns tokens.
# Every check is keyed on the CONTENT a seat would look at, never on the wording or the task:
#   3. Re-running a review or the suite on content that already PASSED in the ledger
#      (.claude/state/verify-ledger.jsonl); a dispatch with no recorded result is not a run.
#   4. A seat dispatched twice on one content with no result since, or an identical brief.
#   5. A third review round on the same files of one task (or one branch, for task-less work).
#   6. Dispatching past a task's budget (default 24, "dispatch_budget" in .claude/verify-map.json).
#   The human overrides are documented in .claude/hooks/README.md, and deliberately not in any
#   message this hook prints.
#
# Read-only built-in types may be permitted in .claude/hooks/spawn-allowlist (one name per line,
# '#' comments). The shipped default allows Explore and Plan - both read-only - and fork, which
# is the session itself (its tools, model and hooks), and nothing else.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (message on stderr, shown
# to Claude); exit 0 = allow.

# JSON extraction: jq preferred; missing jq must not fail OPEN. Fall back to perl (core JSON::PP),
# then python3. With no extractor at all, or a payload it cannot read, the
# dispatch is refused: a blocking guard never fails open (hooks/README.md, "Failure modes").
#
# json_fields fetches every field this hook needs (subagent_type, cwd, model, prompt) in ONE
# parser invocation instead of one per field - see hooks/README.md. This hook could call the
# perl/python3 fallback up to 4 times per spawn without it; now it is always at most 1. Sets
# array JF, same length as the arg list, in order.

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.sh).
[ -f "${0%/*}/../state/hook-log.on" ] && . "${0%/*}/lib/hook-log.sh" 2>/dev/null && hook_log

json_fields() {
  local keys=("$@")
  JF=() JF_OK=0 JF_PARSER=
  if [[ $payload != *[![:space:]]* ]]; then
    JF_PARSER=empty
  elif command -v jq >/dev/null 2>&1; then
    JF_PARSER=jq
    local k v
    for k in "${keys[@]}"; do
      v=$(printf '%s' "$payload" | jq -r --arg k "$k" 'if type != "object" then error("not an object") else . end | (getpath($k | split(".")) // empty)' 2>/dev/null) && JF_OK=1
      JF+=("$v")
    done
  elif command -v perl >/dev/null 2>&1; then
    JF_PARSER=perl
    while IFS= read -r -d '' v; do JF+=("$v"); done < <(
      printf '%s' "$payload" | perl -0777 -MJSON::PP -e '
        local $/; my $d = eval { decode_json(<STDIN>) };
        for my $k (@ARGV) {
          my $v = $d;
          if ($d) {
            for my $p (split /\./, $k) {
              $v = (ref($v) eq "HASH") ? $v->{$p} : undef;
              last unless defined $v;
            }
          } else { $v = undef; }
          print(((defined $v && !ref $v) ? $v : "") . "\0");
        }
        print((ref($d) eq "HASH") ? "1\0" : "0\0");
      ' "${keys[@]}" 2>/dev/null
    )
  elif command -v python3 >/dev/null 2>&1; then
    JF_PARSER=python3
    while IFS= read -r -d '' v; do JF+=("$v"); done < <(
      printf '%s' "$payload" | python3 -c '
import json, sys
try: root = json.load(sys.stdin)
except Exception: root = None
out = []
for k in sys.argv[1:]:
    v = root
    for p in k.split("."):
        v = v.get(p) if isinstance(v, dict) else None
        if v is None: break
    out.append(v if isinstance(v, str) else "")
out.append("1" if isinstance(root, dict) else "0")
sys.stdout.write("\0".join(out) + "\0")
' "${keys[@]}" 2>/dev/null
    )
  else
    JF_PARSER=none
  fi
  if [ "$JF_PARSER" = perl ] || [ "$JF_PARSER" = python3 ]; then
    # The parser appends one more slot: 1 when the payload was a JSON object.
    if [ "${#JF[@]}" -eq $((${#keys[@]} + 1)) ] && [ "${JF[${#keys[@]}]}" = 1 ]; then JF_OK=1; fi
    [ "${#JF[@]}" -gt "${#keys[@]}" ] && unset "JF[${#keys[@]}]"
  fi
  local i
  for ((i = ${#JF[@]}; i < ${#keys[@]}; i++)); do JF+=(""); done
}

# fail_closed [REASON]: this guard blocks, so input it cannot read is refused - never waved through
# (hooks/README.md, "Failure modes"). Called when the payload is empty or JF_OK is not 1.
fail_closed() {
  case ${1:-$JF_PARSER} in
    none)  echo "BLOCKED by guard-agent-spawn: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by guard-agent-spawn: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by guard-agent-spawn: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
  esac
  exit 2
}

# Same path normalization as the sibling hooks: a bash on Windows cannot resolve "C:/x" in a file
# test, which would make the roster lookup fail and the guard fail CLOSED on every spawn.
norm_path() {
  local p d rest
  p=$(printf '%s' "$1" | tr '\\' '/')
  case "$p" in
    [A-Za-z]:/*) ;;
    *) printf '%s' "$p"; return ;;
  esac
  if command -v wslpath >/dev/null 2>&1; then
    wslpath -u "$p" 2>/dev/null && return
  fi
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -u "$p" 2>/dev/null && return
  fi
  d=$(printf '%s' "${p%%:*}" | tr 'A-Z' 'a-z')
  rest=${p#*:}
  if [ -d "/mnt/$d" ]; then printf '/mnt/%s%s' "$d" "$rest"
  elif [ -d "/$d" ]; then printf '/%s%s' "$d" "$rest"
  else printf '%s' "$p"
  fi
}

# read_payload: stdin without a fork, so the payload is read even where no external tool can be
# found. Copied verbatim from the fast-path hooks.
read_payload() {
  payload=
  # bash reads a pipe one byte per syscall: fine for a shell call's few hundred bytes, slower than
  # one `cat` past a few KB (an Edit or Write payload), so the rest of a long one goes to cat.
  if IFS= read -r -d '' -n 4096 payload; then
    payload+=$(cat)
  fi
}

read_payload
[[ $payload == *[![:space:]]* ]] || fail_closed empty
json_fields tool_input.subagent_type cwd tool_input.model tool_input.prompt
[ "$JF_OK" = 1 ] || fail_closed
stype="${JF[0]}"

base_cwd=$(norm_path "${JF[1]}")
[ -z "$base_cwd" ] && base_cwd=$(pwd)
# The harness root is the nearest directory, from the payload's cwd upward, that holds
# .claude/hooks/guard-agent-spawn.sh (a home directory's own .claude/ must not pass for a harness
# root): a session that has cd'd into a subdirectory is still inside this harness, and stopping at
# the cwd itself let every spawn from a subdirectory through unchecked.
root=$base_cwd
while [ -n "$root" ] && [ ! -f "$root/.claude/hooks/guard-agent-spawn.sh" ]; do
  case $root in */*) root=${root%/*} ;; *) root= ;; esac
done
# The cwd is outside the project (a session that moved to another folder): this file's own tree.
[ -n "$root" ] || root=$(cd "${0%/*}/../.." 2>/dev/null && pwd)
# No harness in this repo: nothing to guard against, do not break other projects.
[ -n "$root" ] && [ -d "$root/.claude/agents" ] || exit 0
base_cwd=$root
agents_dir="$base_cwd/.claude/agents"
allowlist="$base_cwd/.claude/hooks/spawn-allowlist"

# --- 1. roster membership -------------------------------------------------
if [ -z "$stype" ]; then
  echo "BLOCKED: this spawn names no subagent_type, so it would run a generic agent outside the harness (no scope, no model budget, no maxTurns). Dispatch a roster seat from .claude/agents/ instead, or add the type to .claude/hooks/spawn-allowlist if the team decides it is safe." >&2
  exit 2
fi

# One identifier, nothing a path or a glob can be built from: `../commands/x` would otherwise find
# .claude/commands/x.md and pass for a seat. A seat file is looked up only for a seat-shaped name
# (lowercase, digits, hyphens - what the roster uses); the allowlist also carries built-in types
# (`Explore`, `Plan`) and plugin agents (`plugin:agent`), matched exactly, case included.
if ! [[ $stype =~ ^[A-Za-z0-9][A-Za-z0-9_-]*(:[A-Za-z0-9][A-Za-z0-9_-]*)?$ ]]; then
  echo "BLOCKED: subagent_type '$stype' is not a single agent name (letters, digits, - and _, optionally plugin:name). A roster seat is named by its file in .claude/agents/, never by a path." >&2
  exit 2
fi
seat=0
[[ $stype =~ ^[a-z0-9][a-z0-9-]*$ ]] && [ -f "$agents_dir/$stype.md" ] && seat=1
allowed=$seat
if [ "$allowed" -eq 0 ] && [ -f "$allowlist" ]; then
  while IFS= read -r line; do
    line=${line%%#*}
    line=$(printf '%s' "$line" | tr -d '[:space:]')
    [ -n "$line" ] && [ "$line" = "$stype" ] && allowed=1 && break
  done < "$allowlist"
fi
if [ "$allowed" -eq 0 ]; then
  echo "BLOCKED: '$stype' is not a roster seat (.claude/agents/$stype.md does not exist) and is not in .claude/hooks/spawn-allowlist. Agents outside the roster run with no scope, no cost budget, and no turn cap. Use a roster seat, or ask the user to extend the roster or the allowlist." >&2
  exit 2
fi

# --- 2. model pinning (roster seats only) ---------------------------------
override="${JF[2]}"
if [ -n "$override" ] && [ "$seat" = 1 ]; then
  # tr -d '\r' first: a seat file checked out with CRLF has no line that is exactly `---` to GNU
  # sed, so the frontmatter read as empty and every model override passed (Git Bash's sed strips
  # the CR itself, which is why only Linux and macOS showed it).
  pinned=$(tr -d '\r' < "$agents_dir/$stype.md" | sed -n '/^---$/,/^---$/p' | grep -E '^model:' | head -1 | sed -E 's/^model:[[:space:]]*//; s/[[:space:]]*$//')
  if [ -n "$pinned" ] && [ "$override" != "$pinned" ]; then
    echo "BLOCKED: spawn overrides '$stype' from its roster model '$pinned' to '$override'. The roster is where cost and capability are decided (.claude/rules/model-tiers.md). Edit .claude/agents/$stype.md if the seat's model should change." >&2
    exit 2
  fi
fi

# --- ledger, rounds and budget (roster seats only) -------------------------
# Runs last, on every allow path, so a dispatch another check refuses is never recorded as run.
# No interpreter or no script: allow - the other checks above still hold.
ledger_check() {
  local vp="$base_cwd/.claude/scripts/verify-plan.py" py=""
  [ "$seat" = 1 ] && [ -f "$vp" ] || return 0
  if command -v python3 >/dev/null 2>&1; then py=python3
  elif command -v python >/dev/null 2>&1; then py=python
  else return 0
  fi
  printf '%s' "$payload" | "$py" "$vp" --target "$base_cwd" --dispatch-check
  [ $? -eq 2 ] && exit 2
  return 0
}

# --- 3. task linkage for write-capable seats ------------------------------
# Registered work is enforceable here: a dispatch to a seat that can Edit or Write names a
# registered task, or the work is an orphan the board cannot see. Read-only seats (reviewers,
# researchers, spec-guardian) may be dispatched freely - planning-phase consultation does not need
# a task yet.
#
# The main session does the work at every tier (AGENTS.md), so a write-capable seat is dispatched
# only when the user names it - Direct or Standard work, no task file - or by the orchestrator for
# a registered task. The first says so in writing - "TIER: direct" or "TIER: standard" in its
# prompt - and is let through. The marker is a claim, like requested_by:, but a visible one:
# agent-history archives the prompt, and a Guarded change dispatched as "direct" is a lie on the
# record, not an omission.
#
# The orchestrator itself is exempt. It is the seat that registers tasks, and its Write/Edit grant
# is for the board, so requiring a TASK-NNN before it runs was a dead end: the mission stopped at
# its first dispatch, every time.
if [ "$seat" = 1 ] && [ "$stype" != "orchestrator" ]; then
  seat_tools=$(tr -d '\r' < "$agents_dir/$stype.md" | sed -n '/^---$/,/^---$/p' | grep -E '^tools:' | head -1)
  if printf '%s' "$seat_tools" | grep -Eq '(^|[,: ])(Edit|Write)(,| |$)'; then
    if ! printf '%s' "${JF[3]}" | grep -qE 'TASK-[0-9]{1,5}' &&
       printf '%s' "${JF[3]}" | grep -qiE '(^|[^A-Za-z])TIER:[[:space:]]*(direct|standard)([^A-Za-z]|$)'; then
      ledger_check
      exit 0
    fi
    # No -d gate here. It used to skip the whole check when the board was missing, and the
    # scaffolder never created docs/tasks/active/, so this arm was inert on every fresh
    # bootstrap. A missing board means no task can be registered, which is precisely when a
    # write dispatch must be refused, not waved through.
    if [ ! -d "$base_cwd/docs/tasks/active" ]; then
      echo "BLOCKED: '$stype' can write, but docs/tasks/active/ does not exist, so no task can be registered. Create the task board (harness-bootstrap ships it; /harness-update restores it), register the task, then dispatch." >&2
      exit 2
    fi
    # One letter right after the number is of the id: TASK-048b is not TASK-048 (as in task.py).
    task_id=$(printf '%s' "${JF[3]}" | grep -oE 'TASK-[0-9]+[0-9A-Za-z]*' | head -1)
    [[ $task_id =~ ^TASK-[0-9]+[a-z]?$ ]] || task_id=$(printf '%s' "$task_id" | grep -oE '^TASK-[0-9]+')
    if [ -z "$task_id" ]; then
      echo "BLOCKED: '$stype' can write, but this dispatch names no TASK-NNN and no tier. The main session does the work at every tier (AGENTS.md): make the change in this session. Dispatch a writing seat only when the user named it - say which tier the change is, 'TIER: direct' or 'TIER: standard', in the prompt - or for a task registered with /new-task, with its TASK-NNN in the prompt." >&2
      exit 2
    fi
    if ! ls "$base_cwd/docs/tasks/active/"*"$task_id"[!0-9A-Za-z]* >/dev/null 2>&1; then
      echo "BLOCKED: this dispatch names $task_id but docs/tasks/active/ holds no such task file. A Planned or Active task lives in active/ (task-tracking.md). Register it first, then dispatch." >&2
      exit 2
    fi
  fi
fi

ledger_check
exit 0
