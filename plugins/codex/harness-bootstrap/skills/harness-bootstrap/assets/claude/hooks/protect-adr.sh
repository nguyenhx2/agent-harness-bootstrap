#!/usr/bin/env bash
# protect-adr.sh
# Event: PreToolUse   Matcher: Edit|Write
# Enforces: .claude/rules/docs-workflow.md
# Blocks edits to ADRs whose on-disk status is "Accepted" (ADRs are immutable; a change means a
# NEW ADR that supersedes the old one).
#
# TIMING NOTE: the hook reads the ON-DISK (pre-edit) status, so the very edit that flips
# `proposed -> accepted` passes - it sees the OLD status - but every edit AFTER it is blocked,
# including fixing now-stale prose in the same file. Land all other edits FIRST and make the
# accept-flip its own final commit; after that the file is frozen.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (message on stderr, shown
# to Claude); exit 0 = allow.

# JSON extraction: jq is preferred but is NOT installed by default on macOS, and a missing jq
# would make this hook silently fail OPEN. Fall back to perl (core JSON::PP - ships with macOS and
# every Linux), then python3. With no extractor at all, or a payload it cannot read, the
# edit is refused: a blocking guard never fails open (hooks/README.md, "Failure modes").
# json_fields fetches every field this hook needs in ONE parser invocation instead of one per
# field - see hooks/README.md. Sets array JF, same length as the arg list, in order.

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
    none)  echo "BLOCKED by protect-adr: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by protect-adr: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by protect-adr: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
  esac
  exit 2
}

# Normalize a filesystem path so the hook resolves it on every shell it can plausibly run under.
#
# WHY THIS EXISTS: a bash on Windows cannot resolve a drive-letter path ("C:/x") in a file test - it
# reports "not found" with no error. In a security hook that means FAIL OPEN: the guard silently
# stops guarding. Worse, the three Windows bashes disagree about the mount prefix:
#     WSL         C:/x -> /mnt/c/x
#     git-bash    C:/x -> /c/x
#     MSYS2       C:/x -> /c/x
# so hardcoding either prefix breaks the other. We ask the platform's own converter first
# (wslpath / cygpath), and only probe as a last resort. On Linux and macOS there is no drive
# letter, so this is a no-op and costs nothing.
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
  # No converter available: pick whichever mount root actually exists.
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
json_fields tool_input.file_path cwd tool_input.command tool_name
[ "$JF_OK" = 1 ] || fail_closed
# An edit names one path. A Codex patch names every file it touches, inside its text.
PP=("${JF[0]}")
[[ ${JF[3]} == apply_patch || ${JF[2]} == *'*** Begin Patch'* ]] && patch_paths "${JF[2]}"
[ -z "${PP[0]}" ] && exit 0

# Resolve against the payload's cwd so a relative file_path is checked against the right file
# (parity with the PowerShell flavor).
#
# An ABSOLUTE file_path must go through norm_path too, not just the cwd. Under a bash that
# translates paths (WSL, and Cygwin the same way), `[ -f "C:/repo/docs/.../ADR-001.md" ]` is
# false, so the -f test below fell through and this hook allowed the edit. The PowerShell twin
# accepts `C:/...` natively, so the guard held on Windows and failed open on posix - the exact
# asymmetry the port self-test caught once it started exercising both flavors.
base=$(norm_path "${JF[1]}")
[ -z "$base" ] && base=$(pwd)
for path in "${PP[@]}"; do
  abs=${path//\\//}
  case "$abs" in
    [A-Za-z]:/*) abs=$(norm_path "$abs") ;;
    /*) ;;
    *) abs="${base//\\//}/$abs" ;;
  esac

  [[ $abs =~ docs/architecture/decisions/ADR-[0-9]+[^/]*\.md$ ]] || continue

  if [ -f "$abs" ] && head -10 "$abs" | grep -Eq '^status:[[:space:]]*Accepted'; then
    echo "BLOCKED: this ADR has status Accepted and is immutable. Create a new ADR with /new-adr and mark the old one 'Superseded by ADR-NNN' (only the status line may change)." >&2
    exit 2
  fi
done
exit 0
