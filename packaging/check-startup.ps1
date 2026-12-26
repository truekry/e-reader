<#
.SYNOPSIS
    Start checks for the packaged e-reader.exe (simulated fresh Windows profile).

.DESCRIPTION
    Copies the packaged folder to a path with spaces and umlauts
    ("Test Ordner Uebung" with a real U+00DC), redirects USERPROFILE, APPDATA and
    LOCALAPPDATA to empty temporary folders (simulated fresh profile; the real
    user profile is never touched) and runs two scenarios:

      1. without portable.flag -> state must be written to <APPDATA>\e-reader\state.json
      2. with portable.flag    -> state must be written to <exe folder>\data\state.json

    Optionally a book path is passed as the first argument and the saved
    positions in state.json must contain an entry for that book (SHA-256 id).

    The script prints start-up time (process created, main window visible),
    working set after a few seconds, whether the process exits cleanly on
    WM_CLOSE and where the state file was written. Exit code 1 on any failure.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File packaging\check-startup.ps1

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File packaging\check-startup.ps1 -Book tests\fixtures\epub2_nested.epub
#>
[CmdletBinding()]
param(
    [string]$PackageDir = '',
    [string]$Book = '',
    [int]$AliveSeconds = 4,
    [switch]$KeepArtifacts
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $scriptDir '..')).Path
$umlaut = [string][char]0x00DC
$testFolderName = "Test Ordner $($umlaut)bung"

if (-not $PackageDir) {
    $candidates = @(Get-ChildItem -LiteralPath (Join-Path $repoRoot 'dist') -Directory -Filter 'e-reader-*-windows-x64' -ErrorAction SilentlyContinue |
        Sort-Object Name)
    if ($candidates.Count -eq 0) {
        throw 'No dist\e-reader-*-windows-x64 folder found. Run packaging\package.ps1 first.'
    }
    $PackageDir = $candidates[$candidates.Count - 1].FullName
}
$PackageDir = (Resolve-Path -LiteralPath $PackageDir).Path
if (-not (Test-Path -LiteralPath (Join-Path $PackageDir 'e-reader.exe') -PathType Leaf)) {
    throw "e-reader.exe not found in $PackageDir"
}

$bookPath = ''
if ($Book) {
    $resolvedBook = (Resolve-Path -LiteralPath $Book).Path
    $bookPath = $resolvedBook
}

$stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
$baseDir = Join-Path $env:TEMP ("e-reader-start-check-{0}-{1}" -f $PSScriptRoot.GetHashCode().ToString('x'), $stamp)
New-Item -ItemType Directory -Force -Path $baseDir | Out-Null

$failures = New-Object System.Collections.Generic.List[string]

function Read-StateInfo([string]$StatePath) {
    if (-not (Test-Path -LiteralPath $StatePath -PathType Leaf)) {
        return $null
    }
    $raw = [System.IO.File]::ReadAllText($StatePath, [System.Text.Encoding]::UTF8)
    $parsed = $raw | ConvertFrom-Json
    $keys = @()
    if ($null -ne $parsed.positions) {
        $keys = @($parsed.positions.PSObject.Properties | ForEach-Object { $_.Name })
    }
    return New-Object psobject -Property @{
        Raw       = $raw
        Parsed    = $parsed
        Positions = $parsed.positions
        PositionKeys = $keys
        Length    = $raw.Length
    }
}

