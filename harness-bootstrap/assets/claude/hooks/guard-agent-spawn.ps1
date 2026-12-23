# guard-agent-spawn.ps1
# Event: PreToolUse   Matcher: Agent|Task
# Enforces: .claude/rules/agent-guardrails.md
# The spawn boundary of the harness. Blocks two escapes:
#   1. Spawning an agent type that is not a roster seat (no .claude/agents/<type>.md) and not on
#      the explicit allowlist. An agent the roster does not define runs with no scope, no model
#      budget, and no maxTurns - it is outside the harness by construction.
#   2. Overriding a roster seat's model at spawn time. The roster is where cost and capability are
#      decided; change the roster file, not the spawn.
#
# And, through .claude/scripts/verify-plan.py --dispatch-check (see guard-agent-spawn.sh), the
# content-keyed checks: no re-run on content that passed, at most two dispatches of a seat on one
# content with no result, two review rounds, no identical brief, and a per-task budget. The human
# overrides are documented in .claude/hooks/README.md, never in a block message.
#
# Read-only built-in types may be permitted in .claude/hooks/spawn-allowlist (one name per line,
# '#' comments). The shipped default allows Explore and Plan - both read-only - and fork, which
# is the session itself (its tools, model and hooks), and nothing else.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (message on stderr, shown
# to Claude); exit 0 = allow.

# Unlike every other hook, this one does NOT fail open on an unreadable payload. A spawn whose
# payload cannot be parsed cannot be shown to name a roster seat, and letting an unverifiable
# dispatch through is exactly what this hook exists to prevent. The .sh flavor reaches the same
# outcome by extracting an empty subagent_type and blocking on it; this branch makes the two
# flavors behaviorally identical, which the eval pins in both flavors.
# UTF-8 with NO byte-order mark, both ways, before anything is read or piped. Windows PowerShell
# 5.1 - the `powershell` the generated settings call - otherwise prepends EF BB BF to what it pipes
# into a native process, and verify-plan.py's JSON parse failed on it: the ledger check silently
# allowed every dispatch and recorded none. [Console]::InputEncoding is the setting that removes
# the BOM on 5.1 ($OutputEncoding alone does not); both are set, and reading stdin after them
# also decodes a non-ASCII prompt correctly whatever the console code page is.

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.ps1).
if ([IO.File]::Exists("$PSScriptRoot/../state/hook-log.on") -and [IO.File]::Exists("$PSScriptRoot/lib/hook-log.ps1")) {
    . "$PSScriptRoot/lib/hook-log.ps1"; Invoke-HookLog $PSCommandPath
}

$noBom = New-Object System.Text.UTF8Encoding $false
try { [Console]::InputEncoding = $noBom } catch { }
$OutputEncoding = $noBom

