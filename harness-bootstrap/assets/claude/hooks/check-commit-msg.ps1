# check-commit-msg.ps1
# Event: PreToolUse   Matcher: Bash
# Enforces: .claude/rules/conventional-commits.md
# Validates the subject line of `git commit -m "..."` against .claude/rules/conventional-commits.md.
# Skips editor-flow commits (no -m), `--amend --no-edit`, and Merge/Revert subjects.
#
# CASE-SENSITIVITY TRAP: PowerShell -match / -notmatch are case-INSENSITIVE by default, which
# silently defeats every lowercase check below ("Feat: X" would pass). Use -cmatch / -cnotmatch
# for the subject checks. Do NOT "simplify" them back to -match.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (message on stderr, shown
# to Claude); exit 0 = allow.

# A blocking guard that cannot read its input refuses the call - it never waves it through
# (hooks/README.md, "Failure modes").

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.ps1).
if ([IO.File]::Exists("$PSScriptRoot/../state/hook-log.on") -and [IO.File]::Exists("$PSScriptRoot/lib/hook-log.ps1")) {
    . "$PSScriptRoot/lib/hook-log.ps1"; Invoke-HookLog $PSCommandPath
}

function Stop-Unreadable([string]$why) {
    [Console]::Error.WriteLine("BLOCKED by check-commit-msg: $why, and a blocking guard never fails open.")
    exit 2
}

try {
    $raw = [Console]::In.ReadToEnd()
    if (-not $raw -or -not $raw.Trim()) { Stop-Unreadable 'the hook payload was empty' }
} catch {
    Stop-Unreadable 'stdin could not be read'
}

# --- fast path: decide the common case without ConvertFrom-Json -------------------------------
# This hook starts on every shell call. ConvertFrom-Json loads a module, about a fifth of the run
# on Windows PowerShell 5.1, and most commands can never be blocked here - so that case is decided
# from the raw text first. Get-FastString returns one string field decoded EXACTLY, or $null: the
# key must occur once, and the value must be printable ASCII using no JSON escape but \" \\ \n \r
# \t (everything JSON.stringify writes for such text). A hook may only exit 0 on it, and only on a
# test that is a necessary condition of every block it raises; $null or an exception falls
# through to the full parse, which is unchanged. Copied verbatim - see "Latency" in
# hooks/README.md.
# Test-FastObject: true only when the WHOLE payload is one JSON object. Every fast-path allow
# requires it, so an array, a truncated payload or trailing junk that still holds a readable
# "command" field falls through to the full parse, which refuses it. Strings become \x01, numbers
# and literals \x02, then innermost containers reduce to \x03 until one is left. Over 64 KB the
# fast path is skipped.
function Test-FastObject([string]$raw) {
    if ($raw.Length -gt 65536) { return $false }
    if ($raw -cmatch '[\x01-\x03]') { return $false }
    $s = [regex]::Replace($raw, '"(?:[^"\\]|\\.)*"', [string][char]1)
    $s = [regex]::Replace($s, '\s', '')
    $s = [regex]::Replace($s, '-?[0-9][0-9.eE+-]*|true|false|null', [string][char]2)
    if (-not $s.StartsWith('{')) { return $false }
    $v = [string][char]3
    do {
        $prev = $s
        $s = $s.Replace('{}', $v).Replace('[]', $v)
        $s = [regex]::Replace($s, '\{\x01:[\x01-\x03](?:,\x01:[\x01-\x03])*\}', $v)
        $s = [regex]::Replace($s, '\[[\x01-\x03](?:,[\x01-\x03])*\]', $v)
    } while ($s -cne $prev)
    return ($s -ceq $v)
}

