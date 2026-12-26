# Puts one-world.dll and one-world-link.txt into larp's mods folder.
# Without one-world.dll next to it, it downloads it from the project's page.
#   -Larp    folder with larp-launcher.exe, looked for when left out
#   -Link    the private one-world-link.txt from the host, looked for next to
#            this file, in Downloads and on the Desktop when left out
#   -Friend  the other PC's address, or address:port, if the link file has none
#   -Quiet   never asks; exit code 0 = installed, 1 = not, with the reason
param([string]$Larp, [string]$Link, [string]$Friend, [switch]$Quiet)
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
    if ($Link -and -not (Test-Path -LiteralPath $Link)) { throw "There is no file $Link" }
    if (-not $Link) { $Link = @($here, "$env:USERPROFILE\Downloads", "$env:USERPROFILE\Desktop") |
        ForEach-Object { Join-Path $_ 'one-world-link.txt' } |
        Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1 }
    $mods = Join-Path $Larp 'mods'
    $target = Join-Path $mods 'one-world-link.txt'
    if (-not $Link) {
        if (-not (Test-Path -LiteralPath $target)) { throw 'one-world-link.txt was not found. The host sends it to you privately. Save it in Downloads and start this again.' }
        $Link = $target
    }
    $lines = @([IO.File]::ReadAllLines($Link))
    $address = { param($l) ($l | Where-Object { $_ -match '^\s*friend\s+\S' } | Select-Object -First 1) -replace '^\s*friend\s+', '' }
    if (-not $Friend) { $Friend = & $address $lines }
    if (-not $Friend -and (Test-Path -LiteralPath $target)) { $Friend = & $address ([IO.File]::ReadAllLines($target)) }
    if (-not $Friend -and -not $Quiet) { $Friend = Read-Host "Your friend's internet address (they find it by searching 'what is my IP')" }
    $Friend = "$Friend".Trim()
    if ($Friend -match '\s') { throw 'That address has a space in it.' }
    if (-not $Friend -and ($lines -match '^\s*role\s+guest')) { throw "Without your friend's address you can't join them." }
    $lines = @($lines | Where-Object { $_ -notmatch '^\s*friend(\s|$)' }) + "friend $Friend"

    if (-not (Test-Path -LiteralPath $dll)) {
        Write-Host 'Downloading one-world.dll...'
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $ProgressPreference = 'SilentlyContinue'
        $page = 'https://raw.githubusercontent.com/AwesomeClan/one-world/main/download'
        $dll = Join-Path ([IO.Path]::GetTempPath()) 'one-world-download.dll'
        Invoke-WebRequest -UseBasicParsing "$page/one-world.dll" -OutFile $dll
        $right = "$(Invoke-RestMethod -UseBasicParsing "$page/one-world.dll.sha256")".Trim()
        if ((Get-FileHash -LiteralPath $dll -Algorithm SHA256).Hash -ne $right) {
            throw 'The download is not complete or was just updated. Try again in five minutes.'
        }
    }

    New-Item -ItemType Directory -Force -Path $mods | Out-Null
    foreach ($old in 'move-test.dll', 'pose-test.dll') {
        $p = Join-Path $mods $old
        if (Test-Path -LiteralPath $p) { Move-Item -LiteralPath $p -Destination "$p.off" -Force }
    }
    Copy-Item -LiteralPath $dll -Destination (Join-Path $mods 'one-world.dll') -Force
    [IO.File]::WriteAllLines($target, [string[]]$lines)
    Write-Host "Done: $mods"
    Write-Host 'Start larp.' -ForegroundColor Green
    $code = 0
} catch {
    Write-Host "Not installed: $($_.Exception.Message)" -ForegroundColor Red
    $code = 1
}
if (-not $Quiet) { Read-Host 'Press Enter to close' | Out-Null }
exit $code
