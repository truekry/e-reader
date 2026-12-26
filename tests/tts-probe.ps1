<#
.SYNOPSIS
    Reproducible Windows probe for Pocket TTS (voice_roadmap.md, step 1).

.DESCRIPTION
    Starts the supplied pocket-tts.exe once per voice from a separate engine
    directory, with that directory as the working directory and a fresh, empty
    cache injected into the child process only. It checks /health, sends one
    fixed sentence per voice, parses the streamed WAV (header, chunk sizes,
    frames), records timings and process CPU/RAM, optionally plays the audio,
    then kills the server and saves logs, raw/fixed WAVs and probe-result.json.

    Fixed matrix:
      english: two voices (default alba,anna), same english model
      german : one voice    (default juergen)

    Expected engine directory (files are provided manually by the operator;
    nothing is downloaded or copied by this script):
      <EngineDir>\pocket-tts.exe
      <EngineDir>\config\english.yaml
      <EngineDir>\config\german.yaml
      <EngineDir>\languages\english\model.safetensors
      <EngineDir>\languages\english\tokenizer.json
      <EngineDir>\languages\english\embeddings\<voice>.safetensors
      <EngineDir>\languages\german\model.safetensors
      <EngineDir>\languages\german\tokenizer.json
      <EngineDir>\languages\german\embeddings\<voice>.safetensors

    Both YAML configs must reference local files only. Any hf://, http:// or
    https:// reference is rejected before a process is started.

    OFFLINE PREREQUISITE (operator):
      Block network access for pocket-tts.exe externally (for example an
      outbound firewall rule or a disconnected network). This script does NOT
      download anything and does NOT change firewall, proxy, DNS or other
      network settings. It only talks HTTP to 127.0.0.1. Setting
      HF_HUB_OFFLINE=1 and pointing HOME/USERPROFILE/HF_HOME/HF_HUB_CACHE to
      an empty per-run directory are extra guards and evidence helpers, not
      an offline proof. Files appearing in that cache count as a failure.

    "First sound" timing is client-observed: time from POST /tts to the first
    PCM bytes and to the first non-zero 16-bit sample. Audio device latency is
    not included in that number.

    Output defaults to %TEMP%\tts-probe-<timestamp>-<pid>. It must be new or
    empty and is kept for inspection. Exit code 0 only if every scenario passes.

.PARAMETER EngineDir
    Directory containing pocket-tts.exe, config\ and languages\. Required.

.PARAMETER EnglishVoices
    Comma-separated names of exactly two voice files in
    languages\english\embeddings. Default: alba,anna.

.PARAMETER GermanVoice
    Name of the voice file in languages\german\embeddings. Default: juergen.

.PARAMETER OutputDir
    New or empty directory for WAVs, logs and probe-result.json.

.PARAMETER StartupTimeoutSec
    Maximum time from process start until GET /health is healthy. Default 30.

.PARAMETER RequestTimeoutSec
    Maximum time for one POST /tts including streamed body. Default 120.

.PARAMETER PlayAudio
    Play each completed WAV through the default Windows output device using
    System.Media.SoundPlayer. Off by default.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File tests\tts-probe.ps1 -EngineDir D:\tts-probe-engine -PlayAudio
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$EngineDir,
    [string]$EnglishVoices = 'alba,anna',
    [string]$GermanVoice = 'juergen',
    [string]$OutputDir = '',
    [int]$StartupTimeoutSec = 30,
    [int]$RequestTimeoutSec = 120,
    [switch]$PlayAudio
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Net.Http

$offlineNote = 'EXTERNAL prerequisite: block network access for pocket-tts.exe (firewall, network). This script downloads nothing and changes no firewall/proxy/DNS/network settings; it only uses loopback HTTP. Empty child cache and HF_HUB_OFFLINE=1 are extra guards, not offline proof.'

function Remove-YamlComment {
    param([string]$Line)
    $quote = [char]0
    for ($i = 0; $i -lt $Line.Length; $i++) {
        $c = $Line[$i]
        if ($quote -ne [char]0) {
            if ($c -eq $quote) {
                if ($quote -eq [char]39 -and ($i + 1) -lt $Line.Length -and $Line[$i + 1] -eq [char]39) {
                    $i++
                    continue
                }
                $quote = [char]0
            }
        } elseif ($c -eq [char]39 -or $c -eq [char]34) {
            $quote = $c
        } elseif ($c -eq [char]35 -and ($i -eq 0 -or [char]::IsWhiteSpace($Line[$i - 1]))) {
            return $Line.Substring(0, $i)
        }
    }
    return $Line
}

function ConvertFrom-YamlScalar {
    param([string]$Text)
    $t = $Text.Trim()
    if ($t.Length -ge 2) {
        $first = $t[0]
        $last = $t[$t.Length - 1]
        if ($first -eq [char]34 -and $last -eq [char]34) {
            return $t.Substring(1, $t.Length - 2).Replace('\"', '"')
        }
        if ($first -eq [char]39 -and $last -eq [char]39) {
            return $t.Substring(1, $t.Length - 2).Replace("''", "'")
        }
    }
    return $t
}

function Test-ProvidedFile {
    param([string]$Path, [string]$Label)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw ("{0} not found: {1}" -f $Label, $Path)
    }
    $item = Get-Item -LiteralPath $Path
    if ($item.Length -le 0) {
        throw ("{0} is empty: {1}" -f $Label, $Path)
    }
    $count = [int][Math]::Min([int64]64, [int64]$item.Length)
    $head = New-Object byte[] $count
    $fs = [System.IO.File]::OpenRead($Path)
    try {
        $read = $fs.Read($head, 0, $count)
    } finally {
        $fs.Dispose()
    }
    $text = [System.Text.Encoding]::ASCII.GetString($head, 0, $read)
    if ($text.StartsWith('version https://git-lfs.github.com/spec/v1')) {
        throw ("{0} is a Git LFS pointer, not the real file: {1}" -f $Label, $Path)
    }
}

