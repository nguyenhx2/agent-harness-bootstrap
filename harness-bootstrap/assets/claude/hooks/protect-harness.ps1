# protect-harness.ps1
# Event: PreToolUse   Matcher: Edit|Write|MultiEdit|NotebookEdit|Bash|PowerShell
# Flag: none - ships with every harness
# Enforces: .claude/rules/agent-guardrails.md
# Guards the files that enforce the harness itself: .claude/settings.json,
# .claude/settings.local.json, anything under .claude/hooks/, and hooks.json and hooks/ under .codex/,
# .cursor/ and .agents/. An Edit or Write there asks the user; a shell command that writes there, or
# a Codex patch, is blocked. See protect-harness.sh for why.
#
# PARITY CONTRACT: protect-harness.sh and protect-harness.ps1 must stay behaviorally EQUIVALENT.
#
# Contract: reads the PreToolUse JSON payload on stdin. Ask = a JSON decision on stdout and exit
# 0; block = exit 2 with the reason on stderr; allow = exit 0 with no output.

# A blocking guard that cannot read its input refuses the call - it never waves it through
# (hooks/README.md, "Failure modes").

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.ps1).
if ([IO.File]::Exists("$PSScriptRoot/../state/hook-log.on") -and [IO.File]::Exists("$PSScriptRoot/lib/hook-log.ps1")) {
    . "$PSScriptRoot/lib/hook-log.ps1"; Invoke-HookLog $PSCommandPath
}

function Stop-Unreadable([string]$why) {
    [Console]::Error.WriteLine("BLOCKED by protect-harness: $why, and a blocking guard never fails open.")
    exit 2
}

try {
    $raw = [Console]::In.ReadToEnd()
    if (-not $raw -or -not $raw.Trim()) { Stop-Unreadable 'the hook payload was empty' }
} catch {
    Stop-Unreadable 'stdin could not be read'
}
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

# Every ask or block below needs one of these names in the payload, in either slash, or a patch,
# whose paths are relative to cwd.
$named = '\.claude(/|\\\\)(settings|hooks)|\.(codex|cursor|agents)(/|\\\\)hooks|\*\*\* Begin Patch|"apply_patch"'
if ((Test-FastObject $raw) -and -not ($raw -match $named)) { exit 0 }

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

# Get-PatchPaths: every path a Codex patch names. See patch_paths in the .sh twin.
function Get-PatchPaths([string]$text) {
    foreach ($line in $text -split "`n") {
        if ($line -match '^[^+*-]*\*\*\* (Add File|Delete File|Update File|Move to): (.+)$') { $Matches[2].Trim() }
    }
}

function Ask([string]$why) {
    $script:HookLogDecision = 'ask'; $script:HookLogReason = 'harness-edit'
    $o = @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; permissionDecision = 'ask'; permissionDecisionReason = $why } }
    [Console]::Out.WriteLine(($o | ConvertTo-Json -Compress -Depth 4))
    exit 0
}

$protectedRe = '(^|/)(\.claude/(settings(\.local)?\.json$|hooks/)|\.(codex|cursor|agents)/hooks(\.json$|/))'
$path = [string]$payload.tool_input.file_path
if (-not $path) { $path = [string]$payload.tool_input.notebook_path }
if ($path) {
    $norm = $path -replace '\\', '/'
    if ($norm -match $protectedRe) {
        Ask "protect-harness: $norm enforces the harness. An agent edit here can switch a guard off, so a person decides. To disable a control on purpose, use /harness-toggle instead; a file port.py wrote is refreshed by running port.py."
    }
}

$cmd = [string]$payload.tool_input.command
$namedRe = '\.claude/(settings(\.local)?\.json|hooks/)|\.(codex|cursor|agents)/hooks(\.json|/)'
if ($cmd) {
    if ($payload.tool_name -eq 'apply_patch' -or $cmd.Contains('*** Begin Patch')) {
        foreach ($p in @(Get-PatchPaths $cmd)) {
            $p = $p -replace '\\', '/'
            if ($p -notmatch '^(/|[a-z]:/)') { $p = (([string]$payload.cwd) -replace '\\', '/') + '/' + $p }
            if ($p -match $namedRe) {
                [Console]::Error.WriteLine("BLOCKED by protect-harness: this patch changes $p, which enforces the harness. Ask the user to make that change.")
                exit 2
            }
        }
        # The rest of a patch is file content, not a command.
        if ($payload.tool_name -eq 'apply_patch') { exit 0 }
    }
    $c = $cmd -replace '\\', '/'
    if ($c -match $namedRe) {
        # The interpreter in any form the scaffolder renders it as: python, python3, python3.N, or the Windows
        # py launcher with its version switch. A bare `py` would match a .py file name.
        $writeRe = '(>|(^|[^a-zA-Z0-9_-])(sed\s+-i|tee|cp|mv|rm|truncate|chmod|ln|install|dd|perl|python(3(\.\d+)?)?|py\s+-3(\.\d+)?|node|ruby|Set-Content|Add-Content|Out-File|Remove-Item|Move-Item|Copy-Item|New-Item|ri|del|move|copy)([^a-zA-Z0-9_-]|$))'
        if ($c -match $writeRe) {
            [Console]::Error.WriteLine('BLOCKED by protect-harness: this command writes to a file that enforces the harness (.claude/settings, or hooks under .claude, .codex, .cursor or .agents). Change it with the Edit tool, which asks the user, or switch a control off on purpose with /harness-toggle.')
            exit 2
        }
    }
}
exit 0
