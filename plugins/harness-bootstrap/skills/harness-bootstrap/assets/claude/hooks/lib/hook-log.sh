#!/usr/bin/env bash
# lib/hook-log.sh - the activity log every .sh hook shares. Sourced, never run or registered.
#
# Each hook carries one line near its top:
#     [ -f "${0%/*}/../state/hook-log.on" ] && . "${0%/*}/lib/hook-log.sh" 2>/dev/null && hook_log
# With .claude/state/hook-log.on absent (the default) that is one file test: this file is not
# even read, no process starts, nothing is written. With it present, hook_log sets an EXIT trap
# that appends one line per decision to .claude/state/hook-log.jsonl, the file harness-view's
# Activity page reads:
#     {"ts":"2026-12-22T04:33:00.123Z","hook":"guard-destructive","event":"PreToolUse","decision":"block","reason":"exit-2","ms":12}
# decision: block (exit 2), error (any exit but 0 and 2), else allow - or ask / warn when the hook
# assigned hook_log_decision=ask|warn before exiting 0 (a plain assignment, free when off).
# reason: hook_log_reason when the hook set one ([a-z0-9-], 40 at most), else exit-<code>.
# event: hook_event_name from the payload, letters only, else unknown. ms (bash 5+ only): time
# from this line to the exit. A record never holds command text, a path, file content, a prompt
# or an environment value.
#
# The line is one printf to a file opened O_APPEND, so concurrent hooks do not interleave it.
# Past HARNESS_HOOK_LOG_MAX bytes (default 1048576) the log moves to hook-log.jsonl.1, replacing
# the previous one; the size is checked on about one write in 32 (it costs a process), or on
# every write when HARNESS_HOOK_LOG_MAX is set. Every error here is swallowed and the hook's exit
# code is kept: logging can never change a decision.
#
# The switch is a file, not settings.json, so one person's choice does not travel through git
# (.claude/state/ is ignored). harness-view creates it when Activity is enabled for the
# repository and deletes it when Activity is disabled; `touch .claude/state/hook-log.on` does
# the same by hand. Bash 3.2 compatible: no EPOCHREALTIME needed, no ${x,,}, no mapfile.

hook_log() {
  [ -f "${0%/*}/../state/hook-log.on" ] || return 0
  _hl_t0=${EPOCHREALTIME-}
  trap '_hl_rc=$?; _hl_write "$_hl_rc" >/dev/null 2>&1; exit "$_hl_rc"' EXIT
}

_hl_write() {
  local rc=$1 dir log decision reason event name re now s frac ms day sod z era doe yoe y doy mp d m ts line max size
  dir=${0%/*}/../state
  log=$dir/hook-log.jsonl
  case $rc in
    0) decision=allow ;;
    2) decision=block ;;
    *) decision=error ;;
  esac
  if [ "$rc" = 0 ]; then
    case ${hook_log_decision-} in ask|warn) decision=$hook_log_decision ;; esac
  fi
  reason=exit-$rc
  case ${hook_log_reason-} in
    ''|*[!a-z0-9-]*) ;;
    *) [ ${#hook_log_reason} -le 40 ] && reason=$hook_log_reason ;;
  esac
  event=unknown
  re='"hook_event_name"[[:space:]]*:[[:space:]]*"([A-Za-z]{1,40})"'
  [[ ${payload-} =~ $re ]] && event=${BASH_REMATCH[1]}
  name=${0##*/}
  name=${name%.sh}
  case $name in ''|*[!A-Za-z0-9_-]*) name=unknown ;; esac

  # The time, with no process where the shell allows it: EPOCHREALTIME (bash 5), printf's %T
  # (bash 4.2), else date (bash 3.2, macOS).
  ms=
  frac=
  if [ -n "$_hl_t0" ]; then
    now=$EPOCHREALTIME
    s=${now%[.,]*}
    frac=${now#*[.,]}
    ms=$(( (s - ${_hl_t0%[.,]*}) * 1000 + (10#$frac - 10#${_hl_t0#*[.,]}) / 1000 ))
    [ "$ms" -lt 0 ] && ms=0
    frac=.${frac:0:3}
  elif printf -v s '%(%s)T' -1 2>/dev/null; then
    :
  else
    s=$(date -u +%s) || return 0
  fi
  case $s in ''|*[!0-9]*) return 0 ;; esac
  # Unix seconds to the civil date in UTC (Howard Hinnant's civil_from_days).
  day=$(( s / 86400 ))
  sod=$(( s % 86400 ))
  z=$(( day + 719468 ))
  era=$(( z / 146097 ))
  doe=$(( z - era * 146097 ))
  yoe=$(( (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365 ))
  y=$(( yoe + era * 400 ))
  doy=$(( doe - (365 * yoe + yoe / 4 - yoe / 100) ))
  mp=$(( (5 * doy + 2) / 153 ))
  d=$(( doy - (153 * mp + 2) / 5 + 1 ))
  if [ $mp -lt 10 ]; then m=$(( mp + 3 )); else m=$(( mp - 9 )); fi
  [ $m -le 2 ] && y=$(( y + 1 ))
  printf -v ts '%04d-%02d-%02dT%02d:%02d:%02d%sZ' $y $m $d $(( sod / 3600 )) $(( sod % 3600 / 60 )) $(( sod % 60 )) "$frac"

  printf -v line '{"ts":"%s","hook":"%s","event":"%s","decision":"%s","reason":"%s"%s}' \
    "$ts" "$name" "$event" "$decision" "$reason" "${ms:+,\"ms\":$ms}"

  max=${HARNESS_HOOK_LOG_MAX-}
  case $max in ''|*[!0-9]*) max= ;; esac
  if [ -f "$log" ] && { [ -n "$max" ] || [ $(( RANDOM % 32 )) = 0 ]; }; then
    size=$(wc -c < "$log")
    size=${size//[!0-9]/}
    [ "${size:-0}" -gt "${max:-1048576}" ] && mv -f "$log" "$log.1"
  fi
  printf '%s\n' "$line" >> "$log"
}