function Test-Config {
    param([string]$ConfigPath, [string]$Label, [string]$EngineRoot)

    Test-ProvidedFile -Path $ConfigPath -Label ("{0} config" -f $Label)
    $lines = [System.IO.File]::ReadAllLines($ConfigPath, [System.Text.Encoding]::UTF8)
    $refs = New-Object System.Collections.Generic.List[object]
    $hasWeightsPath = $false
    $hasTokenizerPath = $false
    $keyRegex = '^\s*(?<key>[A-Za-z_][A-Za-z0-9_]*)\s*:\s*(?<value>.*)$'
    $pathKeys = @('weights_path', 'weights_path_without_voice_cloning', 'tokenizer_path')

    for ($lineNo = 0; $lineNo -lt $lines.Length; $lineNo++) {
        $clean = Remove-YamlComment -Line $lines[$lineNo]
        if ([string]::IsNullOrWhiteSpace($clean)) { continue }
        if ($clean -match '(?i)\b(?:hf|https?)://') {
            throw ("Config {0} line {1} contains a remote reference; only local paths are allowed: {2}" -f $ConfigPath, ($lineNo + 1), $clean.Trim())
        }
        $m = [regex]::Match($clean, $keyRegex)
        if (-not $m.Success) { continue }
        $key = $m.Groups['key'].Value
        if ($pathKeys -notcontains $key) { continue }

        $value = ConvertFrom-YamlScalar -Text $m.Groups['value'].Value
        if ([string]::IsNullOrWhiteSpace($value)) {
            throw ("Config {0} line {1}: '{2}' is empty." -f $ConfigPath, ($lineNo + 1), $key)
        }
        if ($key -eq 'weights_path') { $hasWeightsPath = $true }
        if ($key -eq 'tokenizer_path') { $hasTokenizerPath = $true }

        if ([System.IO.Path]::IsPathRooted($value)) {
            $resolved = [System.IO.Path]::GetFullPath($value)
        } else {
            $resolved = [System.IO.Path]::GetFullPath((Join-Path $EngineRoot $value))
        }
        Test-ProvidedFile -Path $resolved -Label ("{0} reference '{1}'" -f $Label, $key)
        [void]$refs.Add([pscustomobject]@{
            Line      = $lineNo + 1
            Key       = $key
            Value     = $value
            Resolved  = $resolved
            SizeBytes = (Get-Item -LiteralPath $resolved).Length
        })
    }

    if (-not $hasWeightsPath) {
        throw ("Config {0} has no local 'weights_path'; weights_path_without_voice_cloning alone is not used by pocket-tts." -f $ConfigPath)
    }
    if (-not $hasTokenizerPath) {
        throw ("Config {0} has no local 'tokenizer_path'." -f $ConfigPath)
    }
    return [pscustomobject]@{
        Label      = $Label
        Path       = $ConfigPath
        References = @($refs.ToArray())
    }
}

function ConvertTo-WindowsArgument {
    param([string]$Value)
    if ($Value.Length -eq 0) { return '""' }
    if ($Value -notmatch '[\s"]') { return $Value }
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.Append([char]34)
    $backslashes = 0
    foreach ($ch in $Value.ToCharArray()) {
        if ($ch -eq [char]92) {
            $backslashes++
        } elseif ($ch -eq [char]34) {
            [void]$sb.Append([char]92, (2 * $backslashes) + 1)
            [void]$sb.Append([char]34)
            $backslashes = 0
        } else {
            if ($backslashes -gt 0) {
                [void]$sb.Append([char]92, $backslashes)
                $backslashes = 0
            }
            [void]$sb.Append($ch)
        }
    }
    if ($backslashes -gt 0) { [void]$sb.Append([char]92, 2 * $backslashes) }
    [void]$sb.Append([char]34)
    return $sb.ToString()
}

function ConvertTo-CommandLine {
    param([string[]]$Arguments)
    $parts = @()
    foreach ($a in $Arguments) { $parts += ConvertTo-WindowsArgument -Value $a }
    return ($parts -join ' ')
}

function Set-ChildEnvironment {
    param([System.Diagnostics.ProcessStartInfo]$StartInfo, [string]$Name, [string]$Value)
    if ($null -ne $StartInfo.GetType().GetProperty('Environment')) {
        $StartInfo.Environment[$Name] = $Value
    } else {
        $StartInfo.EnvironmentVariables[$Name] = $Value
    }
}

function Read-ExactBytes {
    param(
        [System.IO.Stream]$Stream,
        [byte[]]$Buffer,
        [int]$Count,
        [System.Threading.CancellationToken]$Token,
        [string]$What
    )
    $offset = 0
    while ($offset -lt $Count) {
        $n = $Stream.ReadAsync($Buffer, $offset, $Count - $offset, $Token).GetAwaiter().GetResult()
        if ($n -le 0) {
            throw ("WAV stream ended before {0} was complete." -f $What)
        }
        $offset += $n
    }
}

function Get-ProcessSample {
    param([System.Diagnostics.Process]$Process)
    $Process.Refresh()
    return [pscustomobject]@{
        CpuSec              = $Process.TotalProcessorTime.TotalSeconds
        WorkingSetBytes     = [int64]$Process.WorkingSet64
        PeakWorkingSetBytes = [int64]$Process.PeakWorkingSet64
        PrivateBytes        = [int64]$Process.PrivateMemorySize64
    }
}

function Invoke-HealthRequest {
    param([System.Net.Http.HttpClient]$Client, [string]$Url, [int]$TimeoutMs)
    $cts = New-Object System.Threading.CancellationTokenSource
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        $cts.CancelAfter($TimeoutMs)
        $resp = $Client.GetAsync($Url, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead, $cts.Token).GetAwaiter().GetResult()
        try {
            $body = $resp.Content.ReadAsStringAsync().GetAwaiter().GetResult()
            $status = [int]$resp.StatusCode
            $healthy = $false
            $jsonStatus = ''
            if ($status -eq 200) {
                try {
                    $parsed = $body | ConvertFrom-Json
                    if ($null -ne $parsed.PSObject.Properties['status']) {
                        $jsonStatus = [string]$parsed.status
                        $healthy = ($jsonStatus -eq 'healthy')
                    }
                } catch {
                    $jsonStatus = ''
                }
            }
            return [pscustomobject]@{
                Ok         = $healthy
                Status     = $status
                Body       = $body
                JsonStatus = $jsonStatus
                DurationMs = [Math]::Round($sw.Elapsed.TotalMilliseconds, 1)
                Error      = ''
            }
        } finally {
            $resp.Dispose()
        }
    } catch {
        $errMsg = $_.Exception.Message
        if ($cts.IsCancellationRequested) { $errMsg = "request timed out after $TimeoutMs ms" }
        return [pscustomobject]@{
            Ok         = $false
            Status     = $null
            Body       = ''
            JsonStatus = ''
            DurationMs = [Math]::Round($sw.Elapsed.TotalMilliseconds, 1)
            Error      = $errMsg
        }
    } finally {
        $cts.Dispose()
        $sw.Stop()
    }
}

