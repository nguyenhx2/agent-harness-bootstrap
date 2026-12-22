#!/usr/bin/env bash
# protect-secrets.sh
# Event: PreToolUse   Matcher: Read|Edit|Write|Bash
# Enforces: .claude/rules/security-privacy.md
# Blocks three things:
#   1. file access (Read/Edit/Write) to secret-bearing paths: .env* (except .env.example), key
#      material (*.pem/*.key/*.pfx/*.p12), secrets?/ + credentials? dirs, service-account JSON, .npmrc/.pypirc/.netrc
#   2. shell commands that read/copy a .env file
#   3. destructive DB commands ({{DB_RESET_PATTERN}})
#
# PARITY CONTRACT: protect-secrets.sh and protect-secrets.ps1 must stay behaviorally EQUIVALENT -
# same secret-file globs, same command patterns, same block conditions. If you change one, change
# the other. The command alternation below carries the PowerShell spellings (Get-Content, gc,
# type, copy) as well as the POSIX ones (cat, more, less, head, tail, cp, echo). The cmdlet names
# cannot occur in a POSIX shell, but keeping the regex identical to the .ps1 twin is worth more
# than pruning dead alternatives - and `type` IS a real POSIX shell builtin, so it stays.
#
# CASE-SENSITIVITY: matching here is intentionally case-INSENSITIVE (`grep -Ei`) to match
# PowerShell -match's default, so `.ENV` and `CAT` cannot slip through. This is the opposite of
# check-commit-msg.sh, whose lowercase checks must stay case-sensitive.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (message on stderr, shown
# to Claude); exit 0 = allow.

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
    none)  echo "BLOCKED by protect-secrets: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by protect-secrets: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by protect-secrets: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
  esac
  exit 2
}

secret_pattern='(^|/)\.env(\.[^/]+)?$|(^|/)(secrets?|credentials?)/|\.(pem|key|pfx|p12|ppk|asc|gpg)$|service[-_]?account.*\.json$|(^|/)id_(rsa|dsa|ecdsa|ed25519)(\.pub)?$|(^|/)\.(npmrc|pypirc|netrc)$|(^|/)\.aws/credentials$|(^|/)\.ssh/'
allow_pattern='\.env\.example$'
# A closed list of reader verbs was the wrong shape: anything off the list read secrets
# freely (`strings .env`, `rtk read .env`, any wrapper installed tomorrow). Match the FILE
# instead, then subtract the forms that may legitimately name it. Best-effort by nature - a
# command can obfuscate the path - which is why settings.json deny rules sit behind this.
# The name ends at anything a file name cannot contain - a pipe, a redirect, a bracket, a comma
# from brace expansion - not only at a space or quote: `cat .env|base64` and `(cat .env)` once
# walked past a terminator list that stopped at space, quote, ; and &.
cmd_pattern='(^|[^a-zA-Z0-9_./-])[^[:space:]]*\.env(\.[a-zA-Z0-9_-]+)?([^a-zA-Z0-9_.-]|$)'
# Scrubbed off BEFORE the test, so a command whose only secret mentions are these is allowed:
#   > .env.local                  writing a local env file is setup, not disclosure
#   .env.example                  the tracked placeholder
#   env-read.py                   the sanctioned value-free path
#   cp .env.example .env.local    seeding a local file from the example
# Scrubbing rather than a second allow-regex matters: `cat .env > .env.bak` must still block,
# and it does, because only the redirect target is removed and `cat .env` survives the scrub.
#   --exclude='.env*'             grep told NOT to read it
cmd_scrub='s/--exclude(-dir)?=[^[:space:]]*//g; s/(cp|copy|mv|Copy-Item)[[:space:]]+[^[:space:]]*\.env\.example[[:space:]]+[^[:space:]]*\.env(\.[a-zA-Z0-9_-]+)?//g; s/>>?[[:space:]]*[^[:space:]]*\.env(\.[a-zA-Z0-9_-]+)?//g; s/[^[:space:]]*\.env\.example//g; s/[^[:space:]]*env-read\.py[^;&|]*//g'
db_reset_pattern='{{DB_RESET_PATTERN}}'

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
# A shell call can only be blocked here for naming a .env file or for matching the DB-reset
# pattern. The pattern is user-supplied, so it is tried here only when this bash can match
# case-insensitively (nocasematch on =~ is proven on the spot) and the pattern is plain ASCII with
# no anchor or backslash - grep reads ^ $ per line and knows GNU escapes that bash's regex may not.
# Anything else takes the full path. A file_path always does.
fast_db_unmatched() {
  local rc=0 had=${LC_ALL+x} old=${LC_ALL-}
  LC_ALL=C
  case $db_reset_pattern in *[!\ -~]*|*'^'*|*'$'*|*'\'*) rc=1 ;; esac
  if [ "$had" = x ]; then LC_ALL=$old; else unset LC_ALL; fi
  [ "$rc" -eq 0 ] || return 1
  rc=1
  shopt -s nocasematch
  if [[ AbC =~ ^aBc$ ]]; then fast_unmatched "$db_reset_pattern" && rc=0; fi
  shopt -u nocasematch
  return $rc
}
case $payload in
  *'"file_path"'*) ;;
  # Also falls through for a dot-name carrying a glob, quote, brace or backslash (`.e?v`,
  # `.e""nv`) and for any grep: see 2b below.
  *) fast_str command && fast_unmatched '\.[Ee][Nn][Vv]' \
       && fast_unmatched '\.[^[:space:]/]*[][*?{"'"'"'\`]' \
       && fast_unmatched '[Gg][Rr][Ee][Pp]' && fast_db_unmatched && fast_object && exit 0 ;;
