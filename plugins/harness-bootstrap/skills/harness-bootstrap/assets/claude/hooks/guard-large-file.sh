#!/usr/bin/env bash
# guard-large-file.sh
# Event: PreToolUse   Matcher: Bash|PowerShell
# Flag: hooks_strict
# Enforces: .claude/rules/code-quality.md (repository hygiene)
# BLOCKS (exit 2) a `git add` or `git commit` that would put into history:
#   - any file larger than 5 MB (LIMIT_KB below), or
#   - a binary artifact by extension - archives, executables and libraries, media, local
#     databases, ML weights (BIN_EXT below) - whatever its size,
# unless the path is tracked by Git LFS (`git check-attr filter` reports `lfs`).
# `git add` is checked with `git add --dry-run <same args>`, so `git add -A && git commit` is
# caught at the add, before anything is staged. `git commit` checks what is already staged, plus
# the tracked changes `-a` would stage.
#
# WHY BLOCK, NOT WARN: a blob in history stays in every clone forever; removing it later means
# rewriting history on a shared branch. A local database or a model dump is also the most common
# way customer data ends up in a repository. The fix (LFS, .gitignore, or an artifact store) is
# cheap at this moment and expensive after the push.
#
# PARITY CONTRACT: guard-large-file.sh and guard-large-file.ps1 must stay behaviorally
# EQUIVALENT - same limit, same extension list, same LFS exemption.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (reason on stderr, shown
# to Claude); exit 0 = allow. Fails CLOSED on an unreadable payload
# (hooks/README.md, "Failure modes"); allows when git is missing, since nothing can be committed.

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.sh).
[ -f "${0%/*}/../state/hook-log.on" ] && . "${0%/*}/lib/hook-log.sh" 2>/dev/null && hook_log

LIMIT_KB=5120
BIN_EXT='zip|tar|gz|tgz|bz2|xz|7z|rar|jar|war|exe|dll|so|dylib|bin|iso|dmg|msi|mp4|mov|avi|mkv|mp3|wav|flac|psd|sqlite|sqlite3|db|mdb|parquet|pkl|pickle|pt|pth|onnx|h5|ckpt|safetensors'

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
    none)  echo "BLOCKED by guard-large-file: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by guard-large-file: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by guard-large-file: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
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

unquote() {
  local t=$1
  t=${t#\"}; t=${t%\"}; t=${t#\'}; t=${t%\'}
  printf '%s' "$t"
}

# check_paths ROOT DIR < newline-separated repo-relative paths; blocks on the first offender
check_paths() {
  local root=$1 dir=$2 f ext kb
  while IFS= read -r f; do
    [ -z "$f" ] && continue
    [ -f "$root/$f" ] || continue
    if git -C "$root" check-attr filter -- "$f" 2>/dev/null | grep -q ': filter: lfs$'; then
      continue
    fi
    ext=$(printf '%s' "${f##*.}" | tr 'A-Z' 'a-z')
    if [ "$ext" != "$f" ] && printf '%s' "$ext" | grep -Eqx "$BIN_EXT"; then
      echo "BLOCKED by guard-large-file: '$f' is a binary artifact (.$ext). Committed, it stays in every clone forever - and a local database or model dump is the usual way real data leaks into a repo. Add it to .gitignore, track it with Git LFS (git lfs track '*.$ext'), or keep it in an artifact store." >&2
      exit 2
    fi
    kb=$(( $(wc -c < "$root/$f" 2>/dev/null || echo 0) / 1024 ))
    if [ "$kb" -gt "$LIMIT_KB" ]; then
      echo "BLOCKED by guard-large-file: '$f' is ${kb} KB, over the ${LIMIT_KB} KB limit. Large blobs stay in history forever. Track it with Git LFS, generate it at build time, or keep it out of the repo." >&2
      exit 2
    fi
  done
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

read_payload
[[ $payload == *[![:space:]]* ]] || fail_closed empty
# The guard only acts on `git ... add` and `git ... commit`.
fast_str command && fast_unmatched '[Aa][Dd][Dd]|[Cc][Oo][Mm][Mm][Ii][Tt]' && fast_object && exit 0
json_fields tool_input.command cwd
[ "$JF_OK" = 1 ] || fail_closed
cmd="${JF[0]}"
[ -z "$cmd" ] && exit 0
printf '%s' "$cmd" | grep -Eq '(^|[^a-zA-Z0-9_-])git([^a-zA-Z0-9_-]|$)' || exit 0
command -v git >/dev/null 2>&1 || exit 0
base_cwd=$(norm_path "${JF[1]}")
[ -z "$base_cwd" ] && base_cwd=$(pwd)

workdir="$base_cwd"
segments=$(printf '%s\n' "$cmd" | sed -E 's/(&&|\|\||;|\|)/\n/g')
while IFS= read -r seg; do
  set -f
  read -ra toks <<< "$seg"
  set +f
  n=${#toks[@]}
  [ "$n" -eq 0 ] && continue
  if [ "${toks[0]}" = "cd" ] && [ "$n" -ge 2 ]; then
    d=$(unquote "${toks[1]}" | tr '\\' '/')
    case "$d" in /*|[A-Za-z]:/*) workdir=$(norm_path "$d") ;; *) workdir="$workdir/$d" ;; esac
    continue
  fi
  for ((i = 0; i < n; i++)); do
    tok=$(unquote "${toks[i]}")
    case "$tok" in git|*/git) ;; *) continue ;; esac
    gdir="$workdir"; sub=""; k=$((i + 1))
    while [ "$k" -lt "$n" ]; do
      a=$(unquote "${toks[k]}")
      case "$a" in
        -C) k=$((k + 1)); d=$(unquote "${toks[k]}" | tr '\\' '/')
            case "$d" in /*|[A-Za-z]:/*) gdir=$(norm_path "$d") ;; *) gdir="$gdir/$d" ;; esac ;;
        -c|--git-dir|--work-tree|--namespace|--config-env) k=$((k + 1)) ;;
        -*) ;;
        *) sub="$a"; break ;;
      esac
      k=$((k + 1))
    done
    root=$(git -C "$gdir" rev-parse --show-toplevel 2>/dev/null) || break
    [ -z "$root" ] && break
    root=$(norm_path "$root")
    args=()
    for ((j = k + 1; j < n; j++)); do
      a=$(unquote "${toks[j]}")
      case "$a" in *'>'*|*'<'*) break ;; esac
      args+=("$a")
    done
    case "$sub" in
      add)
        git -C "$gdir" add --dry-run "${args[@]}" 2>/dev/null | sed -nE "s/^add '(.*)'\$/\1/p" | { check_paths "$root" "$gdir"; } || exit 2
        ;;
      commit)
        git -C "$gdir" diff --cached --name-only 2>/dev/null | { check_paths "$root" "$gdir"; } || exit 2
        all=0
        skip=0
        for a in "${args[@]}"; do
          if [ "$skip" -eq 1 ]; then skip=0; continue; fi
          case "$a" in
            --all) all=1 ;;
            -m|-F|-C|-c|--author|--date|--file) skip=1 ;;
            --*) ;;
            -*) printf '%s' "$a" | grep -q 'a' && all=1
                printf '%s' "$a" | grep -Eq '[mFCc]$' && skip=1 ;;
          esac
        done
        if [ "$all" -eq 1 ]; then
          git -C "$gdir" diff --name-only 2>/dev/null | { check_paths "$root" "$gdir"; } || exit 2
        fi
        ;;
    esac
    break
  done
done <<< "$segments"
exit 0
