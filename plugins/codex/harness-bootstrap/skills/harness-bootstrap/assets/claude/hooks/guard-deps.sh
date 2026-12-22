#!/usr/bin/env bash
# guard-deps.sh
# Event: PreToolUse   Matcher: Edit|Write|Bash|PowerShell
# Flag: purpose_code
# Enforces: .claude/rules/security-privacy.md (supply chain)
# BLOCKS (exit 2) the three ways an agent changes what code the project runs without leaving a
# reviewable, reproducible trail:
#   1. Edit/Write of a lockfile (package-lock.json, yarn.lock, pnpm-lock.yaml, bun.lock(b),
#      npm-shrinkwrap.json, poetry.lock, Pipfile.lock, uv.lock, Cargo.lock, go.sum, Gemfile.lock,
#      composer.lock, packages.lock.json, gradle.lockfile). A lockfile is generated: a hand edit
#      produces integrity hashes nothing verified. Change the manifest and run the package manager.
#   2. Piping a download straight into an interpreter: `curl ... | sh`, `wget -O- ... | bash`,
#      `irm ... | iex`, `iex (iwr ...)`. Nothing on disk to review, nothing pinned.
#   3. Installing from an unpinned remote source: a VCS or URL spec (`git+https://...`,
#      `github:org/repo`, `https://.../pkg.tgz`) with no commit SHA or content hash, `go install
#      x@latest`, `cargo install --git` without `--rev`. Registry installs by name are NOT blocked:
#      those are what the lockfile exists to pin.
#
# WHY BLOCK, NOT WARN: each of these runs code that nobody reviewed, and by the time a warning is
# read the install script has already executed. Each message names the pinned alternative.
#
# PARITY CONTRACT: guard-deps.sh and guard-deps.ps1 must stay behaviorally EQUIVALENT.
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
    none)  echo "BLOCKED by guard-deps: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by guard-deps: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by guard-deps: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
  esac
  exit 2
}

block() {
  echo "BLOCKED by guard-deps: $1" >&2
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

read_payload
[[ $payload == *[![:space:]]* ]] || fail_closed empty
# Every shell block below needs a download tool, Invoke-Expression, or a package manager name
# starting a word (the same test the install check opens with, widened to segment separators).
# A lockfile path takes the full path.
FAST_GATE='[Cc][Uu][Rr][Ll]|[Ww][Gg][Ee][Tt]|[Ii][Ww][Rr]|[Ii][Rr][Mm]|[Ii][Ee][Xx]|[Ii][Nn][Vv][Oo][Kk][Ee]-|(^|[[:space:]/&|;])(pip3?|uv|poetry|pipx|npm|yarn|pnpm|bun|cargo|go|gem|composer)[[:space:]]'
case $payload in *'"file_path"'*) ;; *) fast_str command && fast_unmatched "$FAST_GATE" && fast_object && exit 0 ;; esac
json_fields tool_input.file_path tool_input.command
[ "$JF_OK" = 1 ] || fail_closed

path="${JF[0]}"
cmd="${JF[1]}"

# --- 1. hand edits to a lockfile ------------------------------------------------------------
if [ -n "$path" ]; then
  base=$(printf '%s' "$path" | tr '\\' '/')
  base=${base##*/}
  case "$base" in
    package-lock.json|npm-shrinkwrap.json|yarn.lock|pnpm-lock.yaml|bun.lock|bun.lockb|poetry.lock|Pipfile.lock|uv.lock|Cargo.lock|go.sum|Gemfile.lock|composer.lock|packages.lock.json|gradle.lockfile)
      block "$base is generated by the package manager - a hand edit leaves integrity hashes nothing verified. Change the manifest (package.json, pyproject.toml, Cargo.toml, go.mod, ...) and run the package manager to regenerate the lockfile."
      ;;
  esac
  exit 0
fi

[ -z "$cmd" ] && exit 0

