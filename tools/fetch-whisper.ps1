<#
.SYNOPSIS
  Sets up offline speech recognition (whisper.cpp + a model) for AURION. You run this yourself, once.

.DESCRIPTION
  Downloads the pinned whisper.cpp release and model over HTTPS to a temp folder, refuses to continue
  unless each file's size and SHA-256 match the pinned values below, then installs whisper-cli.exe, its
  DLLs and the model into %APPDATA%\dev.aurion.desktop\voice\. Nothing downloaded is ever executed.

  -VerifyOnly  checks the files already in the voice folder and downloads nothing.
  -Model       base.en (default, what AURION reads) or small.en (more accurate, bigger; see tools\README.md).

  Run:  powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-whisper.ps1
#>
[CmdletBinding()]
param(
    [ValidateSet('base.en', 'small.en')]
    [string]$Model = 'base.en',
    [switch]$VerifyOnly
)

Set-StrictMode -Version 2.0

# =====================================================================================================
# PINNED VALUES - the ONLY place URLs, sizes and hashes live. To bump a version, edit this block only.
# They are deliberately not parameters and not read from the environment.
# =====================================================================================================
$script:Pins = @{
    Zip    = @{
        Name   = 'whisper-bin-x64.zip'   # whisper.cpp release b5907
        Url    = 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip'
        Size   = 9168428
        Sha256 = 'ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b'
    }
    Models = @{
        'base.en'  = @{
            FileName = 'ggml-base.en.bin'
            Url      = 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin'
            Size     = 147964211
            Sha256   = 'a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002'
        }
        'small.en' = @{
            FileName = 'ggml-small.en.bin'
            Url      = 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en.bin'
            Size     = 487614201
            Sha256   = 'c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d'
        }
    }
}
# =====================================================================================================

$script:MaxExtractedBytes = 500MB   # zip-bomb guard on the uncompressed size of what we extract

function Get-DefaultVoiceDir {
    # AURION_VOICE_DIR exists so the self-test never touches the real folder.
    if ($env:AURION_VOICE_DIR) { return $env:AURION_VOICE_DIR }
    return (Join-Path $env:APPDATA 'dev.aurion.desktop\voice')
}

function Format-Size([long]$Bytes) {
    return ('{0:N0} bytes ({1:N1} MB)' -f $Bytes, ($Bytes / 1MB))
}

function Test-FileHash {
    # True only if the file exists and its size and SHA-256 both equal the expected values.
    # With -DeleteOnMismatch a file that exists but does not match is deleted.
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$ExpectedSha256,
        [Parameter(Mandatory)][long]$ExpectedSize,
        [switch]$DeleteOnMismatch
    )
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    $ok = $false
    $actualSize = (Get-Item -LiteralPath $Path).Length
    if ($actualSize -eq $ExpectedSize) {
        $actual = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
        $ok = ($actual -ieq $ExpectedSha256)
    }
    if (-not $ok -and $DeleteOnMismatch) {
        Remove-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    }
    return $ok
}

