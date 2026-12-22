#!/usr/bin/env bash
# secret-guard.sh
# Events: UserPromptSubmit (no matcher) and PostToolUse (Matcher: Bash|PowerShell|Read|Grep)
# Flag: hooks_strict
# Enforces: .claude/rules/security-privacy.md (a secret value never enters the transcript)
# Looks for credential-shaped strings - the vendor formats in PATTERNS below (cloud, code-host,
# package-registry, AI-provider and payment keys) and PEM private-key headers - in two places:
#   UserPromptSubmit: BLOCKS (exit 2). The prompt is not sent, so the key never reaches the model,
#     the transcript or the provider's logs. stderr goes to the USER (Claude never sees it): it
#     names the kind of key and asks them to send it by reference instead, and to rotate it if it
#     was pasted anywhere else.
#   PostToolUse: WARNS (additionalContext, exit 0) when a tool's output contained one - `cat` of a
#     config file, `printenv`, a log. The value is already in the transcript and cannot be pulled
#     back, so blocking is impossible; what is still possible is not spreading it further and
#     telling the user which secret to rotate.
#
# The patterns are vendor formats with fixed prefixes and lengths, chosen so ordinary text, hashes
# and UUIDs do not match. No generic "password=" rule: it fires on every config example and a
# guard that cries wolf gets switched off. protect-secrets stops the obvious reads; this catches
# what got past it.
#
# PARITY CONTRACT: secret-guard.sh and secret-guard.ps1 must stay behaviorally EQUIVALENT - same
# pattern list, same order, same labels, same documented-example allow-list.
#
# Contract: reads the hook JSON payload on stdin. exit 2 = block the prompt (reason on stderr, to
# the user); exit 0 otherwise, optionally with hookSpecificOutput JSON on stdout. Fails CLOSED on
# an unreadable payload (hooks/README.md, "Failure modes"): exit 2 holds back a prompt, and on
# PostToolUse only shows the reason to Claude.

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.sh).
[ -f "${0%/*}/../state/hook-log.on" ] && . "${0%/*}/lib/hook-log.sh" 2>/dev/null && hook_log

PATTERNS=(
  'Anthropic API key|sk-ant-[A-Za-z0-9_-]{20,}'
  'OpenAI API key|sk-(proj-)?[A-Za-z0-9_-]{32,}'
  'AWS access key id|(AKIA|ASIA)[0-9A-Z]{16}'
  'GitHub token|(gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{60,})'
  'Slack token|xox[abprs]-[A-Za-z0-9-]{10,}'
  'Stripe live key|(sk|rk)_live_[A-Za-z0-9]{20,}'
  'Google API key|AIza[0-9A-Za-z_-]{35}'
  'Google OAuth client secret|GOCSPX-[A-Za-z0-9_-]{28}'
  'ElevenLabs API key|sk_[0-9a-f]{48}'
  'GitLab token|glpat-[A-Za-z0-9_-]{20,}'
  'Hugging Face token|hf_[A-Za-z]{34}'
  'npm token|npm_[A-Za-z0-9]{36}'
  'PyPI token|pypi-AgEIcHlwaS5vcmc[A-Za-z0-9_-]{50,}'
  'SendGrid API key|SG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}'
  'Groq API key|gsk_[A-Za-z0-9]{52}'
  'xAI API key|xai-[A-Za-z0-9]{80}'
  'DigitalOcean token|do[por]_v1_[a-f0-9]{64}'
  'Shopify token|shp(at|ca|pa|ss)_[a-fA-F0-9]{32}'
  'private key|-----BEGIN ([A-Z]+ )?PRIVATE KEY-----'
)

