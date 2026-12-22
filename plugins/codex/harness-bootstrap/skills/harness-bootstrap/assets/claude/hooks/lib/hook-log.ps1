# lib/hook-log.ps1 - the activity log every .ps1 hook shares. Dot-sourced, never run or registered.
#
# Each hook carries three lines near its top:
#     if ([IO.File]::Exists("$PSScriptRoot/../state/hook-log.on") -and [IO.File]::Exists("$PSScriptRoot/lib/hook-log.ps1")) {
#         . "$PSScriptRoot/lib/hook-log.ps1"; Invoke-HookLog $PSCommandPath
#     }
# With .claude/state/hook-log.on absent (the default) that is one file test: this file is not
# even parsed (parsing it costs Windows PowerShell about 20 ms), no module loads, nothing is
# written. With it present, Invoke-HookLog runs the hook itself (dot-sourced, so the hook's own
# variables stay readable), then appends one line to .claude/state/hook-log.jsonl and exits with
# the hook's code. The record and every rule are those of lib/hook-log.sh (same fields, same
# values, same order), so harness-view reads both flavors alike; "ms" is always present here.
# A hook that asks or warns says so before it exits 0, in script scope because the place it
# decides may be inside a function: $script:HookLogDecision = 'warn'; $script:HookLogReason = 'x'.
#
# Only .NET is called, never a cmdlet: Microsoft.PowerShell.Utility (Get-Date, ConvertTo-Json)
# would cost a module load, and the eval's fast-path suite fails a hook that loads it. On Windows
# the file is opened with append-only rights (FILE_APPEND_DATA), so each line lands at the end in
# one write even with hooks running in parallel. Every error here is swallowed and the hook's
# exit code is kept: logging can never change a decision.

function Invoke-HookLog([string]$HookLogPath) {
    if ($script:HookLogInside) { return }
    $hlState = [IO.Path]::Combine([IO.Path]::GetDirectoryName($HookLogPath), '..', 'state')
    if (-not [IO.File]::Exists([IO.Path]::Combine($hlState, 'hook-log.on'))) { return }
    $script:HookLogInside = $true
    $script:HookLogDecision = $null
    $script:HookLogReason = $null
    $hlClock = [Diagnostics.Stopwatch]::StartNew()
    $global:LASTEXITCODE = 0
    . $HookLogPath
    $hlCode = $global:LASTEXITCODE
    $hlClock.Stop()
    try {
        $hlDecision = if ($hlCode -eq 0) { 'allow' } elseif ($hlCode -eq 2) { 'block' } else { 'error' }
        if ($hlCode -eq 0 -and ($script:HookLogDecision -ceq 'ask' -or $script:HookLogDecision -ceq 'warn')) {
            $hlDecision = $script:HookLogDecision
        }
        $hlReason = "exit-$hlCode"
        if ([string]$script:HookLogReason -cmatch '^[a-z0-9-]{1,40}$') { $hlReason = [string]$script:HookLogReason }
        $hlText = if ($raw -is [string]) { $raw } elseif ($payload -is [string]) { $payload } else { '' }
        $hlEvent = 'unknown'
        $hlMatch = [regex]::Match($hlText, '"hook_event_name"[ \t\r\n]*:[ \t\r\n]*"([A-Za-z]{1,40})"')
        if ($hlMatch.Success) {
            $hlEvent = $hlMatch.Groups[1].Value
        } elseif ($null -ne $payload -and $payload -isnot [string] -and [string]$payload.hook_event_name -cmatch '^[A-Za-z]{1,40}$') {
            $hlEvent = [string]$payload.hook_event_name
        }
        $hlName = [IO.Path]::GetFileNameWithoutExtension($HookLogPath)
        if ($hlName -cnotmatch '^[A-Za-z0-9_-]+$') { $hlName = 'unknown' }
        $hlTs = [DateTime]::UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'", [Globalization.CultureInfo]::InvariantCulture)
        $hlLine = '{"ts":"' + $hlTs + '","hook":"' + $hlName + '","event":"' + $hlEvent +
            '","decision":"' + $hlDecision + '","reason":"' + $hlReason + '","ms":' +
            [int64]$hlClock.ElapsedMilliseconds + "}`n"
        $hlFile = [IO.Path]::Combine($hlState, 'hook-log.jsonl')
        $hlMax = 1048576
        $hlEnv = [Environment]::GetEnvironmentVariable('HARNESS_HOOK_LOG_MAX')
        if ($hlEnv -cmatch '^[0-9]+$') { $hlMax = [int64]$hlEnv }
        $hlInfo = [IO.FileInfo]::new($hlFile)
        if ($hlInfo.Exists -and $hlInfo.Length -gt $hlMax) {
            try { [IO.File]::Delete($hlFile + '.1'); [IO.File]::Move($hlFile, $hlFile + '.1') } catch { }
        }
        $hlBytes = [Text.UTF8Encoding]::new($false).GetBytes($hlLine)
        $hlShare = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
        $hlStream = $null
        try {
            if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) {
                $hlRights = [Security.AccessControl.FileSystemRights]::AppendData
                if ($PSVersionTable.PSEdition -ceq 'Core') {
                    $hlStream = [IO.FileSystemAclExtensions]::Create(([IO.FileInfo]::new($hlFile)),
                        [IO.FileMode]::Append, $hlRights, $hlShare, 4096, [IO.FileOptions]::None, $null)
                } else {
                    $hlStream = [IO.FileStream]::new($hlFile, [IO.FileMode]::Append, $hlRights,
                        $hlShare, 4096, [IO.FileOptions]::None)
                }
            }
        } catch { $hlStream = $null }
        if ($null -eq $hlStream) {
            $hlStream = [IO.FileStream]::new($hlFile, [IO.FileMode]::Append, [IO.FileAccess]::Write, $hlShare)
        }
        try { $hlStream.Write($hlBytes, 0, $hlBytes.Length) } finally { $hlStream.Dispose() }
    } catch { }
    exit $hlCode
}