function Invoke-SecureDownload {
    # HTTPS only. Certificate checks stay on. The hash check afterwards is the real guarantee.
    param([Parameter(Mandatory)][string]$Url, [Parameter(Mandatory)][string]$OutFile)
    if (-not $Url.StartsWith('https://', [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing non-HTTPS url: $Url"
    }
    try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 } catch { }
    $old = $ProgressPreference
    $ProgressPreference = 'SilentlyContinue'   # progress bar makes Windows PowerShell 5.1 downloads very slow
    try {
        Invoke-WebRequest -Uri $Url -OutFile $OutFile -UseBasicParsing -MaximumRedirection 5
    } finally { $ProgressPreference = $old }
}

function Expand-WhisperZip {
    # Validates every entry first, then extracts only whisper-cli.exe and *.dll, flat, into StagingDir.
    # Throws (extracting nothing) on any unsafe entry path. Returns the extracted file names.
    param([Parameter(Mandatory)][string]$ZipPath, [Parameter(Mandatory)][string]$StagingDir)
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [System.IO.Compression.ZipFile]::OpenRead($ZipPath)
    try {
        foreach ($e in $zip.Entries) {
            $n = $e.FullName
            $segments = $n -split '[\\/]'
            if ($segments -contains '..' -or $n.StartsWith('/') -or $n.StartsWith('\') -or $n.Contains(':')) {
                throw "Unsafe path in archive, refusing the whole archive: $n"
            }
        }
        $wanted = @($zip.Entries | Where-Object {
                $_.Name -ne '' -and ($_.Name -ieq 'whisper-cli.exe' -or $_.Name -like '*.dll')
            })
        $names = @($wanted | ForEach-Object { $_.Name.ToLowerInvariant() })
        if ($names.Count -ne @($names | Select-Object -Unique).Count) { throw 'Archive has duplicate file names; refusing.' }
        if (-not ($names -contains 'whisper-cli.exe')) { throw 'Archive does not contain whisper-cli.exe.' }
        $total = 0L
        foreach ($e in $wanted) { $total += $e.Length }
        if ($total -gt $script:MaxExtractedBytes) { throw 'Archive expands to an unexpected size; refusing.' }

        New-Item -ItemType Directory -Path $StagingDir -Force | Out-Null
        foreach ($e in $wanted) {
            $dest = Join-Path $StagingDir $e.Name   # leaf name only, so it cannot leave StagingDir
            $in = $e.Open()
            try {
                $out = [IO.File]::Open($dest, [IO.FileMode]::CreateNew)
                try { $in.CopyTo($out) } finally { $out.Dispose() }
            } finally { $in.Dispose() }
        }
        return $wanted | ForEach-Object { $_.Name }
    } finally { $zip.Dispose() }
}

function Install-StagedFile {
    # Copy to a .part name inside the voice folder, then rename into place.
    param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$Dest)
    $part = $Dest + '.aurion-part'
    try {
        Copy-Item -LiteralPath $Source -Destination $part -Force
        Move-Item -LiteralPath $part -Destination $Dest -Force
    } finally {
        if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Force -ErrorAction SilentlyContinue }
    }
}

function Invoke-VerifyOnly {
    param([string]$VoiceDir, [hashtable]$ModelPin)
    $bad = 0
    $modelPath = Join-Path $VoiceDir $ModelPin.FileName
    if (-not (Test-Path -LiteralPath $modelPath)) {
        Write-Host "MISSING   $($ModelPin.FileName)"; $bad++
    } elseif (Test-FileHash -Path $modelPath -ExpectedSha256 $ModelPin.Sha256 -ExpectedSize $ModelPin.Size) {
        Write-Host "OK        $($ModelPin.FileName)  $(Format-Size $ModelPin.Size)  sha256 matches"
    } else {
        Write-Host "MISMATCH  $($ModelPin.FileName)  does not match the pinned size/SHA-256 (file left in place)"; $bad++
    }
    # The pinned hash covers the zip, not the files inside it, so the exe can only be checked for presence.
    $exe = Join-Path $VoiceDir 'whisper-cli.exe'
    if (Test-Path -LiteralPath $exe) {
        Write-Host "OK        whisper-cli.exe  $(Format-Size (Get-Item -LiteralPath $exe).Length)  present (its hash is not pinned; the zip's was checked at install)"
    } else {
        Write-Host 'MISSING   whisper-cli.exe'; $bad++
    }
    if ($bad -gt 0) { Write-Host "$bad problem(s). Run the script without -VerifyOnly to repair."; return 1 }
    Write-Host 'Voice files verified.'
    return 0
}

