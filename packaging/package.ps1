<#
.SYNOPSIS
    Build and package the portable Windows ZIP for e-reader.

.DESCRIPTION
    Builds the release executable (unless -SkipBuild is given), assembles
    dist/e-reader-<version>-windows-x64/ and dist/e-reader-<version>-windows-x64.zip,
    generates LICENSES.md (project MIT license, third-party crate notices from
    `cargo metadata`, bundled font OFL text) and verifies the archive contents.

    Paths with spaces and umlauts are supported; use -LiteralPath everywhere.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File packaging\package.ps1

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File packaging\package.ps1 -SkipBuild
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$Preview
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$appName = 'e-reader'
$exeName = 'e-reader.exe'
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $scriptDir '..')).Path

function Read-TextFile([string]$Path) {
    return [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
}

function Assert-File([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Required file not found: $Path"
    }
}

try {
    Write-Host "e-reader packaging: repository $repoRoot"

    # ------------------------------------------------------------------
    # Version and build
    # ------------------------------------------------------------------
    $cargoTomlPath = Join-Path $repoRoot 'Cargo.toml'
    Assert-File $cargoTomlPath
    $cargoToml = Read-TextFile $cargoTomlPath
    if ($cargoToml -notmatch '(?m)^\s*version\s*=\s*"([^"]+)"') {
        throw 'Could not read the package version from Cargo.toml'
    }
    $version = $Matches[1]

    if (-not $SkipBuild) {
        Push-Location -LiteralPath $repoRoot
        try {
            & cargo build --locked --release
            if ($LASTEXITCODE -ne 0) {
                throw "cargo build --locked --release failed with exit code $LASTEXITCODE"
            }
        } finally {
            Pop-Location
        }
    } else {
        Write-Host 'Skipping build (-SkipBuild).'
    }

    $exePath = Join-Path $repoRoot 'target\release\e-reader.exe'
    Assert-File $exePath

    # ------------------------------------------------------------------
    # Inputs
    # ------------------------------------------------------------------
    $assetsDir = Join-Path $repoRoot 'assets'
    $fontsDir = Join-Path $assetsDir 'fonts'
    $i18nDir = Join-Path $assetsDir 'i18n'
    $iconDir = Join-Path $assetsDir 'icon'
    $docsDir = Join-Path $repoRoot 'docs'

    $fontFiles = @('NotoSerif-Regular.ttf', 'NotoSerif-Bold.ttf', 'NotoSerif-Italic.ttf', 'NotoSerif-BoldItalic.ttf',
                   'NotoSans-Regular.ttf', 'NotoSans-Bold.ttf', 'NotoSans-Italic.ttf', 'NotoSans-BoldItalic.ttf')
    foreach ($f in $fontFiles) { Assert-File (Join-Path $fontsDir $f) }
    Assert-File (Join-Path $fontsDir 'OFL.txt')

    $i18nFiles = @('en.json', 'de.json', 'fr.json', 'es.json')
    foreach ($f in $i18nFiles) { Assert-File (Join-Path $i18nDir $f) }

    Assert-File (Join-Path $iconDir 'e-reader.ico')
    Assert-File (Join-Path $scriptDir 'README-portable.md')
    Assert-File (Join-Path $docsDir 'SYSTEMVORAUSSETZUNGEN.md')
    Assert-File (Join-Path $docsDir 'EINSCHRAENKUNGEN.md')
    Assert-File (Join-Path $docsDir "RELEASE-$version.md")

    # ------------------------------------------------------------------
    # Stage folder and ZIP paths
    # ------------------------------------------------------------------
    $pkgName = "$appName-$version-windows-x64"
    if ($Preview) { $pkgName = "$appName-voice-preview-windows-x64" }
    $distDir = Join-Path $repoRoot 'dist'
    $stageDir = Join-Path $distDir $pkgName
    $zipPath = Join-Path $distDir "$pkgName.zip"
    $prefix = "$pkgName/"

    New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    if (Test-Path -LiteralPath $stageDir) {
        $languages = Join-Path $stageDir 'tts\languages'
        if ((Test-Path -LiteralPath (Join-Path $stageDir 'data')) -or
            ((Test-Path -LiteralPath $languages) -and
             @(Get-ChildItem -LiteralPath $languages -Force | Where-Object Name -ne 'README.md').Count)) {
            throw "Preserving user data in $stageDir. Move the existing package folder before building."
        }
        Remove-Item -LiteralPath $stageDir -Recurse -Force
    }
    if (Test-Path -LiteralPath $zipPath) {
        Remove-Item -LiteralPath $zipPath -Force
    }
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null

    # ------------------------------------------------------------------
    # Copy program, marker, README, fonts, catalogs, icon, docs
    # ------------------------------------------------------------------
    Copy-Item -LiteralPath $exePath -Destination (Join-Path $stageDir $exeName)
    $manual = Read-TextFile (Join-Path $scriptDir 'README-portable.md')
    [System.IO.File]::WriteAllText((Join-Path $stageDir 'README.md'), $manual.Replace('](../docs/', '](docs/'), $utf8NoBom)

    $flagText = "Portable mode marker for $appName.`r`n" +
        "Keep this file to store library.sqlite3 and state.json in the data folder beside the program.`r`n" +
        "Without it the program uses %APPDATA%\$appName instead.`r`n"
    [System.IO.File]::WriteAllText((Join-Path $stageDir 'portable.flag'), $flagText, $utf8NoBom)

    $stageAssets = Join-Path $stageDir 'assets'
    $stageFonts = Join-Path $stageAssets 'fonts'
    $stageI18n = Join-Path $stageAssets 'i18n'
    $stageIcon = Join-Path $stageAssets 'icon'
    $stageDocs = Join-Path $stageDir 'docs'
    foreach ($d in @($stageFonts, $stageI18n, $stageIcon, $stageDocs)) {
        New-Item -ItemType Directory -Force -Path $d | Out-Null
    }
    foreach ($f in $fontFiles) {
        Copy-Item -LiteralPath (Join-Path $fontsDir $f) -Destination (Join-Path $stageFonts $f)
    }
    Copy-Item -LiteralPath (Join-Path $fontsDir 'OFL.txt') -Destination (Join-Path $stageFonts 'OFL.txt')
    foreach ($f in $i18nFiles) {
        Copy-Item -LiteralPath (Join-Path $i18nDir $f) -Destination (Join-Path $stageI18n $f)
    }
    Copy-Item -LiteralPath (Join-Path $iconDir 'e-reader.ico') -Destination (Join-Path $stageIcon 'e-reader.ico')
    Copy-Item -LiteralPath (Join-Path $docsDir 'SYSTEMVORAUSSETZUNGEN.md') -Destination (Join-Path $stageDocs 'SYSTEMVORAUSSETZUNGEN.md')
    Copy-Item -LiteralPath (Join-Path $docsDir 'EINSCHRAENKUNGEN.md') -Destination (Join-Path $stageDocs 'EINSCHRAENKUNGEN.md')
    Copy-Item -LiteralPath (Join-Path $docsDir "RELEASE-$version.md") -Destination $stageDocs
    $ttsFiles = @('tts/pocket-tts.exe','tts/LICENSE-pocket-tts.txt',
                  'tts/config/english.yaml','tts/config/german.yaml','tts/config/french.yaml',
                  'tts/config/spanish.yaml','tts/languages/README.md')
    $engineHash = '813cabfc2f8fc7a4e5310deda6025426b3164610dd9f3c3098a6078e5cc1895a'
    if ((Get-FileHash (Join-Path $scriptDir 'tts/pocket-tts.exe')).Hash -ne $engineHash) {
        throw 'Unexpected Pocket TTS binary'
    }
    foreach ($f in $ttsFiles) {
        $target = Join-Path $stageDir $f
        New-Item -ItemType Directory -Force -Path (Split-Path $target) | Out-Null
        Copy-Item -LiteralPath (Join-Path $scriptDir $f) -Destination $target
    }

    # ------------------------------------------------------------------
    # LICENSES.md: project MIT license, third-party crates, fonts (OFL)
    # ------------------------------------------------------------------
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.AppendLine("# Licenses for $appName $version (Windows x64)")
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine("This file is generated by ``packaging/package.ps1`` when the portable ZIP is assembled.")
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine("## $appName (project license)")
    [void]$sb.AppendLine('')
    $projectLicensePath = Join-Path $repoRoot 'LICENSE'
    [void]$sb.AppendLine("$appName is licensed under the MIT License (``license = `"MIT`"`` in ``Cargo.toml``).")
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine('```text')
    if (Test-Path -LiteralPath $projectLicensePath -PathType Leaf) {
        [void]$sb.AppendLine('Project license (repository file LICENSE):')
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine((Read-TextFile $projectLicensePath).TrimEnd())
    } else {
        [void]$sb.AppendLine('The repository does not ship a separate root LICENSE file; the full MIT license text is reproduced here.')
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine('MIT License')
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine('Copyright (c) 2026 e-reader contributors')
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine('Permission is hereby granted, free of charge, to any person obtaining a copy')
        [void]$sb.AppendLine('of this software and associated documentation files (the "Software"), to deal')
        [void]$sb.AppendLine('in the Software without restriction, including without limitation the rights')
        [void]$sb.AppendLine('to use, copy, modify, merge, publish, distribute, sublicense, and/or sell')
        [void]$sb.AppendLine('copies of the Software, and to permit persons to whom the Software is')
        [void]$sb.AppendLine('furnished to do so, subject to the following conditions:')
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine('The above copyright notice and this permission notice shall be included in all')
        [void]$sb.AppendLine('copies or substantial portions of the Software.')
        [void]$sb.AppendLine('')
        [void]$sb.AppendLine('THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR')
        [void]$sb.AppendLine('IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,')
        [void]$sb.AppendLine('FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE')
        [void]$sb.AppendLine('AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER')
        [void]$sb.AppendLine('LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,')
        [void]$sb.AppendLine('OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE')
        [void]$sb.AppendLine('SOFTWARE.')
    }
    [void]$sb.AppendLine('```')
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine('## Pocket TTS (Kyutai, MIT)')
    [void]$sb.AppendLine("Release v4.0.1, Windows CLI 3.3.0, SHA-256: $engineHash")
    [void]$sb.AppendLine('https://github.com/kyutai-labs/pocket-tts/releases/tag/v4.0.1')
    [void]$sb.AppendLine('The YAML configurations use local paths. Models and voices are installed separately.')
    [void]$sb.AppendLine((Read-TextFile (Join-Path $stageDir 'tts/LICENSE-pocket-tts.txt')))
    [void]$sb.AppendLine('## Third-party Rust crates')
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine('The executable statically links the crates listed below (transitive dependencies of the')
    [void]$sb.AppendLine('Windows x64 release build, from `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc`).')
    [void]$sb.AppendLine('Each crate is distributed under the license expression shown; the full license texts are')
    [void]$sb.AppendLine('available in the respective crate source packages (crates.io / the repositories below).')
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine('| Crate | Version | License | Repository |')
    [void]$sb.AppendLine('|---|---|---|---|')

    $metadataLines = & cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc 2>$null
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata failed with exit code $LASTEXITCODE"
    }
    $meta = ($metadataLines -join "`n") | ConvertFrom-Json

    $pkgById = @{}
    foreach ($p in $meta.packages) { $pkgById[$p.id] = $p }
    $nodeById = @{}
    foreach ($n in $meta.resolve.nodes) { $nodeById[$n.id] = $n }
    $rootId = $meta.resolve.root
    if (-not $rootId) {
        foreach ($p in $meta.packages) {
            if ($p.name -eq $appName -and $null -eq $p.source) { $rootId = $p.id }
        }
    }
    if (-not $rootId) { throw "Could not find the $appName package in cargo metadata" }

    $visited = New-Object 'System.Collections.Generic.HashSet[string]'
    $stack = New-Object 'System.Collections.Generic.Stack[string]'
    $stack.Push([string]$rootId)
    while ($stack.Count -gt 0) {
        $id = $stack.Pop()
        if (-not $visited.Add($id)) { continue }
        $node = $nodeById[$id]
        if ($null -eq $node) { continue }
        foreach ($dep in $node.deps) {
            [void]$stack.Push([string]$dep.pkg)
        }
    }

    $crateKeys = @{}
    $crates = @()
    foreach ($id in $visited) {
        if ($id -eq $rootId) { continue }
        $p = $pkgById[$id]
        if ($null -eq $p) { continue }
        $key = "$($p.name)@$($p.version)"
        if ($crateKeys.ContainsKey($key)) { continue }
        $crateKeys[$key] = $true
        $lic = [string]$p.license
        if ([string]::IsNullOrWhiteSpace($lic)) { $lic = '(see package)' }
        $repo = [string]$p.repository
        if ($null -eq $repo) { $repo = '' }
        $crates += New-Object psobject -Property @{
            Name     = [string]$p.name
            Version  = [string]$p.version
            License  = $lic.Replace('|', '/')
            Repository = $repo
        }
    }
    $crates = @($crates | Sort-Object Name, Version)
    foreach ($c in $crates) {
        [void]$sb.AppendLine("| ``$($c.Name)`` | $($c.Version) | $($c.License) | $($c.Repository) |")
    }
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine("Total: $($crates.Count) third-party crates.")
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine('## Bundled fonts (SIL Open Font License 1.1)')
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine('The reading fonts in `assets/fonts/` (Noto Serif and Noto Sans, Regular/Bold/Italic/BoldItalic)')
    [void]$sb.AppendLine('are licensed under the SIL Open Font License 1.1. The license text shipped with the fonts')
    [void]$sb.AppendLine('(`assets/fonts/OFL.txt`) is reproduced below. The default fonts embedded by egui/eframe')
    [void]$sb.AppendLine('(`epaint_default_fonts`) are covered by their own crate entry above and remain under their')
    [void]$sb.AppendLine('respective licenses (MIT/Apache-2.0, OFL-1.1, Ubuntu Font License 1.0).')
    [void]$sb.AppendLine('')
    [void]$sb.AppendLine('```text')
    [void]$sb.AppendLine((Read-TextFile (Join-Path $fontsDir 'OFL.txt')).TrimEnd())
    [void]$sb.AppendLine('```')
    [void]$sb.AppendLine('')

    $licensesPath = Join-Path $stageDir 'LICENSES.md'
    [System.IO.File]::WriteAllText($licensesPath, $sb.ToString(), $utf8NoBom)

    # ------------------------------------------------------------------
    # Create the ZIP (top-level folder e-reader-<version>-windows-x64/)
    # Entries are written by hand so every name uses forward slashes
    # (ZipFile.CreateFromDirectory is not reliable there on .NET Framework)
    # and carries a fixed timestamp for reproducible archives.
    # ------------------------------------------------------------------
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $fixedTime = New-Object DateTimeOffset(2020, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
    $required = @(
        'e-reader.exe', 'portable.flag', 'README.md', 'LICENSES.md',
        'assets/fonts/OFL.txt', 'assets/icon/e-reader.ico',
        'assets/i18n/en.json', 'assets/i18n/de.json', 'assets/i18n/fr.json', 'assets/i18n/es.json',
        'docs/SYSTEMVORAUSSETZUNGEN.md', 'docs/EINSCHRAENKUNGEN.md', "docs/RELEASE-$version.md"
    ) + $ttsFiles
    foreach ($f in $fontFiles) { $required += "assets/fonts/$f" }
    $zipStream = [System.IO.File]::Open($zipPath, [System.IO.FileMode]::Create, [System.IO.FileAccess]::ReadWrite)
    try {
        $zipOut = New-Object System.IO.Compression.ZipArchive($zipStream, [System.IO.Compression.ZipArchiveMode]::Create, $false, (New-Object System.Text.UTF8Encoding($false)))
        try {
            foreach ($relative in $required) {
                $entryName = $prefix + $relative
                $newEntry = $zipOut.CreateEntry($entryName, [System.IO.Compression.CompressionLevel]::Optimal)
                $newEntry.LastWriteTime = $fixedTime
                $inputStream = [System.IO.File]::OpenRead((Join-Path $stageDir $relative))
                try {
                    $entryStream = $newEntry.Open()
                    try {
                        $inputStream.CopyTo($entryStream)
                    } finally {
                        $entryStream.Dispose()
                    }
                } finally {
                    $inputStream.Dispose()
                }
            }
        } finally {
            $zipOut.Dispose()
        }
    } finally {
        $zipStream.Dispose()
    }

    # ------------------------------------------------------------------
    # Verify the archive (.NET reports names with '\' on Windows; normalize)
    # ------------------------------------------------------------------
    $archive = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        $entries = @($archive.Entries | ForEach-Object { $_.FullName.Replace('\', '/') })
    } finally {
        $archive.Dispose()
    }

    if ($entries.Count -ne $required.Count) { throw 'Unexpected ZIP contents' }
    foreach ($req in $required) {
        if ($entries -notcontains ($prefix + $req)) {
            throw "ZIP entry missing: $prefix$req"
        }
    }
    $ttfCount = @($entries | Where-Object { $_ -match ('^' + [regex]::Escape($prefix) + 'assets/fonts/[^/]+\.ttf$') }).Count
    if ($ttfCount -ne 8) {
        throw "Expected 8 font files in the ZIP, found $ttfCount"
    }
    if (-not (Test-Path -LiteralPath (Join-Path $stageDir 'LICENSES.md'))) {
        throw 'LICENSES.md was not created in the staging folder'
    }
    $licenseText = Read-TextFile $licensesPath
    if ($licenseText -notmatch 'MIT License' -or $licenseText -notmatch 'SIL OPEN FONT LICENSE' -or $licenseText -notmatch 'Third-party Rust crates') {
        throw 'LICENSES.md is incomplete'
    }

    # ------------------------------------------------------------------
    # Report sizes and SHA-256
    # ------------------------------------------------------------------
    $zipItem = Get-Item -LiteralPath $zipPath
    $zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $exeItem = Get-Item -LiteralPath (Join-Path $stageDir $exeName)
    $stageBytes = (Get-ChildItem -LiteralPath $stageDir -Recurse -File | Measure-Object -Property Length -Sum).Sum

    Write-Host ''
    Write-Host '=== Package ready ==='
    Write-Host ("Folder       : {0}" -f $stageDir)
    Write-Host ("ZIP          : {0}" -f $zipPath)
    Write-Host ("ZIP size     : {0:N0} bytes ({1:N2} MiB)" -f $zipItem.Length, ($zipItem.Length / 1MB))
    Write-Host ("Unpacked     : {0:N0} bytes ({1:N2} MiB)" -f $stageBytes, ($stageBytes / 1MB))
    Write-Host ("EXE size     : {0:N0} bytes ({1:N2} MiB)" -f $exeItem.Length, ($exeItem.Length / 1MB))
    Write-Host ("ZIP SHA-256  : {0}" -f $zipHash)
    Write-Host ("Entries      : {0}" -f $entries.Count)
    foreach ($e in $entries) { Write-Host ("  {0}" -f $e) }
    exit 0
} catch {
    Write-Host ("PACKAGING FAILED: " + $_.Exception.Message) -ForegroundColor Red
    exit 1
}