# --- 2. download piped into an interpreter ----------------------------------------------------
if printf '%s' "$cmd" | grep -Eiq '(curl|wget|iwr|irm|Invoke-WebRequest|Invoke-RestMethod)[^|]*\|[[:space:]]*(sudo[[:space:]]+)?(sh|bash|zsh|dash|python(3(\.[0-9]+)?)?|py([[:space:]]+-3(\.[0-9]+)?)?|node|perl|ruby|iex|Invoke-Expression|pwsh|powershell)([^a-zA-Z0-9_-]|$)'; then
  block "piping a download into an interpreter runs code nobody reviewed and nothing pins. Download the script to a file, read it, pin its version or checksum, then run it - or ask the user to."
fi
if printf '%s' "$cmd" | grep -Eiq '(iex|Invoke-Expression)[[:space:]]*\(?[[:space:]]*\(?[[:space:]]*(irm|iwr|Invoke-RestMethod|Invoke-WebRequest|New-Object)'; then
  block "Invoke-Expression on downloaded content runs code nobody reviewed. Save it to a file, read it, pin it, then run it - or ask the user to."
fi

# --- 3. installs from unpinned remote sources -------------------------------------------------
segments=$(printf '%s\n' "$cmd" | sed -E 's/(&&|\|\||;|\|)/\n/g')
while IFS= read -r seg; do
  # is this segment an install?
  printf '%s' "$seg" | grep -Eq '(^|[[:space:]/])(pip3?|uv|poetry|pipx|npm|yarn|pnpm|bun|cargo|go|gem|composer)[[:space:]]' || continue
  printf '%s' "$seg" | grep -Eq '(pip3?|pipx|uv pip)[[:space:]]+install|uv[[:space:]]+add|poetry[[:space:]]+add|npm[[:space:]]+(i|install|add)([[:space:]]|$)|yarn[[:space:]]+(add|global[[:space:]]+add)|pnpm[[:space:]]+(add|i|install)([[:space:]]|$)|bun[[:space:]]+(add|install|i)([[:space:]]|$)|cargo[[:space:]]+install|go[[:space:]]+(install|get)|gem[[:space:]]+install|composer[[:space:]]+require' || continue

  if printf '%s' "$seg" | grep -Eq 'go[[:space:]]+(install|get)[[:space:]].*@latest([^a-zA-Z0-9_.-]|$)'; then
    block "go install/get with @latest resolves to whatever was published last. Pin a version (module@v1.2.3)."
  fi
  if printf '%s' "$seg" | grep -Eq 'cargo[[:space:]]+install[[:space:]].*--git' && ! printf '%s' "$seg" | grep -Eq -- '--(rev|tag)([[:space:]=]|$)'; then
    block "cargo install --git without --rev or --tag builds whatever the default branch holds today. Add --rev <commit-sha>."
  fi
  # cargo pins a git source with a flag, not in the URL - the URL is checked above
  printf '%s' "$seg" | grep -Eq 'cargo[[:space:]]+install[[:space:]]' && continue

  set -f
  read -ra toks <<< "$seg"
  set +f
  for t in "${toks[@]}"; do
    t=${t#\"}; t=${t%\"}; t=${t#\'}; t=${t%\'}
    remote=0
    case "$t" in
      git+*|git://*|github:*|gitlab:*|bitbucket:*|http://*|https://*) remote=1 ;;
      *@git+*|*@http://*|*@https://*) remote=1 ;;
    esac
    [ "$remote" -eq 0 ] && continue
    # pinned: a commit SHA after @ or # at the end, or a content hash fragment
    printf '%s' "$t" | grep -Eq '[@#][0-9a-fA-F]{7,40}$' && continue
    printf '%s' "$t" | grep -Eq '#(sha256|sha384|sha512)=[0-9a-fA-F]+$' && continue
    printf '%s' "$t" | grep -Eq '#(sha256|sha384|sha512)=[0-9a-fA-F]+&' && continue
    block "'$t' installs from a remote source with no commit SHA or hash, so the next install can fetch different code. Pin it (git+https://host/org/repo@<commit-sha>, or a URL with #sha256=<hash>), or install a released version from the registry."
  done
done <<< "$segments"

exit 0
