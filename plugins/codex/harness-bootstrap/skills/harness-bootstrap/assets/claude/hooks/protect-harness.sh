#!/usr/bin/env bash
# protect-harness.sh
# Event: PreToolUse   Matcher: Edit|Write|MultiEdit|NotebookEdit|Bash|PowerShell
# Flag: none - ships with every harness
# Enforces: .claude/rules/agent-guardrails.md
# Guards the files that enforce the harness itself: .claude/settings.json,
# .claude/settings.local.json, and anything under .claude/hooks/ (a hook, the spawn allowlist,
# the egress allowlist), and what scripts/port.py writes so that another tool runs those hooks:
# hooks.json and hooks/ under .codex/, .cursor/ and .agents/. Every other guard is only as strong as
# these files: an agent that turns protect-secrets.sh into `exit 0`, or drops a line from
# permissions.deny, has switched the guard off without anyone deciding to.
#   - An Edit or Write there ASKS THE USER (permissionDecision "ask"). Changing them is real work -
#     /harness-tune edits the deny list and the spawn allowlist - so a person decides.
#   - A shell command that WRITES there is BLOCKED (exit 2). Nothing in the harness edits these
#     files through the shell, and a shell write is how a change would slip past the edit prompt:
#     verified live, an "ask" is waved through in bypassPermissions mode, an exit 2 is not.
# A deliberate switch-off has its own recorded path, /harness-toggle, which runs a script and
# never meets this hook, and neither does a run of port.py. A Codex patch (apply_patch) is BLOCKED
# too: Codex does not support "ask" and would carry on with the edit. Shell writes are matched
# best-effort: the path together with a writing verb or a redirect. A command that only reads them
# (cat, git diff) passes.
#
# PARITY CONTRACT: protect-harness.sh and protect-harness.ps1 must stay behaviorally EQUIVALENT.
#
# Contract: reads the PreToolUse JSON payload on stdin. Ask = a JSON decision on stdout and exit
# 0; block = exit 2 with the reason on stderr; allow = exit 0 with no output.

# JSON extraction: jq is preferred but is NOT installed by default on macOS, and a missing jq
# would make this hook silently fail OPEN - a security hook that allows everything. Fall back to
# perl (core JSON::PP - ships with macOS and every Linux), then python3. With no extractor at all,
# or a payload it cannot read, the call is refused: a blocking guard never fails open
# (hooks/README.md, "Failure modes").
#
# json_fields fetches every field this hook needs in ONE parser invocation instead of one per
# field: jq's startup is a few ms, cheap enough that its branch below still does one call per
# field, but perl/python3 process startup is the dominant cost of the whole hook (tens to
# hundreds of ms - see hooks/README.md), and that cost was being paid twice per invocation here.
# Sets the array JF, one slot per requested key, always the same length as the argument list.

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
    none)  echo "BLOCKED by protect-harness: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by protect-harness: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by protect-harness: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
  esac
  exit 2
}