# json_fields KEY... -> JF array; the pseudo-key @response yields tool_response serialized as
# JSON text (whatever its shape), so the scan sees every string in it.
json_fields() {
  local keys=("$@")
  JF=() JF_OK=0 JF_PARSER=
  if [[ $payload != *[![:space:]]* ]]; then
    JF_PARSER=empty
  elif command -v jq >/dev/null 2>&1; then
    JF_PARSER=jq
    local k v
    for k in "${keys[@]}"; do
      if [ "$k" = "@response" ]; then
        v=$(printf '%s' "$payload" | jq -c 'if type != "object" then error("not an object") else . end | (.tool_response // empty)' 2>/dev/null) && JF_OK=1
        JF+=("$v")
      else
        v=$(printf '%s' "$payload" | jq -r --arg k "$k" 'if type != "object" then error("not an object") else . end | (getpath($k | split(".")) | if type == "string" or type == "boolean" or type == "number" then tostring else empty end)' 2>/dev/null) && JF_OK=1
        JF+=("$v")
      fi
    done
  elif command -v perl >/dev/null 2>&1; then
    JF_PARSER=perl
    while IFS= read -r -d '' v; do JF+=("$v"); done < <(
      printf '%s' "$payload" | perl -0777 -MJSON::PP -e '
        local $/; my $d = eval { decode_json(<STDIN>) };
        for my $k (@ARGV) {
          if ($k eq q{@response}) {
            my $r = (ref($d) eq "HASH") ? $d->{tool_response} : undef;
            my $o = !defined $r ? "" : ref $r ? JSON::PP->new->canonical->encode($r) : $r;
            $o =~ s/\0//g;
            print($o . "\0");
            next;
          }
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
          $o =~ s/\0//g;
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
    if k == "@response":
        r = root.get("tool_response") if isinstance(root, dict) else None
        out.append("" if r is None else r if isinstance(r, str) else json.dumps(r, sort_keys=True))
        continue
    v = root
    for p in k.split("."):
        v = v.get(p) if isinstance(v, dict) else None
        if v is None: break
    if isinstance(v, bool): out.append("true" if v else "false")
    elif isinstance(v, (str, int, float)): out.append(str(v))
    else: out.append("")
out.append("1" if isinstance(root, dict) else "0")
sys.stdout.write("\0".join(o.replace("\0", "") for o in out) + "\0")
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
    none)  echo "BLOCKED by secret-guard: no jq, perl or python3 on PATH to read the hook payload, and a blocking guard never fails open. Install one of them (Git for Windows and macOS ship perl)." >&2 ;;
    empty) echo "BLOCKED by secret-guard: the hook payload was empty, and a blocking guard never fails open." >&2 ;;
    *)     echo "BLOCKED by secret-guard: the hook payload is not a JSON object ${JF_PARSER:-the parser} could read (perl needs its core JSON::PP module), and a blocking guard never fails open." >&2 ;;
  esac
  exit 2
}

# Keys published in vendor documentation as placeholders. They match the patterns by design and
# grant nothing, and blocking them blocks every question about the docs that contain them. They are
# removed before the scan, so a real key next to one is still caught.
# Split so this file never holds a literal a repository secret scanner would flag.
EXAMPLES=(
  'AKIA''IOSFODNN7EXAMPLE'
  'AKIA''I44QH8DHBEXAMPLE'
)

# first_hit TEXT -> label of the first pattern that matches, or nothing
first_hit() {
  local entry text="$1" ex
  for ex in "${EXAMPLES[@]}"; do text=${text//"$ex"/}; done
  for entry in "${PATTERNS[@]}"; do
    if printf '%s' "$text" | grep -Eq -e "${entry#*|}"; then
      printf '%s' "${entry%%|*}"
      return 0
    fi
  done
  return 1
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
json_fields hook_event_name prompt tool_name @response
[ "$JF_OK" = 1 ] || fail_closed
event="${JF[0]}"

case "$event" in
  UserPromptSubmit)
    [ -z "${JF[1]}" ] && exit 0
    kind=$(first_hit "${JF[1]}") || exit 0
    echo "secret-guard: this prompt was NOT sent - it contains what looks like a $kind. Once a key is in the conversation it stays in the transcript and the provider's logs. Put it in a local env file or a secret store and refer to it by name (for example: the key in STRIPE_KEY). If you pasted it anywhere else, rotate it." >&2
    exit 2
    ;;
  PostToolUse)
    [ -z "${JF[3]}" ] && exit 0
    kind=$(first_hit "${JF[3]}") || exit 0
    tool=$(printf '%s' "${JF[2]}" | tr -cd 'A-Za-z0-9_-')
    hook_log_decision=warn hook_log_reason=secret-in-output
    printf '%s\n' "{\"hookSpecificOutput\":{\"hookEventName\":\"PostToolUse\",\"additionalContext\":\"secret-guard: the output of that $tool call contains what looks like a $kind. It is now in the transcript. Do not repeat, quote, summarize or write it anywhere, and do not run anything that would print it again. Tell the user which secret was exposed and where it came from, so they can rotate it.\"}}"
    exit 0
    ;;
esac
exit 0