esac
json_fields tool_input.file_path tool_input.command cwd
[ "$JF_OK" = 1 ] || fail_closed
path="${JF[0]}"
cmd="${JF[1]}"
cwd_posix=${JF[2]//\\//}
cwd_posix=${cwd_posix%/}

block_env() {
  echo "BLOCKED: $1 Values never enter the transcript. Read .env.example for the variable list, or use .claude/scripts/env-read.py (list/check/diff, or run to execute with the values loaded but never printed)." >&2
  exit 2
}

# shell_words CMD: section 2b, with builtins only. The shell rewrites a name before the command
# sees it, so a literal match is not enough.
#   Quote removal: `.e""nv` and `.e\nv` are `.env` by the time cat opens them.
#   Globbing: a word that a .env name would match (`.e?v`, `.env*`, `.e[n]v`, `.*`) is the file.
#     Only a word whose last part starts with a dot can match one: a wildcard never matches a
#     leading dot.
#   Recursive grep: `grep -r KEY .` prints every match inside .env on the way. Refused when it
#     searches the working directory, or a directory holding a .env file, with no --include or
#     env --exclude filter. A .env deeper down than the named directory is not looked for.
shell_words() {
  local c=$1 s w b line i n g rec inc opts pat_seen dir d f found had_nc=0
  local -a ws paths
  c=${c//\"/}; c=${c//\'/}; c=${c//\\/}; c=${c//\`/}
  # the literal test again, on the scrubbed command ($2) with its quotes removed
  s=$2
  s=${s//\"/}; s=${s//\'/}; s=${s//\\/}; s=${s//\`/}
  # an --exclude pattern names what grep must NOT read, so it does not count as naming the file
  while [[ $s =~ (--exclude(-dir)?=[^[:space:]]*) ]]; do s=${s//"${BASH_REMATCH[1]}"/}; done
  [[ $s =~ $cmd_pattern ]] && block_env "this command names a .env file once its quotes are removed."
  shopt -q nocasematch && had_nc=1
  set -f
  # likewise an --exclude pattern is not a word that reads a file
  read -ra ws <<< "${c//[;&|()<>=,\{\}]/ }"
  for i in "${!ws[@]}"; do
    case ${ws[i]} in --exclude|--exclude-dir) unset 'ws[i+1]' ;; esac
  done
  set +f
  shopt -s nocasematch
  for w in "${ws[@]}"; do
    case $w in *[*?[]*) ;; *) continue ;; esac
    b=${w##*/}
    [ "${b:0:1}" = "." ] || continue
    if [[ .env == $b || .env.local == $b || .env.production == $b ]]; then
      [ "$had_nc" -eq 1 ] || shopt -u nocasematch
      block_env "the pattern '$w' expands to a .env file."
    fi
  done
  [ "$had_nc" -eq 1 ] || shopt -u nocasematch
  s=${c//&&/$'\n'}; s=${s//||/$'\n'}; s=${s//;/$'\n'}; s=${s//|/$'\n'}
  while IFS= read -r line; do
    set -f; read -ra ws <<< "$line"; set +f
    n=${#ws[@]}; g=-1
    for ((i = 0; i < n; i++)); do
      case ${ws[i]} in grep|egrep|fgrep|*/grep) g=$i; break ;; esac
    done
    [ "$g" -ge 0 ] || continue
    rec=0; inc=0; opts=1; pat_seen=0; paths=()
    for ((i = g + 1; i < n; i++)); do
      w=${ws[i]}
      if [ "$opts" -eq 1 ] && [ "$w" = "--" ]; then opts=0; continue; fi
      if [ "$opts" -eq 1 ]; then
        case $w in
          --recursive|--dereference-recursive|--directories=recurse) rec=1; continue ;;
          --include|--include=*|--exclude=*env*|--exclude-dir=*) inc=1; continue ;;
          -e|-f|--regexp=*|--file=*) pat_seen=1; continue ;;
          --*) continue ;;
          -*) case $w in *[rR]*) rec=1 ;; esac; continue ;;
        esac
      fi
      if [ "$pat_seen" -eq 0 ]; then pat_seen=1; continue; fi
      paths+=("$w")
    done
    [ "$rec" -eq 1 ] && [ "$inc" -eq 0 ] || continue
    [ "${#paths[@]}" -eq 0 ] && paths=(.)
    for dir in "${paths[@]}"; do
      [ "$dir" = "/" ] || dir=${dir%/}
      found=0
      case $dir in .|./|..|'*'|/|"$cwd_posix") found=1 ;; esac
      if [ "$found" -eq 0 ]; then
        d=$dir
        case $d in /*|[A-Za-z]:/*) ;; *) d="$cwd_posix/$d" ;; esac
        for f in "$d"/.env "$d"/.env.*; do
          if [ -e "$f" ] && [ "${f%.env.example}" = "$f" ]; then found=1; break; fi
        done
      fi
      [ "$found" -eq 1 ] && block_env "grep -r through '$dir' would print what is inside a .env file on the way. Add --include='*.ts' (or --exclude='.env*'), or use the Grep tool."
    done
  done <<< "$s"
  return 0
}

# --- 1. file access ---------------------------------------------------------------------------
if [ -n "$path" ]; then
  norm=${path//\\//}
  if printf '%s' "$norm" | grep -Eqi "$secret_pattern" \
     && ! printf '%s' "$norm" | grep -Eqi "$allow_pattern"; then
    echo "BLOCKED: this file may contain secrets ($norm). Per .claude/rules/agent-guardrails.md, agents do not read/edit secrets. Use .env.example for placeholders." >&2
    exit 2
  fi
fi

# --- 2 + 3. shell commands --------------------------------------------------------------------
if [ -n "$cmd" ]; then
  cmd_scrubbed=$(printf '%s' "$cmd" | sed -E "$cmd_scrub")
  if printf '%s' "$cmd_scrubbed" | grep -Eqi "$cmd_pattern"; then
    echo "BLOCKED: this command names a .env file. Values never enter the transcript. Read .env.example for the variable list, or use .claude/scripts/env-read.py (list/check/diff, or run to execute with the values loaded but never printed)." >&2
    exit 2
  fi
  shell_words "$cmd" "$cmd_scrubbed"
  if printf '%s' "$cmd" | grep -Eqi "$db_reset_pattern"; then
    echo "BLOCKED: destructive DB command. Schema changes go through the controlled migration flow; DB resets must be run by the user themselves." >&2
    exit 2
  fi
fi
exit 0
