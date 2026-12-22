#!/usr/bin/env bash
# launcher.bash
# Ships only with flag mixed_os: a team whose members work on more than one OS.
#
# One settings.json is committed and shared, so it cannot name `bash x.sh` for some members and
# `powershell -File x.ps1` for others. Every hook is registered as
#     bash "${CLAUDE_PROJECT_DIR:-.}/.claude/hooks/launcher.bash" .claude/hooks/<name>.sh
# The second path names the hook; the file that runs is the one beside this launcher, so the current
# directory never matters (Claude Code runs a hook wherever the session has moved to). At run time
# this file picks the flavor at run time: under Git Bash on Windows (where Claude Code runs
# hook commands) it runs the .ps1 twin with Windows PowerShell; everywhere else, WSL included, it
# runs the .sh file with the bash that is running this one. stdin, stdout, stderr and the exit
# code pass straight through (exec), so a hook's verdict is the launcher's verdict.
#
# Its own failures - a malformed argument, a hook file that is missing, no PowerShell on Windows -
# exit 1 with the reason on stderr. The blocking guards are registered with "onFailure": "block",
# which turns that exit into a blocked call: a guard the launcher cannot start never fails open.
# An advisory hook reports the error and the call goes on, as it would for the hook itself.
#
# Its name ends in .bash, not .sh, on purpose: every scanner (harness-check, harness-view,
# harness-view) names a registration after the first `hooks/<name>.sh` in its command, and that
# must be the hook, not this file. It sits in .claude/hooks/ so protect-harness guards it like
# the hooks it starts. Bash 3.2 compatible (macOS /bin/bash): no ${x,,}, no mapfile, no arrays.

hook=${1-}
case $hook in
  .claude/hooks/*.sh) ;;
  *)
    echo "hook launcher: expected .claude/hooks/<name>.sh as the argument, got '$hook'. Fix the registration in .claude/settings.json." >&2
    exit 1 ;;
esac
name=${hook#.claude/hooks/}
name=${name%.sh}
case $name in
  ''|*[!A-Za-z0-9_-]*)
    echo "hook launcher: '$hook' is not a hook name (letters, digits, - and _ only)." >&2
    exit 1 ;;
esac

# The folder this launcher is in: absolute when it was registered from the project root.
case $0 in
  */*|*\\*) dir=${0%[/\\]*} ;;
  *) dir=. ;;
esac

case ${OSTYPE-} in
  msys*|cygwin*|win32*)
    ps1="$dir/$name.ps1"
    if [ ! -f "$ps1" ]; then
      echo "hook launcher: $ps1 is missing, so the $name hook cannot run on Windows. Restore it (re-run the scaffolder), or switch the hook off on purpose with /harness-toggle." >&2
      exit 1
    fi
    if ! command -v powershell >/dev/null 2>&1; then
      echo "hook launcher: Windows PowerShell (powershell.exe) is not on PATH, so the $name hook cannot run." >&2
      exit 1
    fi
    exec powershell -NoProfile -ExecutionPolicy Bypass -File "$ps1" ;;
  *)
    sh="$dir/$name.sh"
    if [ ! -f "$sh" ]; then
      echo "hook launcher: $sh is missing, so the $name hook cannot run. Restore it (re-run the scaffolder), or switch the hook off on purpose with /harness-toggle." >&2
      exit 1
    fi
    exec "${BASH:-bash}" "$sh" ;;
esac
