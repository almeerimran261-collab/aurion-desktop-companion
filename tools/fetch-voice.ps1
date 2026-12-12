<#
.SYNOPSIS
  Sets up Milo's natural speaking voice (Kokoro, offline). You run this yourself, once.

.DESCRIPTION
  Downloads the pinned Kokoro model archive over HTTPS to a temp folder, refuses to continue unless its
  size and SHA-256 match the pinned values below, then installs ONLY these six files into
  %APPDATA%\dev.milo.desktop\voice\kokoro\ : model.int8.onnx, voices.bin, tokens.txt, lexicon-us-en.txt,
  lexicon-gb-en.txt and LICENSE. The espeak-ng-data folder in the archive (GPL-3.0) is never extracted
  or copied, and nothing else from the archive is used. Nothing downloaded is ever executed.

  -VerifyOnly  checks the files already in the voice folder and downloads nothing.

  Run:  powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-voice.ps1
#>
[CmdletBinding()]
param(
    [switch]$VerifyOnly
)

# =====================================================================================================
# PINNED VALUES - the ONLY place the URL, sizes and hash live. To bump a version, edit this block only.
# They are deliberately not parameters and not read from the environment. (The only env var, MILO_VOICE_DIR,
# is a test/override hook for the voice folder; it cannot change any pin or URL.)
# Size 0 for a file means "any non-empty file" (its exact size is not pinned).
# =====================================================================================================
$script:Pins = @{
    Archive = @{
        Name   = 'kokoro-int8-multi-lang-v1_0.tar.bz2'
        Url    = 'https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-multi-lang-v1_0.tar.bz2'
        Size   = 132353410
        Sha256 = '72c347230107ef8a31098ec4d468a605244beef5f1ed00db97efa13518800653'
    }
    Files   = @(
        @{ Name = 'model.int8.onnx'; Size = 114202993 }
        @{ Name = 'voices.bin'; Size = 28200960 }
        @{ Name = 'tokens.txt'; Size = 687 }
        @{ Name = 'lexicon-us-en.txt'; Size = 5956885 }
        @{ Name = 'lexicon-gb-en.txt'; Size = 6366635 }
        @{ Name = 'LICENSE'; Size = 11358 }
    )
}
# =====================================================================================================

# Milo writes this file in the voice folder just before it loads the natural voice and deletes it when the
# load returns. If it is still there at start, the last load never finished (Milo was closed or crashed
# during it), so Milo keeps the Windows voice. A successful install deletes it so the voice is tried again.
$script:LoadMarkerName = 'kokoro-loading.marker'

function Get-DefaultVoiceDir {
    # MILO_VOICE_DIR is a test/override hook for the voice FOLDER only; it cannot change pins or URLs.
    # The Kokoro files go in its 'kokoro' subfolder.
    if ($env:MILO_VOICE_DIR) { return $env:MILO_VOICE_DIR }
    return (Join-Path $env:APPDATA 'dev.milo.desktop\voice')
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

function Test-FileSize {
    # True if the file exists and has the pinned size (ExpectedSize 0 = any non-empty file).
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][long]$ExpectedSize)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    $len = (Get-Item -LiteralPath $Path).Length
    if ($ExpectedSize -gt 0) { return ($len -eq $ExpectedSize) }
    return ($len -gt 0)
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

function Get-TarExe {
    # Windows' own tar.exe (ships with Windows 10 and 11), looked up in System32 first.
    $sys = Join-Path $env:SystemRoot 'System32\tar.exe'
    if (Test-Path -LiteralPath $sys -PathType Leaf) { return $sys }
    $cmd = Get-Command tar.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { return $cmd.Source }
    throw 'tar.exe was not found. It ships with Windows 10 and 11 (C:\Windows\System32\tar.exe).'
}