function Invoke-Scenario {
    param(
        [string]$Label,
        [bool]$Portable,
        [string]$BaseDir,
        [string]$SourceDir,
        [string]$BookPath,
        [int]$AliveSeconds
    )
    Write-Host ''
    Write-Host "=== Scenario: $Label ==="
    $scenarioBase = Join-Path $BaseDir $Label
    $exeDir = Join-Path $scenarioBase $testFolderName
    $profileDir = Join-Path $scenarioBase "Profil $($umlaut)bung"
    $appdata = Join-Path $profileDir 'AppData\Roaming'
    $localappdata = Join-Path $profileDir 'AppData\Local'
    New-Item -ItemType Directory -Force -Path $scenarioBase, $appdata, $localappdata | Out-Null
    New-Item -ItemType Directory -Path $exeDir | Out-Null
    Copy-Item -LiteralPath (Join-Path $SourceDir 'e-reader.exe'), (Join-Path $SourceDir 'portable.flag') -Destination $exeDir
    $dataDir = Join-Path $exeDir 'data'
    $flagPath = Join-Path $exeDir 'portable.flag'
    if ($Portable) {
        if (-not (Test-Path -LiteralPath $flagPath -PathType Leaf)) {
            throw "portable.flag missing in $exeDir"
        }
    } elseif (Test-Path -LiteralPath $flagPath) {
        Remove-Item -LiteralPath $flagPath -Force
    }

    $exe = Join-Path $exeDir 'e-reader.exe'
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exe
    $psi.WorkingDirectory = $exeDir
    $psi.UseShellExecute = $false
    if ($BookPath) {
        $psi.Arguments = '"' + $BookPath + '"'
    }
    $psi.EnvironmentVariables['USERPROFILE'] = $profileDir
    $psi.EnvironmentVariables['APPDATA'] = $appdata
    $psi.EnvironmentVariables['LOCALAPPDATA'] = $localappdata
    $psi.EnvironmentVariables['HOME'] = $profileDir

    Write-Host ("exe        : {0}" -f $exe)
    Write-Host ("profile    : {0} (redirected, fresh)" -f $profileDir)
    Write-Host ("portable   : {0}" -f $Portable)
    if ($BookPath) { Write-Host ("book arg   : {0}" -f $BookPath) }

    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $proc = [System.Diagnostics.Process]::Start($psi)
    if ($null -eq $proc) { throw 'Process.Start returned null' }
    $processMs = $sw.ElapsedMilliseconds

    $windowMs = $null
    $deadline = $sw.ElapsedMilliseconds + 15000
    while ($sw.ElapsedMilliseconds -lt $deadline) {
        Start-Sleep -Milliseconds 25
        $proc.Refresh()
        if ($proc.HasExited) { break }
        if ($proc.MainWindowHandle -ne [IntPtr]::Zero) {
            $windowMs = $sw.ElapsedMilliseconds
            break
        }
    }
    Start-Sleep -Seconds $AliveSeconds
    $proc.Refresh()
    $alive = -not $proc.HasExited
    if (-not $alive) {
        Write-Host ("FAIL: process exited early (exit code {0})" -f $proc.ExitCode)
        $failures.Add("$Label`: process exited before check")
        return
    }
    $title = $proc.MainWindowTitle
    $ws = $proc.WorkingSet64
    $peak = $proc.PeakWorkingSet64
    $private = $proc.PrivateMemorySize64
    $threads = $proc.Threads.Count
    $handles = $proc.HandleCount
    $procId = $proc.Id
    Write-Host ("start->process   : {0} ms" -f $processMs)
    Write-Host ("start->window    : {0}" -f $(if ($null -ne $windowMs) { "$windowMs ms" } else { '(no main window detected within 15 s)' }))
    Write-Host ("alive after {0}s : True (pid {1}, title '{2}')" -f $AliveSeconds, $procId, $title)
    Write-Host ("working set      : {0:N0} bytes ({1:N1} MiB), peak {2:N0} bytes, private {3:N0} bytes ({4:N1} MiB)" -f $ws, ($ws / 1MB), $peak, $private, ($private / 1MB))
    Write-Host ("threads/handles  : {0} / {1}" -f $threads, $handles)
    $startCpu = $proc.TotalProcessorTime
    Start-Sleep -Seconds 5
    $proc.Refresh()
    Write-Host ("idle CPU time    : {0:N1} ms over 5 s" -f ($proc.TotalProcessorTime - $startCpu).TotalMilliseconds)

    if ($null -eq $windowMs) {
        $failures.Add("$Label`: no main window within 15 s")
    }

    # Close gracefully through WM_CLOSE so the app can persist its state.
    $closeRequested = $proc.CloseMainWindow()
    $graceful = $false
    if ($closeRequested) {
        $graceful = $proc.WaitForExit(10000)
    }
    if (-not $graceful) {
        Write-Host 'WARN: graceful close did not finish within 10 s; killing process'
        if (-not $proc.HasExited) { $proc.Kill(); [void]$proc.WaitForExit(3000) }
        $failures.Add("$Label`: process did not close gracefully")
    } else {
        Write-Host ("close            : WM_CLOSE -> exit code {0}" -f $proc.ExitCode)
        if ($proc.ExitCode -ne 0) {
            $failures.Add("$Label`: exit code $($proc.ExitCode)")
        }
    }

    $expected = if ($Portable) { Join-Path $dataDir 'state.json' } else { Join-Path $appdata 'e-reader\state.json' }
    $other = if ($Portable) { Join-Path $appdata 'e-reader\state.json' } else { Join-Path $dataDir 'state.json' }
    $info = Read-StateInfo $expected
    if ($null -eq $info) {
        Write-Host ("FAIL: expected state file not found: {0}" -f $expected)
        $failures.Add("$Label`: expected state file missing")
    } else {
        Write-Host ("state file       : {0} ({1} bytes)" -f $expected, $info.Length)
        Write-Host ("schema version   : {0}; saved positions: {1}" -f $info.Parsed.version, $info.PositionKeys.Count)
        if ($info.Parsed.version -ne 1) {
            $failures.Add("$Label`: unexpected schema version $($info.Parsed.version)")
        }
        if (Test-Path -LiteralPath $other -PathType Leaf) {
            Write-Host ("FAIL: state file written to the wrong location: {0}" -f $other)
            $failures.Add("$Label`: state file in wrong location")
        }
        if ($BookPath) {
            if (-not (Test-Path -LiteralPath (Join-Path (Split-Path $expected) 'library.sqlite3') -PathType Leaf)) {
                $failures.Add("$Label`: library.sqlite3 missing")
            }
            $hash = (Get-FileHash -LiteralPath $BookPath -Algorithm SHA256).Hash.ToLowerInvariant()
            $prop = $info.Positions.PSObject.Properties[$hash]
            if ($null -eq $prop) {
                Write-Host ("FAIL: no saved position for book {0}" -f $hash)
                $failures.Add("$Label`: book position missing in state.json")
            } else {
                $pos = $prop.Value
                Write-Host ("book position    : book_id={0} chapter={1} block={2} char_offset={3}" -f $hash, $pos.chapter, $pos.block, $pos.char_offset)
                if (-not $pos.chapter) {
                    $failures.Add("$Label`: saved position has empty chapter")
                }
            }
        }
    }
}