# --- fast path: decide the common case with bash builtins only ---------------------------------
# This hook starts on every shell call, and on Windows each subshell or external process costs
# 50-250 ms: the JSON parser, every `printf | grep`, every `$(...)`. Most commands can never be
# blocked here, so that case is decided before any of them run. read_payload takes stdin without
# a fork; fast_str decodes one string field EXACTLY or gives up. A hook may only exit 0 on what
# these return, and only on a test that is a necessary condition of every block it raises; any
# doubt falls through to the full parse, which is unchanged. Copied verbatim into every hook that
# has a fast path - see "Latency" in hooks/README.md.
read_payload() {
  payload=
  # bash reads a pipe one byte per syscall: fine for a shell call's few hundred bytes, slower than
  # one `cat` past a few KB (an Edit or Write payload), so the rest of a long one goes to cat.
  if IFS= read -r -d '' -n 4096 payload; then
    payload+=$(cat)
  fi
}
# fast_str KEY -> FAST_STR. Fails unless the payload holds "KEY": exactly once, with a string value
# that is printable ASCII and uses no JSON escape but \" \\ \n \r \t - everything JSON.stringify
# writes for such text, so the decode is exact. Runs in the C locale: in a multibyte locale a lead
# byte could swallow the backslash of an escaped quote and end the value early.
fast_str() {
  local key=$1 s rest re re2 bs='\' q='"' had=${LC_ALL+x} old=${LC_ALL-} rc=1
  LC_ALL=C
  re="\"$key\"[[:space:]]*:[[:space:]]*\"(([^\"\\\\]|\\\\.)*)\""
  re2="\"$key\"[[:space:]]*:"
  if [[ $payload =~ $re ]]; then
    s=${BASH_REMATCH[1]}
    rest=${payload#*"$q$key$q"}
    rc=0
    [[ $rest =~ $re2 ]] && rc=1
    case $s in *[!\ -~]*) rc=1 ;; esac
    s=${s//"$bs$bs"/$'\037'}
    case $s in *"$bs"[!nrt\"]*|*"$bs") rc=1 ;; esac
    s=${s//"$bs$q"/"$q"}
    s=${s//"${bs}n"/$'\n'}
    s=${s//"${bs}r"/$'\r'}
    s=${s//"${bs}t"/$'\t'}
    FAST_STR=${s//$'\037'/"$bs"}
  fi
  if [ "$had" = x ]; then LC_ALL=$old; else unset LC_ALL; fi
  return $rc
}
# fast_unmatched ERE: true only when ERE was compiled and did not match FAST_STR (exit status 1).
# A regex the engine rejects (status 2) must never read as "no match".
fast_unmatched() {
  local had=${LC_ALL+x} old=${LC_ALL-} rc
  LC_ALL=C
  [[ $FAST_STR =~ $1 ]]
  rc=$?
  if [ "$had" = x ]; then LC_ALL=$old; else unset LC_ALL; fi
  [ "$rc" -eq 1 ]
}
# fast_object: true only when the WHOLE payload is one JSON object. Every fast-path allow requires
# it, so an array, a truncated payload or trailing junk that still holds a readable "command" field
# falls through to the full parse, which refuses it. Builtins only: strings become \034, numbers
# and literals \035, then innermost containers reduce to \036 until one is left. A payload over
# 64 KB skips the fast path instead.
# The markers are \034-\036, never \001: bash 3.2 (macOS /bin/bash) uses \001 as its internal
# quoting byte and drops it from a regex or a replacement, which silently disabled this check.
fast_object() {
  local s m re prev had=${LC_ALL+x} old=${LC_ALL-} rc=1 S=$'\034' N=$'\035' V=$'\036'
  [ "${#payload}" -le 65536 ] || return 1
  LC_ALL=C
  s=$payload
  # A raw marker byte in the input could pose as a reduced token.
  case $s in *[$S$N$V]*) s='"' ;; esac
  re='"([^"\\]|\\.)*"'
  while [[ $s =~ $re ]]; do m=${BASH_REMATCH[0]}; s=${s/"$m"/$S}; done
  s=${s//[[:space:]]/}
  re='-?[0-9][0-9.eE+-]*|true|false|null'
  while [[ $s =~ $re ]]; do m=${BASH_REMATCH[0]}; s=${s/"$m"/$N}; done
  if [[ $s == '{'* ]]; then
    prev=
    while [ "$s" != "$prev" ]; do
      prev=$s
      s=${s//'{}'/$V}
      s=${s//'[]'/$V}
      re="\\{$S:[$S$N$V](,$S:[$S$N$V])*\\}"
      while [[ $s =~ $re ]]; do m=${BASH_REMATCH[0]}; s=${s/"$m"/$V}; done
      re="\\[[$S$N$V](,[$S$N$V])*\\]"
      while [[ $s =~ $re ]]; do m=${BASH_REMATCH[0]}; s=${s/"$m"/$V}; done
    done
    [ "$s" = "$V" ] && rc=0
  fi
  if [ "$had" = x ]; then LC_ALL=$old; else unset LC_ALL; fi
  return $rc
}

# patch_paths TEXT -> PP: every path a Codex patch names. Codex edits files through apply_patch and
# sends the patch as tool_input.command; its parser reads a path only from these four headers, and
# a content line starts with a space, + or -. A context line that quotes a header counts too: that
# can only refuse more. Copied verbatim into protect-adr.sh and protect-harness.sh.
patch_paths() {
  local line re='^[^+*-]*\*\*\* (Add File|Delete File|Update File|Move to): (.+)$'
  PP=()
  while IFS= read -r line; do
    [[ $line =~ $re ]] || continue
    line=${BASH_REMATCH[2]}
    PP+=("${line%"${line##*[![:space:]]}"}")
  done <<< "$1"
}

read_payload
[[ $payload == *[![:space:]]* ]] || fail_closed empty
# Case-insensitive throughout, as PowerShell -match is: on Windows and macOS `.Claude/Settings.json`
# is the same file, and PowerShell reads `set-content` as Set-Content.
shopt -s nocasematch
# Every ask or block below needs one of these names in the payload, in either slash, or a patch,
# whose paths are relative to cwd.
case $payload in
  *.claude/settings*|*.claude/hooks*|*'.claude\\settings'*|*'.claude\\hooks'*) ;;
  *.codex/hooks*|*.cursor/hooks*|*.agents/hooks*) ;;
  *'.codex\\hooks'*|*'.cursor\\hooks'*|*'.agents\\hooks'*) ;;
  *'*** Begin Patch'*|*'"apply_patch"'*) ;;
  *) fast_object && exit 0 ;;
esac
json_fields tool_input.file_path tool_input.notebook_path tool_input.command tool_name cwd
[ "$JF_OK" = 1 ] || fail_closed
path="${JF[0]:-${JF[1]}}"
cmd="${JF[2]}"

ask() {
  local why=$1
  why=${why//\\/\\\\}
  why=${why//\"/\\\"}
  hook_log_decision=ask hook_log_reason=harness-edit
  printf '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"%s"}}\n' "$why"
  exit 0
}

protected_re='(^|/)(\.claude/(settings(\.local)?\.json$|hooks/)|\.(codex|cursor|agents)/hooks(\.json$|/))'
if [ -n "$path" ]; then
  norm=${path//\\//}
  if [[ $norm =~ $protected_re ]]; then
    ask "protect-harness: $norm enforces the harness. An agent edit here can switch a guard off, so a person decides. To disable a control on purpose, use /harness-toggle instead; a file port.py wrote is refreshed by running port.py."
  fi
fi

named_re='\.claude/(settings(\.local)?\.json|hooks/)|\.(codex|cursor|agents)/hooks(\.json|/)'
if [ -n "$cmd" ]; then
  if [[ ${JF[3]} == apply_patch || $cmd == *'*** Begin Patch'* ]]; then
    patch_paths "$cmd"
    for p in "${PP[@]}"; do
      p=${p//\\//}
      case $p in /*|[A-Za-z]:/*) ;; *) p="${JF[4]//\\//}/$p" ;; esac
      if [[ $p =~ $named_re ]]; then
        echo "BLOCKED by protect-harness: this patch changes $p, which enforces the harness. Ask the user to make that change." >&2
        exit 2
      fi
    done
    # The rest of a patch is file content, not a command.
    [[ ${JF[3]} == apply_patch ]] && exit 0
  fi
  c=${cmd//\\//}
  if [[ $c =~ $named_re ]]; then
    # The interpreter in any form the scaffolder renders it as: python, python3, python3.N, or the Windows py
    # launcher with its version switch (py -3, py -3.N). A bare `py` is left out: it would match
    # the extension of a .py file named beside a hook path.
    write_re='(>|(^|[^a-zA-Z0-9_-])(sed[[:space:]]+-i|tee|cp|mv|rm|truncate|chmod|ln|install|dd|perl|python(3(\.[0-9]+)?)?|py[[:space:]]+-3(\.[0-9]+)?|node|ruby|Set-Content|Add-Content|Out-File|Remove-Item|Move-Item|Copy-Item|New-Item|ri|del|move|copy)([^a-zA-Z0-9_-]|$))'
    if [[ $c =~ $write_re ]]; then
      echo "BLOCKED by protect-harness: this command writes to a file that enforces the harness (.claude/settings, or hooks under .claude, .codex, .cursor or .agents). Change it with the Edit tool, which asks the user, or switch a control off on purpose with /harness-toggle." >&2
      exit 2
    fi
  fi
fi
exit 0