function Invoke-Tar {
    # Runs tar.exe with the working directory INSIDE WorkDir and relative arguments only (GNU tar reads
    # "C:" as a remote host). Returns @{ Code; Lines }. The caller's directory is restored afterwards.
    param([Parameter(Mandatory)][string]$WorkDir, [Parameter(Mandatory)][string[]]$TarArgs)
    $tar = Get-TarExe
    $oldEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'   # Windows PowerShell 5.1 turns native stderr into errors under 'Stop'
    Push-Location -LiteralPath $WorkDir
    try {
        $out = @(& $tar @TarArgs 2>&1 | ForEach-Object { $_.ToString() })
        $code = $LASTEXITCODE
    } finally {
        Pop-Location
        $ErrorActionPreference = $oldEap
    }
    return @{ Code = $code; Lines = $out }
}

function Expand-KokoroArchive {
    # Lists the archive first and refuses the WHOLE archive if any entry name is absolute, contains '..'
    # or a drive colon. Then extracts only the wanted files, by exact name, into WorkDir\StagingName.
    # ArchiveName and StagingName are plain names relative to WorkDir (tar runs from inside WorkDir).
    # Returns the staged file paths keyed by wanted name. Throws, installing nothing, on any problem.
    param(
        [Parameter(Mandatory)][string]$WorkDir,
        [Parameter(Mandatory)][string]$ArchiveName,
        [Parameter(Mandatory)][string]$StagingName,
        [Parameter(Mandatory)][object[]]$Wanted
    )
    if ($ArchiveName -match '[\\/:]' -or $StagingName -match '[\\/:]' -or $ArchiveName.StartsWith('-') -or $StagingName.StartsWith('-')) {
        throw 'Internal error: archive and staging names must be plain relative names.'
    }
    $list = Invoke-Tar -WorkDir $WorkDir -TarArgs @('-tjf', $ArchiveName)
    if ($list.Code -ne 0) { throw "tar.exe could not read the archive (exit code $($list.Code)): $($list.Lines -join ' ')" }

    $entries = @($list.Lines | Where-Object { $_ -ne '' })
    if ($entries.Count -eq 0) { throw 'The archive is empty; refusing.' }
    foreach ($n in $entries) {
        $segments = $n -split '[\\/]'
        if ($segments -contains '..' -or $n.StartsWith('/') -or $n.StartsWith('\') -or $n.Contains(':')) {
            throw "Unsafe path in archive, refusing the whole archive: $n"
        }
    }

    # Pick the wanted files: a file directly in the archive's top folder (or at its root) with exactly the
    # wanted name. Anything under espeak-ng-data, or deeper than that, is never considered.
    $picked = @{}
    foreach ($n in $entries) {
        if ($n.EndsWith('/') -or $n.EndsWith('\')) { continue }
        $segments = @($n -split '[\\/]' | Where-Object { $_ -ne '' -and $_ -ne '.' })
        if ($segments.Count -lt 1 -or $segments.Count -gt 2) { continue }
        if (@($segments | Where-Object { $_ -ieq 'espeak-ng-data' }).Count -gt 0) { continue }
        $leaf = $segments[$segments.Count - 1]
        if (@($Wanted | Where-Object { $_.Name -ceq $leaf }).Count -eq 0) { continue }
        if ($n.StartsWith('-')) { throw "Unsafe path in archive, refusing the whole archive: $n" }
        if ($picked.ContainsKey($leaf)) { throw "Archive has more than one $leaf; refusing." }
        $picked[$leaf] = $n
    }
    foreach ($w in $Wanted) {
        if (-not $picked.ContainsKey($w.Name)) { throw "Archive does not contain $($w.Name); refusing." }
    }

    $stagePath = Join-Path $WorkDir $StagingName
    New-Item -ItemType Directory -Path $stagePath -Force | Out-Null
    $tarArgs = @('-xjf', $ArchiveName, '-C', $StagingName) + @($Wanted | ForEach-Object { $picked[$_.Name] })
    $x = Invoke-Tar -WorkDir $WorkDir -TarArgs $tarArgs
    if ($x.Code -ne 0) { throw "tar.exe could not extract the archive (exit code $($x.Code)): $($x.Lines -join ' ')" }

    $result = @{}
    foreach ($w in $Wanted) {
        $p = Join-Path $stagePath ($picked[$w.Name] -replace '/', '\')
        $item = Get-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
        if (-not $item -or $item.PSIsContainer) { throw "$($w.Name) was not extracted; refusing." }
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "$($w.Name) in the archive is a link, not a file; refusing." }
        if (-not (Test-FileSize -Path $p -ExpectedSize $w.Size)) {
            throw "$($w.Name) has an unexpected size ($($item.Length) bytes); refusing."
        }
        $result[$w.Name] = $p
    }
    return $result
}

function Invoke-VerifyOnly {
    param([string]$KokoroDir, [object[]]$Files)
    $bad = 0
    foreach ($f in $Files) {
        $p = Join-Path $KokoroDir $f.Name
        if (-not (Test-Path -LiteralPath $p -PathType Leaf)) {
            Write-Host "MISSING   $($f.Name)"; $bad++
        } elseif (Test-FileSize -Path $p -ExpectedSize $f.Size) {
            $len = (Get-Item -LiteralPath $p).Length
            $what = if ($f.Size -gt 0) { 'size matches' } else { 'present, not empty' }
            Write-Host "OK        $($f.Name)  $(Format-Size $len)  $what"
        } else {
            Write-Host "MISMATCH  $($f.Name)  does not match the pinned size (file left in place)"; $bad++
        }
    }
    if ($bad -gt 0) { Write-Host "$bad problem(s). Run the script without -VerifyOnly to repair."; return 1 }
    Write-Host 'All six files are present and the sizes match. Their contents are not hash-checked (only the downloaded archive was, at install).'
    return 0
}

function Invoke-VoiceSetup {
    # Returns an exit code (0 ok, 1 failure). Pins and Downloader are injectable only so the self-test can
    # run on local fixtures; the script's own entry point always uses $script:Pins and Invoke-SecureDownload.
    param(
        [switch]$VerifyOnly,
        [string]$VoiceDir = (Get-DefaultVoiceDir),
        [hashtable]$Pins = $script:Pins,
        [scriptblock]$Downloader = { param($Url, $OutFile) Invoke-SecureDownload -Url $Url -OutFile $OutFile }
    )
    Set-StrictMode -Version 2.0   # function scope only; does not leak into a dot-sourcing caller
    $ErrorActionPreference = 'Stop'
    $archivePin = $Pins.Archive
    $files = @($Pins.Files)
    $kokoroDir = Join-Path $VoiceDir 'kokoro'
    Write-Host "Voice folder: $kokoroDir"

    if ($VerifyOnly) { return (Invoke-VerifyOnly -KokoroDir $kokoroDir -Files $files) }

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('milo-voice-dl-' + [guid]::NewGuid().ToString('N'))
    try {
        if (-not $archivePin.Url.StartsWith('https://', [StringComparison]::OrdinalIgnoreCase)) { throw "Refusing non-HTTPS url: $($archivePin.Url)" }
        Get-TarExe | Out-Null   # fail now, before the 132 MB download, if tar.exe is missing
        New-Item -ItemType Directory -Path $tmp -Force | Out-Null

        $archiveFile = Join-Path $tmp $archivePin.Name
        Write-Host "Downloading $($archivePin.Name) (about $([math]::Round($archivePin.Size / 1MB, 1)) MB)..."
        & $Downloader $archivePin.Url $archiveFile
        if (-not (Test-FileHash -Path $archiveFile -ExpectedSha256 $archivePin.Sha256 -ExpectedSize $archivePin.Size -DeleteOnMismatch)) {
            throw "$($archivePin.Name) failed verification (size or SHA-256 differs from the pinned value). Download deleted; nothing was installed."
        }
        Write-Host "Verified  $($archivePin.Name)  $(Format-Size $archivePin.Size)"

        # The archive is verified; only now is it opened (listed, checked, then only the wanted files extracted).
        $staged = Expand-KokoroArchive -WorkDir $tmp -ArchiveName $archivePin.Name -StagingName 'stage' -Wanted $files

        New-Item -ItemType Directory -Path $kokoroDir -Force -ErrorAction Stop | Out-Null

        # Step 1: stage EVERY file as <name>.milo-part in the voice folder. A failure here touches no real file.
        # The model goes last so the set only looks complete at the end.
        $order = @($files | Where-Object { $_.Name -ne 'model.int8.onnx' }) + @($files | Where-Object { $_.Name -eq 'model.int8.onnx' })
        $plan = @()
        foreach ($f in $order) {
            $dest = Join-Path $kokoroDir $f.Name
            $plan += , @{ Name = $f.Name; Size = $f.Size; Source = $staged[$f.Name]; Dest = $dest; Part = ($dest + '.milo-part'); Old = ($dest + '.milo-old') }
        }
        $backedUp = @()   # items whose previous file was moved to .milo-old
        $placed = @()     # items whose new file is now in place
        $swapped = $false
        try {
            foreach ($item in $plan) { Copy-Item -LiteralPath $item.Source -Destination $item.Part -Force -ErrorAction Stop }

            # Step 2: swap into place, all or nothing. Each existing file is moved to .milo-old first; on ANY
            # failure everything placed is removed and every old file is put back.
            foreach ($item in $plan) {
                try {
                    if (Test-Path -LiteralPath $item.Old) { Remove-Item -LiteralPath $item.Old -Recurse -Force -ErrorAction Stop }
                    if (Test-Path -LiteralPath $item.Dest) {
                        Move-Item -LiteralPath $item.Dest -Destination $item.Old -Force -ErrorAction Stop
                        $backedUp += , $item
                    }
                    Move-Item -LiteralPath $item.Part -Destination $item.Dest -Force -ErrorAction Stop
                    $placed += , $item
                } catch {
                    throw "Could not replace $($item.Name): $($_.Exception.Message) Nothing was changed; close Milo and run the script again."
                }
            }
            $swapped = $true
        } finally {
            if (-not $swapped) {
                # Roll back. Best effort, each step on its own so one failure does not stop the rest.
                foreach ($item in $placed) { Remove-Item -LiteralPath $item.Dest -Force -ErrorAction SilentlyContinue }
                foreach ($item in $backedUp) {
                    if (Test-Path -LiteralPath $item.Old) { Move-Item -LiteralPath $item.Old -Destination $item.Dest -Force -ErrorAction SilentlyContinue }
                }
            }
            foreach ($item in $plan) {
                if (Test-Path -LiteralPath $item.Part) { Remove-Item -LiteralPath $item.Part -Force -ErrorAction SilentlyContinue }
            }
        }
        foreach ($item in $backedUp) { Remove-Item -LiteralPath $item.Old -Recurse -Force -ErrorAction SilentlyContinue }

        # Step 3: confirm everything is really in place before claiming success.
        foreach ($item in $plan) {
            if (-not (Test-FileSize -Path $item.Dest -ExpectedSize $item.Size)) { throw "$($item.Name) in the voice folder does not match the pinned size after install." }
            Write-Host "Installed $($item.Name)  $(Format-Size (Get-Item -LiteralPath $item.Dest).Length)"
        }

        # Fresh files: let Milo try the natural voice again even if an earlier load did not finish.
        $marker = Join-Path $VoiceDir $script:LoadMarkerName
        if (Test-Path -LiteralPath $marker) {
            Remove-Item -LiteralPath $marker -Force -ErrorAction Stop
            Write-Host "Removed $script:LoadMarkerName (Milo will try the natural voice again at its next start)."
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
    $code = Invoke-VoiceSetup -VerifyOnly:$VerifyOnly
    exit $code
}