function Invoke-WhisperSetup {
    # Returns an exit code (0 ok, 1 failure). Pins and Downloader are injectable only so the self-test can
    # run on local fixtures; the script's own entry point always uses $script:Pins and Invoke-SecureDownload.
    param(
        [string]$Model = 'base.en',
        [switch]$VerifyOnly,
        [string]$VoiceDir = (Get-DefaultVoiceDir),
        [hashtable]$Pins = $script:Pins,
        [scriptblock]$Downloader = { param($Url, $OutFile) Invoke-SecureDownload -Url $Url -OutFile $OutFile }
    )
    $modelPin = $Pins.Models[$Model]
    $zipPin = $Pins.Zip
    Write-Host "Voice folder: $VoiceDir"

    if ($VerifyOnly) { return (Invoke-VerifyOnly -VoiceDir $VoiceDir -ModelPin $modelPin) }

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('aurion-whisper-dl-' + [guid]::NewGuid().ToString('N'))
    try {
        foreach ($u in @($zipPin.Url, $modelPin.Url)) {
            if (-not $u.StartsWith('https://', [StringComparison]::OrdinalIgnoreCase)) { throw "Refusing non-HTTPS url: $u" }
        }
        New-Item -ItemType Directory -Path $tmp -Force | Out-Null

        $zipFile = Join-Path $tmp $zipPin.Name
        Write-Host "Downloading $($zipPin.Name) (about $([math]::Round($zipPin.Size / 1MB, 1)) MB)..."
        & $Downloader $zipPin.Url $zipFile
        if (-not (Test-FileHash -Path $zipFile -ExpectedSha256 $zipPin.Sha256 -ExpectedSize $zipPin.Size -DeleteOnMismatch)) {
            throw "$($zipPin.Name) failed verification (size or SHA-256 differs from the pinned value). Download deleted; nothing was installed."
        }
        Write-Host "Verified  $($zipPin.Name)  $(Format-Size $zipPin.Size)"

        $modelFile = Join-Path $tmp $modelPin.FileName
        Write-Host "Downloading $($modelPin.FileName) (about $([math]::Round($modelPin.Size / 1MB, 1)) MB)..."
        & $Downloader $modelPin.Url $modelFile
        if (-not (Test-FileHash -Path $modelFile -ExpectedSha256 $modelPin.Sha256 -ExpectedSize $modelPin.Size -DeleteOnMismatch)) {
            throw "$($modelPin.FileName) failed verification (size or SHA-256 differs from the pinned value). Download deleted; nothing was installed."
        }
        Write-Host "Verified  $($modelPin.FileName)  $(Format-Size $modelPin.Size)"

        # Both downloads are verified; only now is the archive opened.
        $stage = Join-Path $tmp 'stage'
        $extracted = @(Expand-WhisperZip -ZipPath $zipFile -StagingDir $stage)

        New-Item -ItemType Directory -Path $VoiceDir -Force | Out-Null
        foreach ($name in $extracted) {
            Install-StagedFile -Source (Join-Path $stage $name) -Dest (Join-Path $VoiceDir $name)
            Write-Host "Installed $name  $(Format-Size (Get-Item -LiteralPath (Join-Path $VoiceDir $name)).Length)"
        }
        Install-StagedFile -Source $modelFile -Dest (Join-Path $VoiceDir $modelPin.FileName)
        Write-Host "Installed $($modelPin.FileName)  $(Format-Size (Get-Item -LiteralPath (Join-Path $VoiceDir $modelPin.FileName)).Length)"

        if ($Model -ne 'base.en') {
            Write-Host "Note: AURION currently reads ggml-base.en.bin only. $($modelPin.FileName) is installed next to it but is NOT used unless the app is configured for it."
        }
        Write-Host 'Voice is set up.'
        return 0
    } catch {
        Write-Host "ERROR: $($_.Exception.Message)" -ForegroundColor Red
        return 1
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue }
    }
}

# Main guard: skipped when dot-sourced (the self-test imports the functions above without downloading).
if ($MyInvocation.InvocationName -ne '.') {
    $code = Invoke-WhisperSetup -Model $Model -VerifyOnly:$VerifyOnly
    exit $code
}
