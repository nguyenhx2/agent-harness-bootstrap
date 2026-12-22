#!/usr/bin/env bash
# guard-board.sh
# Event: PreToolUse   Matcher: Edit|Write (a MultiEdit payload is handled too, if a host sends one)
# Flag: none - ships with every harness, beside .claude/scripts/task.py
# Enforces: .claude/rules/task-tracking.md (one writer for task state)
# BLOCKS (exit 2) a hand edit to the task rows of the board, docs/tasks/master-plan.md:
#   - an Edit whose old_string or new_string touches a task row (`| TASK-NNN |`)
#   - a Write that replaces the board when it already exists
#   - a MultiEdit of the board (its edits cannot be inspected cheaply, so it is refused whole)
# A task's state lives in three places - the board row, the task file's `status:`, and the folder
# it sits in - and `{{PY}} .claude/scripts/task.py move` changes all three together and reads the
# row back. A hand edit changes one of them, and the board then says one thing and the file
# another.
#
# Allowed: everything task.py does (it writes through Bash, which this matcher never sees); the
# first Write that CREATES the board (bootstrap; the scaffolder copies it without a tool call at
# all); and Edits that touch no task row - the Phases table and the prose around it have no CLI
# verb and stay hand-edited.
#
# WHY BLOCK, NOT WARN: drift between the board and the files is exactly the failure task.py exists
# to make impossible, and the correct command is always available and is one line.
#
# PARITY CONTRACT: guard-board.sh and guard-board.ps1 must stay behaviorally EQUIVALENT.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (reason on stderr, shown
# to Claude); exit 0 = allow. Fails CLOSED on an unreadable payload
# (hooks/README.md, "Failure modes").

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
      v=$(printf '%s' "$payload" | jq -r --arg k "$k" 'if type != "object" then error("not an object") else . end | (getpath($k | split(".")) | if type == "string" or type == "boolean" or type == "number" then tostring else empty end)' 2>/dev/null) && JF_OK=1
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
          my $o = "";
          if (defined $v) {
            if (ref($v) eq "JSON::PP::Boolean") { $o = $v ? "true" : "false"; }
            elsif (!ref $v) { $o = $v; }
          }
          print($o . "\0");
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
    if isinstance(v, bool): out.append("true" if v else "false")
    elif isinstance(v, (str, int, float)): out.append(str(v))
    else: out.append("")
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
    none)  echo "BLOCKED by guard-board: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by guard-board: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by guard-board: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
  esac
  exit 2
}

# Copied verbatim from guard-agent-spawn.sh.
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

HINT='Use the task CLI, which updates the row, the task file status: and its folder together: {{PY}} .claude/scripts/task.py move <TASK-NNN> <Planned|Active|Blocked|Pending|Done> --note "..." (task.py new "<title>" ... adds a task; task.py check reports drift).'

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
json_fields tool_name tool_input.file_path tool_input.old_string tool_input.new_string cwd
[ "$JF_OK" = 1 ] || fail_closed
tool="${JF[0]}"
path=$(printf '%s' "${JF[1]}" | tr '\\' '/')
[ -z "$path" ] && exit 0
case "$path" in
  docs/tasks/master-plan.md|./docs/tasks/master-plan.md|*/docs/tasks/master-plan.md) ;;
  *) exit 0 ;;
esac

case "$tool" in
  MultiEdit)
    echo "BLOCKED by guard-board: a MultiEdit of docs/tasks/master-plan.md is refused whole - task rows are written only by task.py. $HINT Edit the Phases table or prose with a single Edit instead." >&2
    exit 2
    ;;
  Write)
    base_cwd=$(norm_path "${JF[4]}")
    [ -z "$base_cwd" ] && base_cwd=$(pwd)
    case "$path" in
      /*|[A-Za-z]:/*) abs=$(norm_path "$path") ;;
      *) abs="$base_cwd/$path" ;;
    esac
    [ -f "$abs" ] || exit 0
    echo "BLOCKED by guard-board: rewriting docs/tasks/master-plan.md would replace task rows by hand. $HINT" >&2
    exit 2
    ;;
  *)
    if printf '%s\n%s\n' "${JF[2]}" "${JF[3]}" | grep -Eq '\|[[:space:]]*TASK-[0-9]+'; then
      echo "BLOCKED by guard-board: this edit changes a task row of docs/tasks/master-plan.md by hand. $HINT" >&2
      exit 2
    fi
    ;;
esac
exit 0