# A blocking guard that cannot read its input refuses the call - it never waves it through
# (hooks/README.md, "Failure modes"). An unreadable spawn cannot be shown to name a roster seat.
function Stop-Unreadable([string]$why) {
    [Console]::Error.WriteLine("BLOCKED by guard-agent-spawn: $why, so this spawn cannot be shown to name a roster seat, and a blocking guard never fails open. Re-issue the dispatch naming a subagent_type from .claude/agents/.")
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

$baseCwd = if ($payload.cwd) { [string]$payload.cwd } else { (Get-Location).Path }
# The harness root is the nearest directory, from the payload's cwd upward, that holds
# .claude/hooks/guard-agent-spawn.ps1 (a home directory's own .claude/ must not pass for a harness
# root): a session that has cd'd into a subdirectory is still inside this harness, and stopping at
# the cwd itself let every spawn from a subdirectory through unchecked.
$root = $baseCwd
while ($root -and -not (Test-Path -LiteralPath (Join-Path $root '.claude/hooks/guard-agent-spawn.ps1') -PathType Leaf)) {
    $up = [System.IO.Path]::GetDirectoryName($root)
    $root = if ($up -and $up -ne $root) { $up } else { $null }
}
# The cwd is outside the project (a session that moved to another folder): this file's own tree.
if (-not $root) { $root = [IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName($PSScriptRoot)) }
# No harness in this repo: nothing to guard against, do not break other projects.
if (-not $root -or -not (Test-Path -LiteralPath (Join-Path $root '.claude/agents') -PathType Container)) { exit 0 }
$baseCwd = $root
$agentsDir = Join-Path $baseCwd '.claude/agents'
$allowlist = Join-Path $baseCwd '.claude/hooks/spawn-allowlist'


$stype = $payload.tool_input.subagent_type

# --- 1. roster membership -------------------------------------------------
if (-not $stype) {
    [Console]::Error.WriteLine("BLOCKED: this spawn names no subagent_type, so it would run a generic agent outside the harness (no scope, no model budget, no maxTurns). Dispatch a roster seat from .claude/agents/ instead, or add the type to .claude/hooks/spawn-allowlist if the team decides it is safe.")
    exit 2
}

# One identifier, nothing a path or a glob can be built from: `../commands/x` would otherwise find
# .claude/commands/x.md and pass for a seat, and Test-Path without -LiteralPath reads `[` and `*`
# as wildcards. A seat file is looked up only for a seat-shaped name (lowercase, digits, hyphens -
# what the roster uses); the allowlist also carries built-in types (`Explore`, `Plan`) and plugin
# agents (`plugin:agent`), matched exactly, case included - the same answer the .sh flavour gives.
if ($stype -isnot [string] -or $stype -cnotmatch '^[A-Za-z0-9][A-Za-z0-9_-]*(:[A-Za-z0-9][A-Za-z0-9_-]*)?$') {
    [Console]::Error.WriteLine("BLOCKED: subagent_type '$stype' is not a single agent name (letters, digits, - and _, optionally plugin:name). A roster seat is named by its file in .claude/agents/, never by a path.")
    exit 2
}
$seatFile = Join-Path $agentsDir "$stype.md"
$isSeat = ($stype -cmatch '^[a-z0-9][a-z0-9-]*$') -and (Test-Path -LiteralPath $seatFile -PathType Leaf)
$allowed = $isSeat
if (-not $allowed -and (Test-Path -LiteralPath $allowlist -PathType Leaf)) {
    foreach ($line in Get-Content -LiteralPath $allowlist) {
        $name = ($line -replace '#.*$', '').Trim()
        if ($name -and $name -ceq $stype) { $allowed = $true; break }
    }
}
if (-not $allowed) {
    [Console]::Error.WriteLine("BLOCKED: '$stype' is not a roster seat (.claude/agents/$stype.md does not exist) and is not in .claude/hooks/spawn-allowlist. Agents outside the roster run with no scope, no cost budget, and no turn cap. Use a roster seat, or ask the user to extend the roster or the allowlist.")
    exit 2
}

# --- 2. model pinning (roster seats only) ---------------------------------
$override = $payload.tool_input.model
if ($override -and $isSeat) {
    $pinned = $null
    $inFm = $false
    foreach ($line in Get-Content -LiteralPath $seatFile) {
        if ($line -match '^---\s*$') { if ($inFm) { break } else { $inFm = $true; continue } }
        if ($inFm -and $line -match '^model:\s*(\S+)') { $pinned = $Matches[1]; break }
    }
    if ($pinned -and $override -ne $pinned) {
        [Console]::Error.WriteLine("BLOCKED: spawn overrides '$stype' from its roster model '$pinned' to '$override'. The roster is where cost and capability are decided (.claude/rules/model-tiers.md). Edit .claude/agents/$stype.md if the seat's model should change.")
        exit 2
    }
}

# --- ledger, rounds and budget (roster seats only) -------------------------
# Runs last, on every allow path, so a refused dispatch is never recorded as run. No interpreter
# or no script: allow - the other checks still hold. A payload verify-plan.py cannot read is a
# BLOCK (exit 2), never an allow: an unparsed dispatch is one nobody verified.
function Invoke-LedgerCheck {
    $vp = Join-Path $baseCwd '.claude/scripts/verify-plan.py'
    if (-not ($isSeat -and (Test-Path -LiteralPath $vp))) { return }
    # The scaffolded interpreter ({{PY}}) first: on Windows `python` can be the Store alias,
    # which is on PATH and starts no Python. Then python, python3 and the py launcher.
    $py = $null; $pre = @()
    foreach ($cand in '{{PY}}', 'python', 'python3', 'py -3') {
        $parts = @($cand -split ' ')
        $c = Get-Command $parts[0] -CommandType Application -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if ($c) { $py = $c.Source; $pre = @($parts | Select-Object -Skip 1); break }
    }
    if (-not $py) { return }
    $raw | & $py @pre $vp --target $baseCwd --dispatch-check
    if ($LASTEXITCODE -eq 2) { exit 2 }
}

# --- 3. task linkage for write-capable seats ------------------------------
# A dispatch to a seat that can Edit or Write must name a registered task, or the work is an
# orphan the board cannot see. Read-only seats may be dispatched freely. The orchestrator is exempt:
# it is the seat that registers tasks (see guard-agent-spawn.sh). -cne keeps the comparison
# case-sensitive, as in the .sh flavor.
if ($isSeat -and ($stype -cne 'orchestrator')) {
    $toolsLine = $null
    $inFm2 = $false
    foreach ($line in Get-Content -LiteralPath $seatFile) {
        if ($line -match '^---\s*$') { if ($inFm2) { break } else { $inFm2 = $true; continue } }
        if ($inFm2 -and $line -match '^tools:\s*(.+)$') { $toolsLine = $Matches[1]; break }
    }
    if ($toolsLine -and $toolsLine -match '(^|[,\s])(Edit|Write)(,|\s|$)') {
        # A seat the user named for Direct or Standard work has no task file by design (AGENTS.md).
        # A dispatch that says "TIER: direct" or "TIER: standard" and names no task passes;
        # see guard-agent-spawn.sh for why the marker is a visible claim rather than a hole.
        $prompt = [string]$payload.tool_input.prompt
        if ($prompt -notmatch 'TASK-\d{1,5}' -and $prompt -match '(?i)(^|[^A-Za-z])TIER:\s*(direct|standard)([^A-Za-z]|$)') { Invoke-LedgerCheck; exit 0 }
        $activeDir = Join-Path $baseCwd 'docs/tasks/active'
        # Parity with the .sh flavor: a missing board is a refusal, not a skip. The old
        # Test-Path gate made this arm inert on every fresh bootstrap, because the scaffolder
        # never created the directory.
        if (-not (Test-Path $activeDir)) {
            [Console]::Error.WriteLine("BLOCKED: '$stype' can write, but docs/tasks/active/ does not exist, so no task can be registered. Create the task board (harness-bootstrap ships it; /harness-update restores it), register the task, then dispatch.")
            exit 2
        }
        if ($true) {
            $taskId = $null
            # One letter right after the number is of the id: TASK-048b is not TASK-048 (as in task.py).
            if ($prompt -match 'TASK-\d+((?-i:[a-z])(?![0-9A-Za-z]))?') { $taskId = $Matches[0] }
            if (-not $taskId) {
                [Console]::Error.WriteLine("BLOCKED: '$stype' can write, but this dispatch names no TASK-NNN and no tier. The main session does the work at every tier (AGENTS.md): make the change in this session. Dispatch a writing seat only when the user named it - say which tier the change is, 'TIER: direct' or 'TIER: standard', in the prompt - or for a task registered with /new-task, with its TASK-NNN in the prompt.")
                exit 2
            }
            if (-not (Get-ChildItem -Path $activeDir -Filter "*$taskId*" -ErrorAction SilentlyContinue | Where-Object { $_.Name -match "$taskId(?![0-9A-Za-z])" })) {
                [Console]::Error.WriteLine("BLOCKED: this dispatch names $taskId but docs/tasks/active/ holds no such task file. A Planned or Active task lives in active/ (task-tracking.md). Register it first, then dispatch.")
                exit 2
            }
        }
    }
}

Invoke-LedgerCheck
exit 0
