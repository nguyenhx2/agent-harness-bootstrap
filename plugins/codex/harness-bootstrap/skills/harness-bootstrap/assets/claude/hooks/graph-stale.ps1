# graph-stale.ps1
# Event: PostToolUse   Matcher: Edit|Write
# Non-blocking graph maintenance, two tiers by edited path:
#   1. HARNESS edits (.claude/ agents, rules, commands, hooks, settings.json, disabled.json):
#      regenerate .claude/state/harness-graph.json IMMEDIATELY - the scan
#      is ~50 small files, cheap enough to rebuild as a side effect.
#   2. SOURCE edits, once a module-boundary map exists (docs/context/code-graph.md, or the
#      machine copy in .claude/state/): ask `code-graph.py --file` whether THIS file now imports
#      across a module line the map does not list, and pass its additionalContext through. Each
#      new edge is named once until the next /code-graph rebuild accepts it.
# The docs graph is no longer rebuilt here: it is a check run on demand (/docs-graph).
# Never blocks: always exit 0.
# OPT-IN (v1.24.0): ships parked in .claude/disabled/hooks/ with its registration saved in
# .claude/disabled.json, so a default install pays nothing per edit. /code-graph enables it
# (harness-toggle.py enable hook/graph-stale) once a module-boundary map exists.

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.ps1).
if ([IO.File]::Exists("$PSScriptRoot/../state/hook-log.on") -and [IO.File]::Exists("$PSScriptRoot/lib/hook-log.ps1")) {
    . "$PSScriptRoot/lib/hook-log.ps1"; Invoke-HookLog $PSCommandPath
}

$ErrorActionPreference = "SilentlyContinue"

try { $payload = [Console]::In.ReadToEnd() | ConvertFrom-Json } catch { exit 0 }
if (-not $payload) { exit 0 }

$path = $payload.tool_input.file_path
if (-not $path) { exit 0 }
$base = $payload.cwd
if (-not $base) { $base = "." }

# The interpreter: the one the scaffolder found running ({{PY}}) first, then python, python3 and
# the py launcher. Trying the scaffolded one first matters on Windows, where `python` can be the
# Microsoft Store alias, which is on PATH and starts no Python. -> {Exe, Pre (leading args)}, or
# $null. An object, not an array: PowerShell unrolls a one-element array returned from a function
# into its element, and indexing that string gave its first letter instead of the path.
function Resolve-Py {
    foreach ($cand in '{{PY}}', 'python', 'python3', 'py -3') {
        $parts = @($cand -split ' ')
        $c = Get-Command $parts[0] -CommandType Application -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if ($c) { return [pscustomobject]@{ Exe = $c.Source; Pre = @($parts | Select-Object -Skip 1) } }
    }
    return $null
}

function Invoke-Py {
    param([string[]]$PyArgs)
    $py = Resolve-Py
    if (-not $py) { return }
    $pre = @($py.Pre)
    & $py.Exe @pre @PyArgs *> $null
}

$norm = $path -replace '\\', '/'

# Tier 1: harness wiring changed - rebuild the harness graph now.
if ($norm -match '(^|/)\.claude/(agents|rules|commands)/.+\.md$' -or
    $norm -match '(^|/)\.claude/hooks/.+\.(sh|ps1)$' -or
    $norm -match '(^|/)\.claude/(settings|disabled)\.json$') {
    $scanner = Join-Path $base ".claude/scripts/harness-graph.py"
    if (Test-Path $scanner) {
        Invoke-Py @($scanner, '--target', $base, '--quiet')
    }
    exit 0
}

# Tier 2: a source file changed - did it add a cross-module edge the boundary map lacks?
$srcExts = @('.py', '.js', '.jsx', '.ts', '.tsx', '.mjs', '.cjs', '.go', '.java', '.cs', '.rb', '.php', '.rs')
$ext = [System.IO.Path]::GetExtension($norm)
if ($srcExts -notcontains $ext) { exit 0 }

$helper = Join-Path $base ".claude/scripts/code-graph.py"
if (-not (Test-Path $helper)) { exit 0 }
if (-not ((Test-Path (Join-Path $base "docs/context/code-graph.md")) -or
          (Test-Path (Join-Path $base ".claude/state/code-graph.json")))) { exit 0 }

# The helper prints the PostToolUse JSON itself, or nothing. Unlike Invoke-Py above, its stdout
# is the hook's output, so it is passed through rather than discarded.
$py = Resolve-Py
if (-not $py) { exit 0 }
$pre = @($py.Pre)
$out = & $py.Exe @pre $helper --target $base --file $path --hook 2>$null
if ($out) { Write-Output ($out -join "`n") }
exit 0
