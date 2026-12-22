# graph-stale.ps1
# Event: PostToolUse   Matcher: Edit|Write
# Non-blocking module-map maintenance on SOURCE edits, once a module-boundary map exists
# (docs/context/code-graph.md, or the machine copy in .claude/state/): ask `code-graph.py --file`
# whether THIS file now imports across a module line the map does not list, and pass its
# additionalContext through. Each new edge is named once until the next /code-graph rebuild
# accepts it.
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
$base = [string]$payload.cwd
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

$norm = $path -replace '\\', '/'

# A source file changed - did it add a cross-module edge the boundary map lacks?
$srcExts = @('.py', '.js', '.jsx', '.ts', '.tsx', '.mjs', '.cjs', '.go', '.java', '.cs', '.rb', '.php', '.rs')
$ext = [System.IO.Path]::GetExtension($norm)
if ($srcExts -notcontains $ext) { exit 0 }

# The harness root: the nearest directory, from the payload's cwd upward, that holds this hook, else
# the tree this file is in. A session that has moved into a subfolder is still in this harness.
$root = $base
while ($root -and -not [IO.File]::Exists([IO.Path]::Combine($root, '.claude/hooks/graph-stale.ps1'))) {
    $root = [IO.Path]::GetDirectoryName($root)
}
if (-not $root) { $root = [IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName($PSScriptRoot)) }
$base = $root
$helper = Join-Path $base ".claude/scripts/code-graph.py"
if (-not (Test-Path $helper)) { exit 0 }
if (-not ((Test-Path (Join-Path $base "docs/context/code-graph.md")) -or
          (Test-Path (Join-Path $base ".claude/state/code-graph.json")))) { exit 0 }

# The helper prints the PostToolUse JSON itself, or nothing: its stdout is the hook's output.
$py = Resolve-Py
if (-not $py) { exit 0 }
$pre = @($py.Pre)
$out = & $py.Exe @pre $helper --target $base --file $path --hook 2>$null
if ($out) { Write-Output ($out -join "`n") }
exit 0
