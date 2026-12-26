# Puts one-world.dll and one-world-link.txt into larp's mods folder.
param([string]$Larp, [string]$Friend, [switch]$Quiet)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path

function Test-Larp($p) { $p -and (Test-Path -LiteralPath (Join-Path $p 'larp-launcher.exe')) }

function Find-Larp {
    $places = @()
    foreach ($d in [IO.DriveInfo]::GetDrives() | Where-Object { $_.DriveType -eq 'Fixed' -and $_.IsReady }) {
        $places += $d.RootDirectory.FullName
    }
    foreach ($n in 'Desktop', 'Downloads', 'Documents') { $places += Join-Path $env:USERPROFILE $n }
    $found = foreach ($p in $places) {
        foreach ($deep in '', '*', '*\*', '*\*\*') {
            Get-ChildItem -Path (Join-Path $p (Join-Path $deep 'larp-launcher.exe')) -ErrorAction SilentlyContinue
        }
    }
    # The newest one, when an older larp is still there.
    $found | Sort-Object LastWriteTime -Descending | Select-Object -First 1 | ForEach-Object { $_.DirectoryName }
}

try {
    $dll = Join-Path $here 'one-world.dll'
    if (-not (Test-Path -LiteralPath $dll)) { throw 'one-world.dll is not next to this installer. Extract the whole zip first.' }
    if (-not (Test-Larp $Larp)) {
        Write-Host 'Looking for larp...'
        $Larp = Find-Larp
        while (-not (Test-Larp $Larp)) {
            if ($Quiet) { throw 'larp was not found' }
            $Larp = (Read-Host 'larp was not found. Paste the folder that has larp-launcher.exe in it').Trim('" ')
        }
    }
    Write-Host "larp: $Larp"
    $busy = Get-Process -Name 'larp', 'larp-znver5', 'larp-launcher' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($Larp, 'OrdinalIgnoreCase') }
    if ($busy) { throw 'larp is running. Close it and start this again.' }

    # The link file: next to this, or where a browser or Discord puts it.
    $link = @($here, "$env:USERPROFILE\Downloads", "$env:USERPROFILE\Desktop") |
        ForEach-Object { Join-Path $_ 'one-world-link.txt' } |
        Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    $mods = Join-Path $Larp 'mods'
    $target = Join-Path $mods 'one-world-link.txt'
    if (-not $link) {
        if (-not (Test-Path -LiteralPath $target)) { throw 'one-world-link.txt was not found. Ask your friend for it and save it next to this installer.' }
        $link = $target
    }
    $lines = @([IO.File]::ReadAllLines($link))
    $address = { param($l) ($l | Where-Object { $_ -match '^\s*friend\s+\S' } | Select-Object -First 1) -replace '^\s*friend\s+', '' }
    if (-not $Friend) { $Friend = & $address $lines }
    if (-not $Friend -and (Test-Path -LiteralPath $target)) { $Friend = & $address ([IO.File]::ReadAllLines($target)) }
    if (-not $Friend -and -not $Quiet) { $Friend = Read-Host "Your friend's internet address (they find it by searching 'what is my IP')" }
    $Friend = "$Friend".Trim()
    if ($Friend -match '\s') { throw 'That address has a space in it.' }
    if (-not $Friend -and ($lines -match '^\s*role\s+guest')) { throw "Without your friend's address you can't join them." }
    $lines = @($lines | Where-Object { $_ -notmatch '^\s*friend(\s|$)' }) + "friend $Friend"

    New-Item -ItemType Directory -Force -Path $mods | Out-Null
    foreach ($old in 'move-test.dll', 'pose-test.dll') {
        $p = Join-Path $mods $old
        if (Test-Path -LiteralPath $p) { Move-Item -LiteralPath $p -Destination "$p.off" -Force }
    }
    Copy-Item -LiteralPath $dll -Destination (Join-Path $mods 'one-world.dll') -Force
    [IO.File]::WriteAllLines($target, [string[]]$lines)
    Write-Host 'Done. Start larp.' -ForegroundColor Green
    $code = 0
} catch {
    Write-Host "Not installed: $($_.Exception.Message)" -ForegroundColor Red
    $code = 1
}
if (-not $Quiet) { Read-Host 'Press Enter to close' | Out-Null }
exit $code
