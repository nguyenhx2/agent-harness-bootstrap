#!/usr/bin/env bash
# guard-task-scope.sh
# Event: PreToolUse   Matcher: Edit|Write
#
# Refuses to CREATE a task file that nobody asked for, or that is too small to be a task.
#
# The rule this enforces is in .claude/rules/task-tracking.md: a task is work the USER agreed to,
# tasks are few and large, and executing one never creates more. That rule was written first and
# was not enough - prose is what gets skipped under momentum, which is how a board ends up with a
# dozen rows for one agreed piece of work and the agreed work buried among them.
#
# Two things are checkable from the file itself, and this hook checks exactly those:
#
#   1. `requested_by:` names who asked. An agent cannot approve its own task, so an agent name is
#      refused, and so is a bare "user" - that is a claim, not a record of what was asked for.
#   2. At least two real acceptance criteria. A change with nothing observable to satisfy is a step
#      or a one-line fix, not a task.
#
# What it CANNOT check, stated plainly: whether the user really approved. Nothing in the payload
# proves that. What the field does is make the claim explicit and auditable in the file that
# outlives the session, the same way `attempts:` makes retry counts auditable. A reader six weeks
# later can see who a task came from, and a fabricated answer is a visible lie rather than an
# invisible omission.
#
# EDITING an existing task file is untouched. This fires on creation only.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (message on stderr, shown to
# Claude); exit 0 = allow. Fails CLOSED on an unreadable payload or a missing Python (hooks/README.md,
# "Failure modes"): a blocking guard never fails open. No `set -u`: see "Failure modes" for why
# no shipped hook uses it.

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
    none)  echo "BLOCKED by guard-task-scope: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by guard-task-scope: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    checker) echo "BLOCKED by guard-task-scope: no working python3 or python to check this new task file against the bar in .claude/rules/task-tracking.md, and a blocking guard never fails open. Install Python 3, or create the task with {{PY}} .claude/scripts/task.py." >&2 ;;
    *)     echo "BLOCKED by guard-task-scope: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
  esac
  exit 2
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
json_fields tool_input.file_path tool_input.content tool_input.new_string
[ "$JF_OK" = 1 ] || fail_closed

path=${JF[0]}
[ -z "$path" ] && exit 0
norm=$(printf '%s' "$path" | tr '\\' '/')

# A task file, anywhere on the board.
# Both shapes: the tool sends an absolute path, the eval and a hand-run send a repo-relative one.
# A pattern with only the leading `*/` silently matches neither of the relative ones, which is how
# this hook passed every direct test and failed every eval case.
case "$norm" in
  docs/tasks/*/TASK-*.md|*/docs/tasks/*/TASK-*.md) ;;
  *) exit 0 ;;
esac

# Creation only. An existing file is being edited, and editing a task is normal work.
[ -f "$path" ] && exit 0

body=${JF[1]}
[ -z "$body" ] && body=${JF[2]}
[ -z "$body" ] && exit 0

# The bar is checked in Python. No interpreter, or one that does not run (the Windows Store
# python3 alias), refuses the new task file instead of letting it through unchecked.
py=
if command -v python3 >/dev/null 2>&1; then py=python3
elif command -v python >/dev/null 2>&1; then py=python
fi
[ -n "$py" ] || fail_closed checker
verdict=$(printf '%s' "$body" | "$py" -c '
import re, sys
text = sys.stdin.read()

req = ""
m = re.search(r"(?mi)^requested_by:\s*(.*)$", text)
if m:
    req = m.group(1).strip().strip("\"" + "'"'"'")

problems = []
if not req:
    problems.append("`requested_by:` is missing. A task records who asked for it.")
elif req.startswith("<") or req.lower() in ("", "-", "tbd", "todo", "n/a"):
    problems.append("`requested_by:` is still the template placeholder.")
elif req.lower() in ("user", "the user", "agent", "orchestrator", "claude", "assistant"):
    problems.append(
        "`requested_by: " + req + "` is a label, not a record. Write what was actually asked for, "
        "or the issue it came from - an agent cannot approve its own task.")

# Acceptance criteria that are real: a checkbox with text that is not the template placeholder.
real = 0
for line in text.splitlines():
    s = line.strip()
    if not re.match(r"^[-*]\s*\[[ xX]\]\s*", s):
        continue
    rest = re.sub(r"^[-*]\s*\[[ xX]\]\s*", "", s).strip()
    if not rest or rest.startswith("<"):
        continue
    real += 1
if real < 2:
    problems.append(
        "only " + str(real) + " real acceptance criteria. Work with nothing observable to satisfy "
        "is a step inside a task, or a change small enough to just make.")

print("\n".join(problems))
' 2>/dev/null) || fail_closed checker

[ -z "$verdict" ] && exit 0

printf 'BLOCKED: this task file does not meet the bar for opening a task.\n\n' >&2
printf '%s\n\n' "$verdict" >&2
printf 'See .claude/rules/task-tracking.md. Tasks are few and large, and no agent opens one on its\n' >&2
printf 'own - that includes every subagent. If this came out of something you noticed while doing\n' >&2
printf 'something else: finish what you were given, report the finding, and let the user decide.\n' >&2
printf 'If it is smaller than the paperwork around it, just make the change.\n' >&2
exit 2