function Invoke-VoiceProbe {
    param(
        [string]$Id,
        [string]$Language,
        [string]$Voice,
        [string]$ConfigPath,
        [string]$VoicePath,
        [string]$Text,
        [string]$EngineRoot,
        [string]$ExePath,
        [string]$OutputRoot,
        [int]$StartupTimeoutSec,
        [int]$RequestTimeoutSec
    )

    $rawPath = Join-Path $OutputRoot ("{0}.raw.wav" -f $Id)
    $playablePath = Join-Path $OutputRoot ("{0}.wav" -f $Id)
    $stdoutPath = Join-Path $OutputRoot ("{0}.server.stdout.log" -f $Id)
    $stderrPath = Join-Path $OutputRoot ("{0}.server.stderr.log" -f $Id)
    $cacheRoot = Join-Path (Join-Path $OutputRoot 'cache') $Id
    $homeDir = Join-Path $cacheRoot 'home'
    $hfHome = Join-Path $cacheRoot 'hf'
    $hfHubCache = Join-Path $hfHome 'hub'
    $xdgCache = Join-Path $cacheRoot 'xdg'

    $result = [ordered]@{
        Id                           = $Id
        Language                     = $Language
        Voice                        = $Voice
        ConfigPath                   = $ConfigPath
        VoicePath                    = $VoicePath
        Text                         = $Text
        Arguments                    = @()
        WorkingDirectory             = $EngineRoot
        Port                         = $null
        Pid                          = $null
        IsolatedCacheRoot            = $cacheRoot
        IsolatedCacheEnvironment     = [ordered]@{}
        IsolatedCacheWasEmptyAtStart = $false
        IsolatedCacheFilesAfterRun   = @()
        Health                       = $null
        StartupMs                    = $null
        Http                         = $null
        Timing                       = $null
        Wav                          = $null
        Audio                        = $null
        Cpu                          = $null
        Memory                       = $null
        Artifacts                    = [ordered]@{
            RawWav       = $rawPath
            PlayableWav  = $playablePath
            ServerStdout = $stdoutPath
            ServerStderr = $stderrPath
        }
        Playback                     = $null
        CleanupErrors                = @()
        Errors                       = @()
    }

    $errors = New-Object System.Collections.Generic.List[string]
    $cleanupErrors = New-Object System.Collections.Generic.List[string]
    $proc = $null
    $started = $false
    $outTask = $null
    $errTask = $null
    $client = $null
    $handler = $null
    $response = $null
    $request = $null
    $cts = $null
    $stream = $null
    $rawStream = $null
    $pre = $null
    $post = $null
    $swStart = $null

    try {
        [void](New-Item -ItemType Directory -Force -Path $homeDir, $hfHubCache, $xdgCache)
        $existingCache = @(Get-ChildItem -LiteralPath $cacheRoot -Recurse -File -Force)
        if ($existingCache.Count -gt 0) {
            throw ("Isolated cache is not empty before start: {0}" -f $cacheRoot)
        }
        $result.IsolatedCacheWasEmptyAtStart = $true

        $tcp = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
        $tcp.Start()
        try {
            $port = ([System.Net.IPEndPoint]$tcp.LocalEndpoint).Port
        } finally {
            $tcp.Stop()
        }
        $result.Port = $port

        $argList = @('serve', '--host', '127.0.0.1', '--port', [string]$port, '--config', $ConfigPath, '--default-voice', $VoicePath)
        $result.Arguments = $argList

        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $ExePath
        $psi.WorkingDirectory = $EngineRoot
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
        $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8
        if ($null -ne $psi.GetType().GetProperty('ArgumentList')) {
            foreach ($a in $argList) { $psi.ArgumentList.Add($a) }
        } else {
            $psi.Arguments = ConvertTo-CommandLine -Arguments $argList
        }

        $envMap = [ordered]@{
            HF_HOME               = $hfHome
            HF_HUB_CACHE          = $hfHubCache
            HUGGINGFACE_HUB_CACHE = $hfHubCache
            XDG_CACHE_HOME        = $xdgCache
            HOME                  = $homeDir
            USERPROFILE           = $homeDir
            HF_HUB_OFFLINE        = '1'
        }
        foreach ($key in $envMap.Keys) {
            Set-ChildEnvironment -StartInfo $psi -Name $key -Value ([string]$envMap[$key])
        }
        $result.IsolatedCacheEnvironment = $envMap

        $proc = New-Object System.Diagnostics.Process
        $proc.StartInfo = $psi
        $swStart = [System.Diagnostics.Stopwatch]::StartNew()
        try {
            [void]$proc.Start()
        } catch {
            throw ("Could not start {0}: {1}" -f $ExePath, $_.Exception.Message)
        }
        $started = $true
        $result.Pid = $proc.Id
        $outTask = $proc.StandardOutput.ReadToEndAsync()
        $errTask = $proc.StandardError.ReadToEndAsync()

        $handler = [System.Net.Http.HttpClientHandler]::new()
        $handler.UseProxy = $false
        $handler.AllowAutoRedirect = $false
        $handler.UseCookies = $false
        $client = [System.Net.Http.HttpClient]::new($handler)
        $client.Timeout = [System.Threading.Timeout]::InfiniteTimeSpan

        $healthUrl = "http://127.0.0.1:{0}/health" -f $port
        $attempts = 0
        $healthy = $false
        $lastHealth = $null
        while (-not $healthy) {
            if ($proc.HasExited) {
                throw ("Server exited before /health became ready (exit code {0})." -f $proc.ExitCode)
            }
            $attempts++
            $lastHealth = Invoke-HealthRequest -Client $client -Url $healthUrl -TimeoutMs 2000
            if ($lastHealth.Ok) {
                $healthy = $true
                break
            }
            if ($swStart.Elapsed.TotalSeconds -ge $StartupTimeoutSec) {
                break
            }
            Start-Sleep -Milliseconds 200
        }
        if (-not $healthy) {
            $detail = 'no response'
            if ($null -ne $lastHealth) {
                if ($null -ne $lastHealth.Status) {
                    $detail = "last HTTP {0}, body '{1}'" -f $lastHealth.Status, $lastHealth.Body
                } elseif ($lastHealth.Error) {
                    $detail = "last error: {0}" -f $lastHealth.Error
                }
            }
            throw ("Server did not become healthy within {0} s ({1})." -f $StartupTimeoutSec, $detail)
        }
        $result.StartupMs = [Math]::Round($swStart.Elapsed.TotalMilliseconds, 1)
        $swStart.Stop()
        $result.Health = [ordered]@{
            Url            = $healthUrl
            StatusCode     = $lastHealth.Status
            Body           = $lastHealth.Body
            JsonStatus     = $lastHealth.JsonStatus
            Attempts       = $attempts
            LastLatencyMs  = $lastHealth.DurationMs
        }

        $proc.Refresh()
        if ($proc.HasExited) {
            throw ("Server process exited right after /health (exit code {0})." -f $proc.ExitCode)
        }
        $pre = Get-ProcessSample -Process $proc
        $peakWs = [Math]::Max([int64]$pre.WorkingSetBytes, [int64]$pre.PeakWorkingSetBytes)
        $peakPriv = [int64]$pre.PrivateBytes

        $ttsUrl = "http://127.0.0.1:{0}/tts" -f $port
        $formBody = 'text=' + [Uri]::EscapeDataString($Text)
        $bodyBytes = [System.Text.Encoding]::UTF8.GetBytes($formBody)
        $content = [System.Net.Http.ByteArrayContent]::new($bodyBytes)
        $content.Headers.ContentType = [System.Net.Http.Headers.MediaTypeHeaderValue]::new('application/x-www-form-urlencoded')
        $request = [System.Net.Http.HttpRequestMessage]::new([System.Net.Http.HttpMethod]::Post, $ttsUrl)
        $request.Content = $content
        $cts = [System.Threading.CancellationTokenSource]::new()
        $cts.CancelAfter([TimeSpan]::FromSeconds($RequestTimeoutSec))

        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        try {
            $response = $client.SendAsync($request, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead, $cts.Token).GetAwaiter().GetResult()
            $headersMs = $sw.Elapsed.TotalMilliseconds
            $statusCode = [int]$response.StatusCode
            $contentType = ''
            if ($null -ne $response.Content.Headers.ContentType) {
                $contentType = $response.Content.Headers.ContentType.ToString()
            }
            $contentLength = $response.Content.Headers.ContentLength
            $transferEncoding = @($response.Headers.TransferEncoding) -join ','
            $contentDisposition = ''
            if ($null -ne $response.Content.Headers.ContentDisposition) {
                $contentDisposition = $response.Content.Headers.ContentDisposition.ToString()
            }
            $result.Http = [ordered]@{
                Method                 = 'POST'
                Url                    = $ttsUrl
                StatusCode             = $statusCode
                ContentType            = $contentType
                ContentLength          = $contentLength
                TransferEncoding       = $transferEncoding
                ContentDisposition     = $contentDisposition
                RequestBodyUtf8Bytes   = $bodyBytes.Length
            }
            if ($statusCode -ne 200) {
                $errBody = $response.Content.ReadAsStringAsync().GetAwaiter().GetResult()
                if ($errBody.Length -gt 500) { $errBody = $errBody.Substring(0, 500) }
                throw ("POST /tts returned HTTP {0}: {1}" -f $statusCode, $errBody)
            }
            if ($contentType -notmatch '^audio/wav(?:\s*;|$)') {
                [void]$errors.Add(("Unexpected Content-Type '{0}' (expected audio/wav)." -f $contentType))
            }

            $stream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
            $rawStream = [System.IO.File]::Open($rawPath, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write, [System.IO.FileShare]::Read)

            $hdr = New-Object byte[] 12
            Read-ExactBytes -Stream $stream -Buffer $hdr -Count 12 -Token $cts.Token -What 'the RIFF header'
            $rawStream.Write($hdr, 0, 12)
            $riffId = [System.Text.Encoding]::ASCII.GetString($hdr, 0, 4)
            $waveId = [System.Text.Encoding]::ASCII.GetString($hdr, 8, 4)
            $riffDeclaredSize = [int64][BitConverter]::ToUInt32($hdr, 4)
            if ($riffId -ne 'RIFF') { throw ("WAV stream does not start with RIFF (got '{0}')." -f $riffId) }
            if ($waveId -ne 'WAVE') { throw ("WAV stream has no WAVE form (got '{0}')." -f $waveId) }

            $fmtSeen = $false
            $fmtChunkSize = 0
            $audioFormat = 0
            $channels = 0
            $sampleRate = 0
            $byteRate = 0
            $blockAlign = 0
            $bitsPerSample = 0
            $dataDeclaredBytes = [int64]0
            $dataSizeFieldOffset = [int64]0
            $otherChunks = New-Object System.Collections.Generic.List[string]
            $chunkHdr = New-Object byte[] 8
            $pad = New-Object byte[] 1
            $skipBuf = New-Object byte[] 4096

            while ($true) {
                Read-ExactBytes -Stream $stream -Buffer $chunkHdr -Count 8 -Token $cts.Token -What 'a WAV chunk header'
                $rawStream.Write($chunkHdr, 0, 8)
                $chunkId = [System.Text.Encoding]::ASCII.GetString($chunkHdr, 0, 4)
                $chunkSize = [int64][BitConverter]::ToUInt32($chunkHdr, 4)

                if ($chunkId -eq 'data') {
                    if (-not $fmtSeen) { throw 'WAV data chunk appears before fmt chunk.' }
                    $dataDeclaredBytes = $chunkSize
                    $dataSizeFieldOffset = $rawStream.Position - 4
                    break
                }

                if ($chunkId -eq 'fmt ') {
                    if ($chunkSize -lt 16 -or $chunkSize -gt 1024) {
                        throw ("Unsupported WAV fmt chunk size {0}." -f $chunkSize)
                    }
                    $fmtBytes = New-Object byte[] ([int]$chunkSize)
                    Read-ExactBytes -Stream $stream -Buffer $fmtBytes -Count ([int]$chunkSize) -Token $cts.Token -What 'the fmt chunk'
                    $rawStream.Write($fmtBytes, 0, $fmtBytes.Length)
                    $fmtChunkSize = [int]$chunkSize
                    $audioFormat = [int][BitConverter]::ToUInt16($fmtBytes, 0)
                    $channels = [int][BitConverter]::ToUInt16($fmtBytes, 2)
                    $sampleRate = [int64][BitConverter]::ToUInt32($fmtBytes, 4)
                    $byteRate = [int64][BitConverter]::ToUInt32($fmtBytes, 8)
                    $blockAlign = [int][BitConverter]::ToUInt16($fmtBytes, 12)
                    $bitsPerSample = [int][BitConverter]::ToUInt16($fmtBytes, 14)
                    $fmtSeen = $true
                    if (($chunkSize % 2) -eq 1) {
                        Read-ExactBytes -Stream $stream -Buffer $pad -Count 1 -Token $cts.Token -What 'the fmt pad byte'
                        $rawStream.Write($pad, 0, 1)
                    }
                    continue
                }

                [void]$otherChunks.Add(("{0} ({1} bytes)" -f $chunkId, $chunkSize))
                if ($chunkSize -gt 16777216) {
                    throw ("Unexpected non-audio chunk '{0}' with {1} bytes before data." -f $chunkId, $chunkSize)
                }
                $remaining = $chunkSize
                while ($remaining -gt 0) {
                    $want = [int][Math]::Min([int64]$skipBuf.Length, $remaining)
                    Read-ExactBytes -Stream $stream -Buffer $skipBuf -Count $want -Token $cts.Token -What ("chunk '{0}'" -f $chunkId)
                    $rawStream.Write($skipBuf, 0, $want)
                    $remaining -= $want
                }
                if (($chunkSize % 2) -eq 1) {
                    Read-ExactBytes -Stream $stream -Buffer $pad -Count 1 -Token $cts.Token -What 'a chunk pad byte'
                    $rawStream.Write($pad, 0, 1)
                }
                if ($rawStream.Position -gt 16777216) {
                    throw 'WAV header before data exceeds 16 MiB.'
                }
            }

            $headerBytesLength = [int64]$rawStream.Position
            $pcmBuf = New-Object byte[] 65536
            $firstPcmMs = $null
            $firstNonSilentMs = $null
            $nonSilentFound = $false
            $actualDataBytes = [int64]0
            $memSw = [System.Diagnostics.Stopwatch]::StartNew()

            while ($true) {
                $n = $stream.ReadAsync($pcmBuf, 0, $pcmBuf.Length, $cts.Token).GetAwaiter().GetResult()
                if ($n -le 0) { break }
                $arrivalMs = $sw.Elapsed.TotalMilliseconds
                if ($null -eq $firstPcmMs) { $firstPcmMs = $arrivalMs }
                if (-not $nonSilentFound) {
                    for ($i = 0; $i -lt $n; $i++) {
                        if ($pcmBuf[$i] -ne 0) {
                            $nonSilentFound = $true
                            $firstNonSilentMs = $arrivalMs
                            break
                        }
                    }
                }
                $rawStream.Write($pcmBuf, 0, $n)
                $actualDataBytes += $n

                if ($memSw.ElapsedMilliseconds -ge 100) {
                    try {
                        $proc.Refresh()
                        $wsNow = [int64]$proc.WorkingSet64
                        $peakNow = [int64]$proc.PeakWorkingSet64
                        $privNow = [int64]$proc.PrivateMemorySize64
                        if ($wsNow -gt $peakWs) { $peakWs = $wsNow }
                        if ($peakNow -gt $peakWs) { $peakWs = $peakNow }
                        if ($privNow -gt $peakPriv) { $peakPriv = $privNow }
                    } catch {
                        # Sampling is best effort; final metric read below reports failures.
                    }
                    $memSw.Restart()
                }
            }
            $totalMs = $sw.Elapsed.TotalMilliseconds
            $memSw.Stop()

            try {
                $post = Get-ProcessSample -Process $proc
            } catch {
                [void]$errors.Add(("Could not read server CPU/RAM after the request: {0}" -f $_.Exception.Message))
            }
            try {
                $proc.Refresh()
                if ($proc.HasExited) {
                    [void]$errors.Add(("Server process exited during or after the request (exit code {0})." -f $proc.ExitCode))
                }
            } catch {
                [void]$errors.Add(("Could not query server process state after the request: {0}" -f $_.Exception.Message))
            }

            if ($null -eq $firstPcmMs) { throw 'WAV stream contained no PCM bytes.' }

            $frames = $null
            $durationSec = $null
            if (($actualDataBytes % 2) -ne 0) {
                [void]$errors.Add(("PCM payload has {0} bytes, not a multiple of the 2-byte frame size." -f $actualDataBytes))
            } else {
                $frames = [int64]($actualDataBytes / 2)
                if ($sampleRate -gt 0) { $durationSec = $frames / [double]$sampleRate }
            }
            if ($audioFormat -ne 1) { [void]$errors.Add(("WAV audio format is {0}, expected 1 (PCM)." -f $audioFormat)) }
            if ($channels -ne 1) { [void]$errors.Add(("WAV channels is {0}, expected 1 (mono)." -f $channels)) }
            if ($sampleRate -ne 24000) { [void]$errors.Add(("WAV sample rate is {0}, expected 24000 Hz." -f $sampleRate)) }
            if ($bitsPerSample -ne 16) { [void]$errors.Add(("WAV bits per sample is {0}, expected 16." -f $bitsPerSample)) }
            if ($blockAlign -ne 2) { [void]$errors.Add(("WAV block align is {0}, expected 2." -f $blockAlign)) }
            if ($byteRate -ne 48000) { [void]$errors.Add(("WAV byte rate is {0}, expected 48000." -f $byteRate)) }
            if ($actualDataBytes -le 0) { [void]$errors.Add('WAV data chunk is empty.') }
            if (-not $nonSilentFound) { [void]$errors.Add('All PCM samples are zero (silence).') }

            # Close raw WAV before copying and patching its header for playback.
            $rawStream.Dispose()
            $rawStream = $null

            $headerHex = ''
            $hexLen = [int][Math]::Min($headerBytesLength, [int64]256)
            if ($hexLen -gt 0) {
                $hdrRead = New-Object byte[] $hexLen
                $hfs = [System.IO.File]::OpenRead($rawPath)
                try {
                    $hdrGot = 0
                    while ($hdrGot -lt $hexLen) {
                        $r = $hfs.Read($hdrRead, $hdrGot, $hexLen - $hdrGot)
                        if ($r -le 0) { break }
                        $hdrGot += $r
                    }
                } finally {
                    $hfs.Dispose()
                }
                $headerHex = [BitConverter]::ToString($hdrRead, 0, $hdrGot).Replace('-', '').ToLowerInvariant()
            }

            if ($actualDataBytes -le ([int64][uint32]::MaxValue - 36)) {
                Copy-Item -LiteralPath $rawPath -Destination $playablePath -Force
                $fix = [System.IO.File]::Open($playablePath, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
                try {
                    $riffSizeBytes = [BitConverter]::GetBytes([uint32](36 + $actualDataBytes))
                    $dataSizeBytes = [BitConverter]::GetBytes([uint32]$actualDataBytes)
                    $fix.Position = 4
                    $fix.Write($riffSizeBytes, 0, 4)
                    $fix.Position = $dataSizeFieldOffset
                    $fix.Write($dataSizeBytes, 0, 4)
                    $fix.Flush()
                } finally {
                    $fix.Dispose()
                }
            } else {
                [void]$errors.Add('PCM data too large to fit WAV 32-bit size fields; playable WAV was not written.')
            }

            $result.Timing = [ordered]@{
                HeadersMs             = [Math]::Round($headersMs, 1)
                FirstPcmBytesMs       = [Math]::Round($firstPcmMs, 1)
                FirstNonSilentPcmMs   = $(if ($null -ne $firstNonSilentMs) { [Math]::Round($firstNonSilentMs, 1) } else { $null })
                TotalRequestMs        = [Math]::Round($totalMs, 1)
            }
            $result.Wav = [ordered]@{
                RiffDeclaredSizeBytes  = $riffDeclaredSize
                HeaderBytes            = $headerBytesLength
                DataChunkOffset        = $headerBytesLength
                DataSizeFieldOffset    = $dataSizeFieldOffset
                FmtChunkSize           = $fmtChunkSize
                AudioFormat            = $audioFormat
                Channels               = $channels
                SampleRate             = $sampleRate
                ByteRate               = $byteRate
                BlockAlign             = $blockAlign
                BitsPerSample          = $bitsPerSample
                DataDeclaredBytes      = $dataDeclaredBytes
                DataActualBytes        = $actualDataBytes
                DataLengthMatchesActual = ($dataDeclaredBytes -eq $actualDataBytes)
                OtherHeaderChunks      = @($otherChunks.ToArray())
                HeaderHexPrefix        = $headerHex
            }
            $result.Audio = [ordered]@{
                Frames                 = $frames
                DurationSeconds        = $(if ($null -ne $durationSec) { [Math]::Round([double]$durationSec, 3) } else { $null })
                NonSilentPcmFound      = $nonSilentFound
            }

            if ($null -ne $post) {
                if ($post.WorkingSetBytes -gt $peakWs) { $peakWs = [int64]$post.WorkingSetBytes }
                if ($post.PeakWorkingSetBytes -gt $peakWs) { $peakWs = [int64]$post.PeakWorkingSetBytes }
                if ($post.PrivateBytes -gt $peakPriv) { $peakPriv = [int64]$post.PrivateBytes }

                $requestCpuSec = [Math]::Max(0.0, $post.CpuSec - $pre.CpuSec)
                $wallSec = $totalMs / 1000.0
                $avgCores = $null
                $avgMachinePct = $null
                if ($wallSec -gt 0) {
                    $avgCores = $requestCpuSec / $wallSec
                    $avgMachinePct = 100.0 * $requestCpuSec / ($wallSec * [Environment]::ProcessorCount)
                }
                $result.Cpu = [ordered]@{
                    CpuBeforeRequestSec       = [Math]::Round($pre.CpuSec, 3)
                    CpuAfterRequestSec        = [Math]::Round($post.CpuSec, 3)
                    CpuRequestSec             = [Math]::Round($requestCpuSec, 3)
                    CpuProcessTotalSec        = [Math]::Round($post.CpuSec, 3)
                    AvgCoresDuringRequest     = $(if ($null -ne $avgCores) { [Math]::Round([double]$avgCores, 2) } else { $null })
                    AvgPercentOfAllCpus       = $(if ($null -ne $avgMachinePct) { [Math]::Round([double]$avgMachinePct, 1) } else { $null })
                    LogicalProcessors         = [Environment]::ProcessorCount
                }
                $result.Memory = [ordered]@{
                    WorkingSetBeforeBytes   = [int64]$pre.WorkingSetBytes
                    WorkingSetAfterBytes    = [int64]$post.WorkingSetBytes
                    PeakWorkingSetBytes     = [int64]$peakWs
                    PrivateBeforeBytes      = [int64]$pre.PrivateBytes
                    PrivateAfterBytes       = [int64]$post.PrivateBytes
                    PeakPrivateObservedBytes = [int64]$peakPriv
                }
            }
        } catch {
            if ($cts.IsCancellationRequested) {
                throw ("POST /tts timed out after {0} s." -f $RequestTimeoutSec)
            }
            throw
        } finally {
            $sw.Stop()
        }
    } catch {
        [void]$errors.Add($_.Exception.Message)
    } finally {
        if ($null -ne $rawStream) {
            try { $rawStream.Dispose() } catch { }
            $rawStream = $null
        }
        if ($null -ne $stream) {
            try { $stream.Dispose() } catch { }
            $stream = $null
        }
        if ($null -ne $request) {
            try { $request.Dispose() } catch { }
            $request = $null
        }
        if ($null -ne $response) {
            try { $response.Dispose() } catch { }
            $response = $null
        }
        if ($null -ne $cts) {
            try { $cts.Dispose() } catch { }
            $cts = $null
        }

        if ($started -and $null -ne $proc) {
            try {
                $proc.Refresh()
                if (-not $proc.HasExited) {
                    $proc.Kill()
                    if (-not $proc.WaitForExit(5000)) {
                        [void]$cleanupErrors.Add(("Server process {0} did not exit within 5 s after Kill()." -f $proc.Id))
                    }
                }
            } catch {
                $stillAlive = $false
                try {
                    $proc.Refresh()
                    $stillAlive = -not $proc.HasExited
                } catch {
                    $stillAlive = $true
                }
                if ($stillAlive) {
                    [void]$cleanupErrors.Add(("Could not terminate server process: {0}" -f $_.Exception.Message))
                }
            }

            $stdoutText = ''
            $stderrText = ''
            if ($null -ne $outTask) {
                try {
                    if ($outTask.Wait(2000)) {
                        $stdoutText = $outTask.Result
                    } else {
                        [void]$cleanupErrors.Add('Server stdout reader did not finish within 2 s.')
                    }
                } catch {
                    [void]$cleanupErrors.Add(("Server stdout reader failed: {0}" -f $_.Exception.Message))
                }
            }
            if ($null -ne $errTask) {
                try {
                    if ($errTask.Wait(2000)) {
                        $stderrText = $errTask.Result
                    } else {
                        [void]$cleanupErrors.Add('Server stderr reader did not finish within 2 s.')
                    }
                } catch {
                    [void]$cleanupErrors.Add(("Server stderr reader failed: {0}" -f $_.Exception.Message))
                }
            }
            try {
                [System.IO.File]::WriteAllText($stdoutPath, $stdoutText, [System.Text.UTF8Encoding]::new($false))
            } catch {
                [void]$cleanupErrors.Add(("Could not write server stdout log: {0}" -f $_.Exception.Message))
            }
            try {
                [System.IO.File]::WriteAllText($stderrPath, $stderrText, [System.Text.UTF8Encoding]::new($false))
            } catch {
                [void]$cleanupErrors.Add(("Could not write server stderr log: {0}" -f $_.Exception.Message))
            }
        }

        if ($null -ne $client) {
            try { $client.Dispose() } catch { }
            $client = $null
        }
        if ($null -ne $handler) {
            try { $handler.Dispose() } catch { }
            $handler = $null
        }
        if ($null -ne $proc) {
            try { $proc.Dispose() } catch { }
            $proc = $null
        }
        foreach ($ce in $cleanupErrors) { [void]$errors.Add(("Cleanup: {0}" -f $ce)) }
        $result.CleanupErrors = @($cleanupErrors.ToArray())
        $result.Errors = @($errors.ToArray())
    }

    return [pscustomobject]$result
}

function Write-ProbeSummary {
    param($Result)
    Write-Host ''
    Write-Host ("=== [{0}] {1}/{2} ===" -f $Result.Id, $Result.Language, $Result.Voice)
    if ($null -ne $Result.Health) {
        Write-Host ("  health      : HTTP {0} {1} after startup {2:N1} ms (last check {3:N1} ms, attempts {4})" -f $Result.Health.StatusCode, $Result.Health.Body, $Result.StartupMs, $Result.Health.LastLatencyMs, $Result.Health.Attempts)
    }
    if ($null -ne $Result.Http) {
        Write-Host ("  http        : HTTP {0}, Content-Type '{1}', Transfer-Encoding '{2}', Content-Length {3}" -f $Result.Http.StatusCode, $Result.Http.ContentType, $Result.Http.TransferEncoding, $Result.Http.ContentLength)
    }
    if ($null -ne $Result.Wav) {
        $w = $Result.Wav
        $decl = 'actual'
        if (-not $w.DataLengthMatchesActual) { $decl = 'stream placeholder/unknown length' }
        Write-Host ("  wav         : {0} Hz, {1} ch, {2} bit, fmt {3} B, header {4} B; data declared {5} B, actual {6} B ({7})" -f $w.SampleRate, $w.Channels, $w.BitsPerSample, $w.FmtChunkSize, $w.HeaderBytes, $w.DataDeclaredBytes, $w.DataActualBytes, $decl)
    }
    if ($null -ne $Result.Audio) {
        Write-Host ("  audio       : {0} frames, {1} s, non-silent PCM: {2}" -f $Result.Audio.Frames, $Result.Audio.DurationSeconds, $Result.Audio.NonSilentPcmFound)
    }
    if ($null -ne $Result.Timing) {
        $firstSound = 'n/a'
        if ($null -ne $Result.Timing.FirstNonSilentPcmMs) { $firstSound = ("{0:N1} ms" -f $Result.Timing.FirstNonSilentPcmMs) }
        Write-Host ("  timing      : headers {0:N1} ms, first PCM bytes {1:N1} ms, first non-silent PCM {2}, total {3:N1} ms" -f $Result.Timing.HeadersMs, $Result.Timing.FirstPcmBytesMs, $firstSound, $Result.Timing.TotalRequestMs)
    }
    if ($null -ne $Result.Cpu) {
        Write-Host ("  cpu         : request {0:N3} s, process total {1:N3} s, avg {2:N2} cores ({3:N1}% of {4} logical CPUs)" -f $Result.Cpu.CpuRequestSec, $Result.Cpu.CpuProcessTotalSec, $Result.Cpu.AvgCoresDuringRequest, $Result.Cpu.AvgPercentOfAllCpus, $Result.Cpu.LogicalProcessors)
    }
    if ($null -ne $Result.Memory) {
        $m = $Result.Memory
        Write-Host ("  ram         : working set {0:N1} -> {1:N1} MiB, peak {2:N1} MiB; private {3:N1} -> {4:N1} MiB, peak observed {5:N1} MiB" -f ($m.WorkingSetBeforeBytes / 1MB), ($m.WorkingSetAfterBytes / 1MB), ($m.PeakWorkingSetBytes / 1MB), ($m.PrivateBeforeBytes / 1MB), ($m.PrivateAfterBytes / 1MB), ($m.PeakPrivateObservedBytes / 1MB))
    }
    if ($null -ne $Result.Playback) {
        $pb = 'off'
        if ($Result.Playback.Requested) {
            if ($Result.Playback.Succeeded) { $pb = 'played via default Windows output device (SoundPlayer)' }
            else { $pb = ("failed: {0}" -f $Result.Playback.Error) }
        }
        Write-Host ("  playback    : {0}" -f $pb)
    }
    if ($null -ne $Result.Artifacts -and $null -ne $Result.Artifacts.RawWav) {
        Write-Host ("  artifacts   : {0} ; {1}" -f $Result.Artifacts.RawWav, $Result.Artifacts.PlayableWav)
        Write-Host ("  server logs : {0} ; {1}" -f $Result.Artifacts.ServerStdout, $Result.Artifacts.ServerStderr)
    }
    $errs = @($Result.Errors)
    if ($errs.Count -gt 0) {
        foreach ($e in $errs) { Write-Host ("  ERROR       : {0}" -f $e) }
    } else {
        Write-Host '  result      : OK'
    }
}

try {
    Write-Host '=== TTS probe (voice_roadmap.md, step 1) ==='
    Write-Host 'OFFLINE PREREQUISITE (operator): block network access for pocket-tts.exe externally'
    Write-Host '(firewall or network). This script downloads nothing and changes no firewall, proxy,'
    Write-Host 'DNS or other network settings. It only connects to 127.0.0.1. A fresh cache is'
    Write-Host 'injected into the child; HF_HUB_OFFLINE=1 is an extra guard, not offline proof.'
    Write-Host ''

    if ($StartupTimeoutSec -lt 1) { throw '-StartupTimeoutSec must be at least 1.' }
    if ($RequestTimeoutSec -lt 1) { throw '-RequestTimeoutSec must be at least 1.' }
    if (-not (Test-Path -LiteralPath $EngineDir -PathType Container)) {
        throw ("EngineDir not found or not a directory: {0}" -f $EngineDir)
    }
    $engineRoot = (Resolve-Path -LiteralPath $EngineDir).Path
    if ($engineRoot.Length -gt 3) { $engineRoot = $engineRoot.TrimEnd('\') }
    $exePath = Join-Path $engineRoot 'pocket-tts.exe'
    $configRoot = Join-Path $engineRoot 'config'
    $languagesRoot = Join-Path $engineRoot 'languages'
    if (-not (Test-Path -LiteralPath $configRoot -PathType Container)) { throw ("config directory not found in EngineDir: {0}" -f $configRoot) }
    if (-not (Test-Path -LiteralPath $languagesRoot -PathType Container)) { throw ("languages directory not found in EngineDir: {0}" -f $languagesRoot) }

    $englishVoiceList = @($EnglishVoices -split '\s*,\s*' | Where-Object { $_ -ne '' })
    if ($englishVoiceList.Count -ne 2) {
        throw ("-EnglishVoices needs exactly two comma-separated names; got '{0}'." -f $EnglishVoices)
    }
    foreach ($v in @($englishVoiceList + $GermanVoice)) {
        if ($v -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]*$') {
            throw ("Invalid voice name '{0}' (allowed: letters, digits, '.', '_', '-')." -f $v)
        }
    }
    if ($englishVoiceList[0] -eq $englishVoiceList[1]) {
        throw '-EnglishVoices must name two different voices.'
    }

    Test-ProvidedFile -Path $exePath -Label 'Engine executable'
    Test-ProvidedFile -Path (Join-Path $configRoot 'english.yaml') -Label 'English config'
    Test-ProvidedFile -Path (Join-Path $configRoot 'german.yaml') -Label 'German config'

    $langFiles = @(
        @{ Language = 'english'; Voices = $englishVoiceList },
        @{ Language = 'german'; Voices = @($GermanVoice) }
    )
    foreach ($lf in $langFiles) {
        $lang = $lf.Language
        $langDir = Join-Path $languagesRoot $lang
        Test-ProvidedFile -Path (Join-Path $langDir 'model.safetensors') -Label ("{0} model" -f $lang)
        Test-ProvidedFile -Path (Join-Path $langDir 'tokenizer.json') -Label ("{0} tokenizer" -f $lang)
        foreach ($v in $lf.Voices) {
            Test-ProvidedFile -Path (Join-Path $langDir ("embeddings\{0}.safetensors" -f $v)) -Label ("{0} voice '{1}'" -f $lang, $v)
        }
    }

    $englishConfigPath = Join-Path $configRoot 'english.yaml'
    $germanConfigPath = Join-Path $configRoot 'german.yaml'
    $englishConfig = Test-Config -ConfigPath $englishConfigPath -Label 'english' -EngineRoot $engineRoot
    $germanConfig = Test-Config -ConfigPath $germanConfigPath -Label 'german' -EngineRoot $engineRoot

    if ([string]::IsNullOrWhiteSpace($OutputDir)) {
        $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
        $OutputDir = Join-Path ([System.IO.Path]::GetTempPath()) ("tts-probe-{0}-{1}" -f $stamp, $PID)
    }
    $outputRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)
    if (Test-Path -LiteralPath $outputRoot) {
        if (-not (Test-Path -LiteralPath $outputRoot -PathType Container)) {
            throw ("OutputDir exists and is not a directory: {0}" -f $outputRoot)
        }
        $existing = @(Get-ChildItem -LiteralPath $outputRoot -Force)
        if ($existing.Count -gt 0) {
            throw ("OutputDir must be new or empty: {0}" -f $outputRoot)
        }
    } else {
        [void](New-Item -ItemType Directory -Force -Path $outputRoot)
    }

    $exeItem = Get-Item -LiteralPath $exePath
    $exeSha256 = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
    $exeVersion = [string]$exeItem.VersionInfo.FileVersion
    if ([string]::IsNullOrWhiteSpace($exeVersion)) { $exeVersion = [string]$exeItem.VersionInfo.ProductVersion }

    $startedAt = (Get-Date).ToString('o')
    Write-Host ("Engine        : {0}" -f $exePath)
    Write-Host ("Engine SHA256 : {0} (version '{1}')" -f $exeSha256, $exeVersion)
    Write-Host ("Working dir   : {0}" -f $engineRoot)
    Write-Host ("Output dir    : {0}" -f $outputRoot)
    Write-Host ("Voices        : english={0}; german={1}" -f ($englishVoiceList -join ','), $GermanVoice)

    $oe = [string][char]0x00F6
    $ue = [string][char]0x00FC
    $englishText = "Hello world. I am Kyutai's Pocket TTS."
    $germanText = "Hallo Welt. Ich bin Pocket TTS von Kyutai. Sch${oe}n, dass du zuh${ue}rst."

    $scenarios = @(
        [pscustomobject]@{ Id = "english-$($englishVoiceList[0])"; Language = 'english'; Voice = $englishVoiceList[0]; ConfigPath = $englishConfig.Path; VoicePath = (Join-Path $languagesRoot "english\embeddings\$($englishVoiceList[0]).safetensors"); Text = $englishText },
        [pscustomobject]@{ Id = "english-$($englishVoiceList[1])"; Language = 'english'; Voice = $englishVoiceList[1]; ConfigPath = $englishConfig.Path; VoicePath = (Join-Path $languagesRoot "english\embeddings\$($englishVoiceList[1]).safetensors"); Text = $englishText },
        [pscustomobject]@{ Id = "german-$GermanVoice"; Language = 'german'; Voice = $GermanVoice; ConfigPath = $germanConfig.Path; VoicePath = (Join-Path $languagesRoot "german\embeddings\$GermanVoice.safetensors"); Text = $germanText }
    )

    $results = New-Object System.Collections.Generic.List[object]
    foreach ($sc in $scenarios) {
        $result = $null
        try {
            $result = Invoke-VoiceProbe -Id $sc.Id -Language $sc.Language -Voice $sc.Voice -ConfigPath $sc.ConfigPath -VoicePath $sc.VoicePath -Text $sc.Text -EngineRoot $engineRoot -ExePath $exePath -OutputRoot $outputRoot -StartupTimeoutSec $StartupTimeoutSec -RequestTimeoutSec $RequestTimeoutSec
        } catch {
            $result = [pscustomobject]@{
                Id = $sc.Id; Language = $sc.Language; Voice = $sc.Voice; ConfigPath = $sc.ConfigPath; VoicePath = $sc.VoicePath; Text = $sc.Text
                Arguments = @(); WorkingDirectory = $engineRoot; Port = $null; Pid = $null; IsolatedCacheRoot = (Join-Path (Join-Path $outputRoot 'cache') $sc.Id)
                IsolatedCacheEnvironment = [ordered]@{}; IsolatedCacheWasEmptyAtStart = $false; IsolatedCacheFilesAfterRun = @()
                Health = $null; StartupMs = $null; Http = $null; Timing = $null; Wav = $null; Audio = $null; Cpu = $null; Memory = $null
                Artifacts = [ordered]@{ RawWav = (Join-Path $outputRoot ("{0}.raw.wav" -f $sc.Id)); PlayableWav = (Join-Path $outputRoot ("{0}.wav" -f $sc.Id)); ServerStdout = (Join-Path $outputRoot ("{0}.server.stdout.log" -f $sc.Id)); ServerStderr = (Join-Path $outputRoot ("{0}.server.stderr.log" -f $sc.Id)) }
                Playback = $null; CleanupErrors = @(); Errors = @(("Unexpected probe error: {0}" -f $_.Exception.Message))
            }
        }

        $cacheRoot = Join-Path (Join-Path $outputRoot 'cache') $sc.Id
        $cacheFiles = @()
        if (Test-Path -LiteralPath $cacheRoot -PathType Container) {
            $cacheFiles = @(Get-ChildItem -LiteralPath $cacheRoot -Recurse -File -Force | ForEach-Object {
                $_.FullName.Substring($cacheRoot.Length).TrimStart('\')
            })
        }
        $result.IsolatedCacheFilesAfterRun = @($cacheFiles)
        if ($cacheFiles.Count -gt 0) {
            $result.Errors = @($result.Errors) + @(("Isolated cache is not empty after run (possible download or cache write): {0}" -f ($cacheFiles -join ', ')))
        }

        $result.Playback = [ordered]@{ Requested = [bool]$PlayAudio; Succeeded = $false; Error = $null }
        if ($PlayAudio) {
            $playable = $result.Artifacts.PlayableWav
            if ($playable -and (Test-Path -LiteralPath $playable -PathType Leaf)) {
                try {
                    try { Add-Type -AssemblyName System -ErrorAction Stop } catch { }
                    $player = [System.Media.SoundPlayer]::new([string]$playable)
                    try {
                        $player.PlaySync()
                        $result.Playback.Succeeded = $true
                    } finally {
                        $player.Dispose()
                    }
                } catch {
                    $playErr = ("Audible playback failed: {0}" -f $_.Exception.Message)
                    $result.Playback.Error = $playErr
                    $result.Errors = @($result.Errors) + @($playErr)
                }
            } else {
                $playErr = 'Audible playback requested, but no playable WAV was produced.'
                $result.Playback.Error = $playErr
                $result.Errors = @($result.Errors) + @($playErr)
            }
        }

        [void]$results.Add($result)
        Write-ProbeSummary -Result $result
    }

    $record = [ordered]@{
        Probe           = 'tests/tts-probe.ps1 (voice_roadmap.md step 1)'
        StartedAt       = $startedAt
        CompletedAt     = (Get-Date).ToString('o')
        EngineDir       = $engineRoot
        EngineExe       = $exePath
        EngineExeSha256 = $exeSha256
        EngineVersion   = $exeVersion
        Host            = [ordered]@{
            PowerShell        = $PSVersionTable.PSVersion.ToString()
            OS                = [Environment]::OSVersion.VersionString
            LogicalProcessors = [Environment]::ProcessorCount
        }
        Parameters      = [ordered]@{
            EnglishVoices     = @($englishVoiceList)
            GermanVoice       = $GermanVoice
            StartupTimeoutSec = $StartupTimeoutSec
            RequestTimeoutSec = $RequestTimeoutSec
            PlayAudio         = [bool]$PlayAudio
            OutputDir         = $outputRoot
        }
        ExpectedAudio   = [ordered]@{
            Format        = 'PCM'
            Channels      = 1
            SampleRateHz  = 24000
            BitsPerSample = 16
            BlockAlign    = 2
            ByteRate      = 48000
            Note          = 'First sound timing is client-observed (first non-zero PCM sample) and excludes audio device latency.'
        }
        MetricNotes     = [ordered]@{
            StartupMs          = 'Process start until GET /health returned HTTP 200 with {"status":"healthy"}.'
            CpuRequestSec      = 'Server process CPU time (user+kernel, all threads) from after /health until the /tts stream ended.'
            CpuProcessTotalSec = 'Server process CPU time since process start, sampled just before shutdown.'
            WorkingSet         = 'Process working set before/after the /tts stream; PeakWorkingSetBytes is the OS peak for the whole process lifetime.'
            PeakPrivateObservedBytes = 'Maximum private bytes seen in the 100 ms samples and final read; not an OS peak counter.'
            WavDataDeclaredBytes = 'Data chunk size field as sent in the stream; pocket-tts streaming uses a large placeholder instead of the final size.'
        }
        OfflinePrerequisite = $offlineNote
        CacheIsolation  = 'Child-only HOME, USERPROFILE, HF_HOME, HF_HUB_CACHE, HUGGINGFACE_HUB_CACHE and XDG_CACHE_HOME point into an empty per-run directory. Parent environment is unchanged.'
        Configs         = @($englishConfig, $germanConfig)
        Results         = @($results.ToArray())
    }

    $jsonPath = Join-Path $outputRoot 'probe-result.json'
    $jsonText = $record | ConvertTo-Json -Depth 12
    [System.IO.File]::WriteAllText($jsonPath, $jsonText, [System.Text.UTF8Encoding]::new($false))

    $failures = New-Object System.Collections.Generic.List[string]
    foreach ($r in $results) {
        foreach ($e in @($r.Errors)) { [void]$failures.Add(("{0}: {1}" -f $r.Id, $e)) }
    }

    Write-Host ''
    Write-Host ("Result JSON   : {0}" -f $jsonPath)
    if ($failures.Count -gt 0) {
        Write-Host ("=== TTS PROBE FAILED ({0} problem(s)) ===" -f $failures.Count) -ForegroundColor Red
        foreach ($f in $failures) { Write-Host (" - {0}" -f $f) -ForegroundColor Red }
        exit 1
    }
    Write-Host '=== TTS PROBE PASSED (3 scenarios) ===' -ForegroundColor Green
    exit 0
} catch {
    Write-Host ("TTS PROBE SETUP ERROR: {0}" -f $_.Exception.Message) -ForegroundColor Red
    exit 1
}
