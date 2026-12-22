# guard-large-file.ps1
# Event: PreToolUse   Matcher: Bash|PowerShell
# Flag: hooks_strict
# Enforces: .claude/rules/code-quality.md (repository hygiene)
# BLOCKS (exit 2) a `git add` or `git commit` that would put into history a file over 5 MB
# ($LimitKB) or a binary artifact by extension ($BinExt), unless Git LFS tracks the path.
# `git add` is checked with `git add --dry-run <same args>`; `git commit` checks what is staged,
# plus the tracked changes `-a` would stage.
#
# WHY BLOCK, NOT WARN: see guard-large-file.sh - a blob in history is permanent, and a local
# database or model dump is how real data leaks into a repository.
#
# PARITY CONTRACT: guard-large-file.sh and guard-large-file.ps1 must stay behaviorally
# EQUIVALENT - same limit, same extension list, same LFS exemption.
#
# Contract: reads the PreToolUse JSON payload on stdin. exit 2 = BLOCK (reason on stderr, shown
# to Claude); exit 0 = allow. Fails CLOSED on an unreadable payload
# (hooks/README.md, "Failure modes"); allows when git is missing, since nothing can be committed.

# Activity log: off unless .claude/state/hook-log.on exists (lib/hook-log.ps1).
if ([IO.File]::Exists("$PSScriptRoot/../state/hook-log.on") -and [IO.File]::Exists("$PSScriptRoot/lib/hook-log.ps1")) {
    . "$PSScriptRoot/lib/hook-log.ps1"; Invoke-HookLog $PSCommandPath
}

$LimitKB = 5120
$BinExt = @('zip', 'tar', 'gz', 'tgz', 'bz2', 'xz', '7z', 'rar', 'jar', 'war', 'exe', 'dll', 'so', 'dylib',
    'bin', 'iso', 'dmg', 'msi', 'mp4', 'mov', 'avi', 'mkv', 'mp3', 'wav', 'flac', 'psd', 'sqlite', 'sqlite3',
    'db', 'mdb', 'parquet', 'pkl', 'pickle', 'pt', 'pth', 'onnx', 'h5', 'ckpt', 'safetensors')

