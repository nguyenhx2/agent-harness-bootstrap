# protect-adr.ps1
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

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.ps1).
if ([IO.File]::Exists("$PSScriptRoot/../state/hook-log.on") -and [IO.File]::Exists("$PSScriptRoot/lib/hook-log.ps1")) {
    . "$PSScriptRoot/lib/hook-log.ps1"; Invoke-HookLog $PSCommandPath
}

$ErrorActionPreference = 'Stop'

# A blocking guard that cannot read its input refuses the call - it never waves it through
# (hooks/README.md, "Failure modes").
function Stop-Unreadable([string]$why) {
    [Console]::Error.WriteLine("BLOCKED by protect-adr: $why, and a blocking guard never fails open.")
    exit 2
}

try {
    $raw = [Console]::In.ReadToEnd()
    if (-not $raw -or -not $raw.Trim()) { Stop-Unreadable 'the hook payload was empty' }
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

# An edit names one path. A Codex patch names every file it touches, inside its text.
$cmd = [string]$payload.tool_input.command
if ($payload.tool_name -eq 'apply_patch' -or $cmd.Contains('*** Begin Patch')) {
    $paths = @(Get-PatchPaths $cmd)
} else {
    $paths = @($payload.tool_input.file_path)
}

# Resolve against the payload's cwd so a relative file_path is checked against the right file.
$base = if ($payload.cwd) { $payload.cwd } else { (Get-Location).Path }
foreach ($path in $paths) {
    if (-not $path) { continue }
    try {
        $abs = if ([System.IO.Path]::IsPathRooted($path)) { $path } else { Join-Path $base $path }
        $abs = [System.IO.Path]::GetFullPath($abs)
    } catch {
        $abs = $path
    }

    $norm = $abs -replace '\\', '/'
    if ($norm -notmatch 'docs/architecture/decisions/ADR-\d+[^/]*\.md$') { continue }

    if (Test-Path -LiteralPath $abs) {
        $head = Get-Content -LiteralPath $abs -TotalCount 10 -ErrorAction SilentlyContinue
        if ($head -match '^status:\s*Accepted') {
            [Console]::Error.WriteLine("BLOCKED: this ADR has status Accepted and is immutable. Create a new ADR with /new-adr and mark the old one 'Superseded by ADR-NNN' (only the status line may change).")
            exit 2
        }
    }
}
exit 0