try {
    Write-Host ("Package        : {0}" -f $PackageDir)
    Write-Host ("Scratch base   : {0}" -f $baseDir)
    Invoke-Scenario -Label 'ohne-portable-flag' -Portable $false -BaseDir $baseDir -SourceDir $PackageDir -BookPath $bookPath -AliveSeconds $AliveSeconds
    Invoke-Scenario -Label 'mit-portable-flag' -Portable $true -BaseDir $baseDir -SourceDir $PackageDir -BookPath $bookPath -AliveSeconds $AliveSeconds

    Write-Host ''
    if ($failures.Count -gt 0) {
        Write-Host ("=== START CHECK FAILED ({0} problem(s)) ===" -f $failures.Count)
        foreach ($f in $failures) { Write-Host (" - {0}" -f $f) }
        if (-not $KeepArtifacts) { Write-Host ("Artifacts kept for inspection: {0}" -f $baseDir) }
        exit 1
    }
    Write-Host '=== START CHECK PASSED ==='
    if (-not $KeepArtifacts) {
        Remove-Item -LiteralPath $baseDir -Recurse -Force -ErrorAction SilentlyContinue
    } else {
        Write-Host ("Artifacts kept: {0}" -f $baseDir)
    }
    exit 0
} catch {
    Write-Host ("START CHECK ERROR: " + $_.Exception.Message) -ForegroundColor Red
    Write-Host ("Artifacts kept: {0}" -f $baseDir)
    exit 1
}
