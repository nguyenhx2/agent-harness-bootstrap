#!/usr/bin/env bash
# protect-repos.sh
# Event: PreToolUse   Matcher: Edit|Write
# Enforces: .claude/rules/security-privacy.md
# Layer 2 of the separation-of-duties enforcement for AUDIT workspaces: resolves the target path
# (relative paths against the payload's cwd, `..` collapsed, separators normalized) and blocks any
# Edit/Write inside a product repo dir. Audit agents are READ-ONLY on product source: they record
# findings under docs/findings/ and the user applies the fixes.
#
# CASE-SENSITIVITY NOTE: plain `[ "$a" = "$b" ]` and `case` patterns are case-SENSITIVE by default
# - exactly what this hook needs (the bash twin of PowerShell's -ceq); bash is only safe here BY
# DEFAULT, not by design. Do NOT rewrite with `grep -i`, and do not run under
# `shopt -s nocasematch` (it flips `case` and `[[ ]]` to case-insensitive): repo 'Backend' would
# then also match docs/findings/backend/... and block the agent's own finding writes.
#
# {{REPO_DIR_LIST}} = the repo dir names in EXACT on-disk casing, SPACE-SEPARATED,
# e.g. Repo-One repo-two. The settings.json deny globs and rules/agent-guardrails.md remain the
# backstop for exotic spellings.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (message on stderr, shown
# to Claude); exit 0 = allow.

# JSON extraction: jq is preferred but is NOT installed by default on macOS, and a missing jq
# would make this hook silently fail OPEN - a read-only guard that permits every write. Fall back
# to perl (core JSON::PP - ships with macOS and every Linux), then python3. With no extractor at
# all, or a payload it cannot read, the write is refused: a blocking guard never fails open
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
    none)  echo "BLOCKED by protect-repos: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by protect-repos: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by protect-repos: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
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

# lexical_norm PATH: `.` and `..` collapsed by text alone, for when nothing on disk can resolve the
# path. macOS realpath has no -m, and a Write into a directory that does not exist yet has no
# directory to cd into; both used to end in `exit 0`, which let every such write into a product
# repo through.
lexical_norm() {
  local p=$1 seg lead= drive= parts out=()
  case $p in
    [A-Za-z]:/*) drive=${p%%/*}; p=${p#*/}; lead=/ ;;
    /*) lead=/ ;;
  esac
  IFS=/ read -r -a parts <<< "$p"
  for seg in "${parts[@]}"; do
    case $seg in
      ''|.) ;;
      ..) [ "${#out[@]}" -gt 0 ] && unset "out[$((${#out[@]} - 1))]" ;;
      *) out+=("$seg") ;;
    esac
  done
  local IFS=/
  printf '%s%s%s' "$drive" "$lead" "${out[*]}"
}

read_payload
[[ $payload == *[![:space:]]* ]] || fail_closed empty
json_fields tool_input.file_path cwd
[ "$JF_OK" = 1 ] || fail_closed
path=${JF[0]}
[ -z "$path" ] && exit 0

base=${JF[1]}
[ -z "$base" ] && base=$(pwd)

case "$path" in
  /*|[A-Za-z]:/*) abs="$path" ;;
  *) abs="$base/$path" ;;
esac
abs=${abs//\\//}

norm=
if command -v realpath >/dev/null 2>&1; then
  norm=$(realpath -m "$abs" 2>/dev/null)   # -m: target may not exist yet (Write)
fi
if [ -z "$norm" ]; then
  dir=${abs%/*} file=${abs##*/}
  resolved=$(cd "$dir" 2>/dev/null && pwd -P) && norm="$resolved/$file"
fi
[ -n "$norm" ] || norm=$(lexical_norm "$abs")
norm=${norm//\\//}
norm=${norm%/}

root="{{WORKSPACE_ROOT}}"
root=${root//\\//}
root=${root%/}
repos="{{REPO_DIR_LIST}}"   # space-separated, EXACT on-disk casing

case "$norm" in
  "$root"/*)
    # Inside the workspace root: only the FIRST segment of the relative path can name a repo.
    # docs/findings/backend/... has first segment 'docs' -> passes even if a repo is 'Backend'.
    rel="${norm#"$root"/}"
    first="${rel%%/*}"
    for r in $repos; do
      if [ "$first" = "$r" ]; then
        echo "BLOCKED: '$norm' is inside product repo '$r'. This is a read-only audit workspace (separation of duties): agents never modify product source. Record a finding in docs/findings/ instead; the user applies fixes." >&2
        exit 2
      fi
    done
    ;;
  *)
    # Outside the workspace root (unexpected): conservative - block if ANY segment names a repo.
    # Do NOT set IFS=/ around these loops: a changed IFS also breaks the space-splitting of
    # $repos itself ('Backend CMS' stays one word and matches nothing - silently allow-all).
    hit=$(printf '%s\n' "$norm" | tr '/' '\n' | while IFS= read -r seg; do
      for r in $repos; do
        [ "$seg" = "$r" ] && { printf '%s' "$r"; exit 0; }
      done
    done)
    if [ -n "$hit" ]; then
      echo "BLOCKED: '$norm' contains product-repo dir '$hit'. Read-only audit workspace: agents never modify product source." >&2
      exit 2
    fi
    ;;
esac
exit 0