# A blocking guard that cannot read its input refuses the call - it never waves it through
# (hooks/README.md, "Failure modes").
function Stop-Unreadable([string]$why) {
    [Console]::Error.WriteLine("BLOCKED by guard-large-file: $why, and a blocking guard never fails open.")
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

# The guard only acts on `git ... add` and `git ... commit`.
try {
    $fc = Get-FastString $raw 'command'
    if ($null -ne $fc -and (Test-FastObject $raw) -and -not ($fc -match 'add|commit')) { exit 0 }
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

function Unquote([string]$t) {
    if ($t.StartsWith('"')) { $t = $t.Substring(1) }
    if ($t.EndsWith('"')) { $t = $t.Substring(0, $t.Length - 1) }
    if ($t.StartsWith("'")) { $t = $t.Substring(1) }
    if ($t.EndsWith("'")) { $t = $t.Substring(0, $t.Length - 1) }
    return $t
}

function Join-Dir([string]$base, [string]$d) {
    $d = $d -replace '\\', '/'
    if ($d -cmatch '^(/|[A-Za-z]:/)') { return $d }
    return "$base/$d"
}

function Test-Paths([string]$root, [string[]]$paths) {
    foreach ($f in $paths) {
        if (-not $f) { continue }
        $full = "$root/$f"
        if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { continue }
        $attr = & git -C $root check-attr filter -- $f 2>$null
        if ("$attr" -cmatch ': filter: lfs$') { continue }
        $dot = $f.LastIndexOf('.')
        if ($dot -ge 0) {
            $ext = $f.Substring($dot + 1).ToLower()
            if ($BinExt -ccontains $ext) {
                [Console]::Error.WriteLine("BLOCKED by guard-large-file: '$f' is a binary artifact (.$ext). Committed, it stays in every clone forever - and a local database or model dump is the usual way real data leaks into a repo. Add it to .gitignore, track it with Git LFS (git lfs track '*.$ext'), or keep it in an artifact store.")
                exit 2
            }
        }
        $kb = [math]::Floor((Get-Item -LiteralPath $full).Length / 1024)
        if ($kb -gt $LimitKB) {
            [Console]::Error.WriteLine("BLOCKED by guard-large-file: '$f' is $kb KB, over the $LimitKB KB limit. Large blobs stay in history forever. Track it with Git LFS, generate it at build time, or keep it out of the repo.")
            exit 2
        }
    }
}

$cmd = [string]$payload.tool_input.command
if (-not $cmd) { exit 0 }
if ($cmd -cnotmatch '(^|[^a-zA-Z0-9_-])git([^a-zA-Z0-9_-]|$)') { exit 0 }
if (-not (Get-Command git -ErrorAction SilentlyContinue)) { exit 0 }
$workdir = if ($payload.cwd) { ([string]$payload.cwd) -replace '\\', '/' } else { (Get-Location).Path -replace '\\', '/' }

foreach ($seg in ($cmd -split '&&|\|\||;|\||\r?\n')) {
    $toks = @($seg.Trim() -split '\s+' | Where-Object { $_ -ne '' })
    $n = $toks.Count
    if ($n -eq 0) { continue }
    if ($toks[0] -ceq 'cd' -and $n -ge 2) { $workdir = Join-Dir $workdir (Unquote $toks[1]); continue }
    for ($i = 0; $i -lt $n; $i++) {
        $tok = Unquote $toks[$i]
        if (-not ($tok -ceq 'git' -or $tok -clike '*/git')) { continue }
        $gdir = $workdir; $sub = ''; $k = $i + 1
        while ($k -lt $n) {
            $a = Unquote $toks[$k]
            if ($a -ceq '-C') { $k++; if ($k -lt $n) { $gdir = Join-Dir $gdir (Unquote $toks[$k]) } }
            elseif (@('-c', '--git-dir', '--work-tree', '--namespace', '--config-env') -ccontains $a) { $k++ }
            elseif ($a.StartsWith('-')) { }
            else { $sub = $a; break }
            $k++
        }
        $root = & git -C $gdir rev-parse --show-toplevel 2>$null
        if ($LASTEXITCODE -ne 0 -or -not $root) { break }
        $root = ([string]$root).Trim()
        $argv = @()
        for ($j = $k + 1; $j -lt $n; $j++) {
            $a = Unquote $toks[$j]
            if ($a.Contains('>') -or $a.Contains('<')) { break }
            $argv += $a
        }
        if ($sub -ceq 'add') {
            $out = & git -C $gdir add --dry-run @argv 2>$null
            $paths = @()
            foreach ($line in @($out)) {
                $m = [regex]::Match([string]$line, "^add '(.*)'$")
                if ($m.Success) { $paths += $m.Groups[1].Value }
            }
            Test-Paths $root $paths
        } elseif ($sub -ceq 'commit') {
            Test-Paths $root @(& git -C $gdir diff --cached --name-only 2>$null)
            $all = $false; $skip = $false
            foreach ($a in $argv) {
                if ($skip) { $skip = $false; continue }
                if ($a -ceq '--all') { $all = $true }
                elseif (@('-m', '-F', '-C', '-c', '--author', '--date', '--file') -ccontains $a) { $skip = $true }
                elseif ($a.StartsWith('--')) { }
                elseif ($a.StartsWith('-')) {
                    if ($a -cmatch 'a') { $all = $true }
                    if ($a -cmatch '[mFCc]$') { $skip = $true }
                }
            }
            if ($all) { Test-Paths $root @(& git -C $gdir diff --name-only 2>$null) }
        }
        break
    }
}
exit 0