function Get-FastString([string]$raw, [string]$key) {
    if ([regex]::Matches($raw, '"' + $key + '"\s*:').Count -ne 1) { return $null }
    $m = [regex]::Match($raw, '"' + $key + '"\s*:\s*"((?:[^"\\]|\\.)*)"')
    if (-not $m.Success) { return $null }
    $s = $m.Groups[1].Value
    if ($s -cmatch '[^\x20-\x7E]') { return $null }
    $s = $s.Replace('\\', [string][char]1)
    if ($s -cmatch '\\([^"nrt]|$)') { return $null }
    $s = $s.Replace('\"', '"').Replace('\n', "`n").Replace('\r', "`r").Replace('\t', "`t")
    return $s.Replace([string][char]1, '\')
}

# The guard only acts on `git ... commit`.
try {
    $fc = Get-FastString $raw 'command'
    if ($null -ne $fc -and (Test-FastObject $raw) -and -not ($fc -match 'commit')) { exit 0 }
} catch { }

try {
    $payload = $raw | ConvertFrom-Json
} catch {
    Stop-Unreadable 'the hook payload could not be parsed as JSON (or ConvertFrom-Json is unavailable)'
}
# The text must open an object too: pwsh 7 enumerates a top-level array, so `[{...}]` would
# arrive here as its one element and pass for an object. Windows PowerShell 5.1 does not.
if ($payload -isnot [System.Management.Automation.PSCustomObject] -or -not $raw.TrimStart().StartsWith('{')) {
    Stop-Unreadable 'the hook payload is not a JSON object'
}

$cmd = $payload.tool_input.command
if (-not $cmd) { exit 0 }
# git GLOBAL options may sit between `git` and `commit` (`git -c k=v commit`, `git -C . commit`,
# `git --no-pager commit`, `git --git-dir=.git commit`). Same shape as the bash twin's GIT_PREFIX.
$gitVal = '(?:[^\s"'']*(?:"[^"]*"|''[^'']*''))+[^\s"'']*|\S+'
$gitOpt = "-[cC]\s+(?:$gitVal)|--(?:git-dir|work-tree|namespace|config-env)\s+(?:$gitVal)|--[a-z-]+=(?:$gitVal)|-\S+"
$gitPrefix = "(?:^|[^a-zA-Z0-9_.-])git(?:\s+(?:$gitOpt))*\s+"
if ($cmd -notmatch ($gitPrefix + 'commit\b')) { exit 0 }
if ($cmd -match '--amend' -and $cmd -match '--no-edit') { exit 0 }

# AI-attribution trailers, checked FIRST and against the RAW command.
# It must precede the -m extraction below, for parity with the bash twin: a non-greedy `(.*?)`
# against a multi-line message can capture only up to the first quote it finds, and any capture
# failure trips the `exit 0` editor-flow guard - so a check placed after it may never run at all.
# Matching $cmd sidesteps both. Case-INsensitive (-match, not -cmatch) on purpose: the trailer is
# machine-generated and its casing varies.
# The rule file forbids these trailers, but a rule is advisory; this is the layer that enforces.
if ($cmd -match '(?i)co-authored-by:[^"]*(claude|anthropic|copilot|cursor)|generated with[^"]*(claude|anthropic)') {
    [Console]::Error.WriteLine("BLOCKED: remove the AI-attribution trailer (Co-Authored-By / 'Generated with').")
    [Console]::Error.WriteLine("See .claude/rules/conventional-commits.md - this repository does not attribute commits to tools.")
    exit 2
}

$msg = $null
if ($cmd -match '(?s)-m\s+"(.*?)"') { $msg = $Matches[1] }
elseif ($cmd -match "(?s)-m\s+'(.*?)'") { $msg = $Matches[1] }
if (-not $msg) { exit 0 }   # editor flow / -F file: git's own hooks own that path

$subject = ($msg -split "(`r)?`n")[0].Trim()
if ($subject -match '^(Merge|Revert)\b') { exit 0 }

$types = '{{COMMIT_TYPES}}'
$pattern = "^($types)(\([a-z0-9-]+\))?(!)?: \S.*$"
$problems = @()

if ($subject -cnotmatch $pattern) { $problems += "subject must match '<type>(<scope>)?: <description>' with lowercase type in [$types]" }
if ($subject.Length -gt 72) { $problems += "subject is $($subject.Length) chars (max 72)" }
if ($subject -cmatch '\.\s*$') { $problems += "subject must not end with a period" }
if ($subject -cmatch '^[a-z]+(\([a-z0-9-]+\))?(!)?: [A-Z]') { $problems += "description starts uppercase - use lowercase" }


if ($problems.Count -gt 0) {
    [Console]::Error.WriteLine("BLOCKED: commit message violates .claude/rules/conventional-commits.md:")
    foreach ($p in $problems) { [Console]::Error.WriteLine(" - $p") }
    [Console]::Error.WriteLine("Subject was: '$subject'. Example: feat(core): add health endpoint")
    exit 2
}
exit 0
