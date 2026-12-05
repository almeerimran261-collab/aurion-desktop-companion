# Self-test for fetch-whisper.ps1. Plain assertions, no Pester, no network.
# Run:  powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-whisper.tests.ps1
# Exits non-zero if any check fails.
$ErrorActionPreference = 'Stop'
$script:failures = 0
$script:passes = 0

function Assert-True([bool]$Condition, [string]$Name) {
    if ($Condition) { $script:passes++; Write-Host "  PASS  $Name" }
    else { $script:failures++; Write-Host "  FAIL  $Name" -ForegroundColor Red }
}

$scriptPath = Join-Path $PSScriptRoot 'fetch-whisper.ps1'
if (-not (Test-Path -LiteralPath $scriptPath)) {
    Write-Host "FAIL: $scriptPath is missing" -ForegroundColor Red
    exit 1
}

# Import the functions only (the script's main body is skipped when dot-sourced).
. $scriptPath

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$root = Join-Path ([IO.Path]::GetTempPath()) ("aurion-whisper-test-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null

function New-TempDir([string]$Name) {
    $p = Join-Path $root $Name
    New-Item -ItemType Directory -Path $p -Force | Out-Null
    return $p
}
function Get-Sha([string]$Path) { return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function New-Zip([string]$ZipPath, [hashtable]$Entries) {
    $fs = [IO.File]::Open($ZipPath, 'Create')
    $zip = New-Object System.IO.Compression.ZipArchive($fs, [System.IO.Compression.ZipArchiveMode]::Create)
    foreach ($k in $Entries.Keys) {
        $e = $zip.CreateEntry($k)
        $w = New-Object IO.StreamWriter($e.Open())
        $w.Write($Entries[$k]); $w.Dispose()
    }
    $zip.Dispose(); $fs.Dispose()
}
function Get-DirNames([string]$Dir) {
    return ,@(Get-ChildItem -LiteralPath $Dir -Force | ForEach-Object { $_.Name })
}

try {
    Write-Host 'Test-FileHash'
    $f = Join-Path $root 'sample.bin'
    [IO.File]::WriteAllText($f, 'hello aurion')
    $sha = Get-Sha $f
    $size = (Get-Item -LiteralPath $f).Length

    Assert-True (Test-FileHash -Path $f -ExpectedSha256 $sha -ExpectedSize $size) 'correct hash and size passes'
    Assert-True (Test-FileHash -Path $f -ExpectedSha256 $sha.ToUpperInvariant() -ExpectedSize $size) 'hash comparison ignores case'

    Assert-True (-not (Test-FileHash -Path $f -ExpectedSha256 ('0' * 64) -ExpectedSize $size)) 'wrong hash fails'
    Assert-True (Test-Path -LiteralPath $f) 'wrong hash keeps the file when -DeleteOnMismatch is not set'
    Assert-True (-not (Test-FileHash -Path $f -ExpectedSha256 $sha -ExpectedSize ($size + 1) -DeleteOnMismatch)) 'wrong size fails'
    Assert-True (-not (Test-Path -LiteralPath $f)) 'wrong size deletes the file with -DeleteOnMismatch'

    [IO.File]::WriteAllText($f, 'hello aurion')
    Assert-True (-not (Test-FileHash -Path $f -ExpectedSha256 ('0' * 64) -ExpectedSize $size -DeleteOnMismatch)) 'wrong hash fails with -DeleteOnMismatch'
    Assert-True (-not (Test-Path -LiteralPath $f)) 'wrong hash deletes the file'

    Assert-True (-not (Test-FileHash -Path (Join-Path $root 'nope.bin') -ExpectedSha256 $sha -ExpectedSize $size)) 'missing file fails'

    Write-Host 'Pinned values'
    Assert-True ($script:Pins.Zip.Url.StartsWith('https://')) 'zip url is https'
    foreach ($m in $script:Pins.Models.Keys) {
        Assert-True ($script:Pins.Models[$m].Url.StartsWith('https://')) "model $m url is https"
        Assert-True ($script:Pins.Models[$m].Sha256 -match '^[0-9a-f]{64}$') "model $m sha256 looks valid"
    }
    Assert-True ($script:Pins.Zip.Sha256 -eq 'ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b') 'zip pin matches the plan'
    Assert-True ($script:Pins.Models['base.en'].Sha256 -eq 'a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002') 'base.en pin matches the plan'
    Assert-True ($script:Pins.Models['base.en'].FileName -eq 'ggml-base.en.bin') 'base.en file name is what the app reads'

    Write-Host 'Expand-WhisperZip (zip-slip guard)'
    $good = Join-Path $root 'good.zip'
    New-Zip $good @{ 'Release/whisper-cli.exe' = 'EXE'; 'Release/whisper.dll' = 'DLL1'; 'Release/ggml.dll' = 'DLL2'; 'Release/readme.txt' = 'skip me'; 'Release/main.exe' = 'skip me too' }
    $stage = New-TempDir 'stage-good'
    $names = Expand-WhisperZip -ZipPath $good -StagingDir $stage
    $got = (Get-DirNames $stage | Sort-Object) -join ','
    Assert-True ($got -eq 'ggml.dll,whisper-cli.exe,whisper.dll') 'only whisper-cli.exe and DLLs are extracted, flat'

    foreach ($bad in @('../evil.dll', '..\evil.dll', 'Release/../../evil.dll', '/abs/evil.dll', 'C:/evil.dll')) {
        $badZip = Join-Path $root ("bad-" + [guid]::NewGuid().ToString('N') + '.zip')
        New-Zip $badZip @{ 'whisper-cli.exe' = 'EXE'; $bad = 'X' }
        $stage = New-TempDir ('stage-' + [guid]::NewGuid().ToString('N'))
        $threw = $false
        try { Expand-WhisperZip -ZipPath $badZip -StagingDir $stage | Out-Null } catch { $threw = $true }
        Assert-True $threw "archive with entry '$bad' is rejected"
        Assert-True ((Get-DirNames $stage).Count -eq 0) "nothing extracted for '$bad'"
    }
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $root 'evil.dll'))) 'no file escaped the staging folder'

    $noExe = Join-Path $root 'noexe.zip'
    New-Zip $noExe @{ 'a.dll' = 'DLL' }
    $threw = $false
    try { Expand-WhisperZip -ZipPath $noExe -StagingDir (New-TempDir 'stage-noexe') | Out-Null } catch { $threw = $true }
    Assert-True $threw 'archive without whisper-cli.exe is rejected'

    Write-Host 'Invoke-WhisperSetup (local fixtures, injected pins and downloader)'
    $zipFixture = Join-Path $root 'fixture-zip.zip'
    New-Zip $zipFixture @{ 'Release/whisper-cli.exe' = 'EXE'; 'Release/whisper.dll' = 'DLL' }
    $modelFixture = Join-Path $root 'fixture-model.bin'
    [IO.File]::WriteAllText($modelFixture, 'pretend model weights')
    $pins = @{
        Zip    = @{ Name = 'fixture-zip.zip'; Url = 'https://example.invalid/fixture-zip.zip'; Size = (Get-Item $zipFixture).Length; Sha256 = (Get-Sha $zipFixture) }
        Models = @{ 'base.en' = @{ FileName = 'ggml-base.en.bin'; Url = 'https://example.invalid/model.bin'; Size = (Get-Item $modelFixture).Length; Sha256 = (Get-Sha $modelFixture) } }
    }
    $okDownloader = {
        param($Url, $OutFile)
        if ($Url -like '*zip*') { Copy-Item -LiteralPath $zipFixture -Destination $OutFile } else { Copy-Item -LiteralPath $modelFixture -Destination $OutFile }
    }

    # success path
    $voice = Join-Path $root 'voice-ok'
    $rc = Invoke-WhisperSetup -Model 'base.en' -VoiceDir $voice -Pins $pins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 0) 'install with matching fixtures returns 0'
    Assert-True ((Get-DirNames $voice | Sort-Object) -join ',' -eq 'ggml-base.en.bin,whisper-cli.exe,whisper.dll') 'voice folder holds exactly the expected files'

    # -VerifyOnly success and no download
    $dl = { param($Url, $OutFile) throw 'VerifyOnly must not download' }
    $rc = Invoke-WhisperSetup -Model 'base.en' -VoiceDir $voice -Pins $pins -Downloader $dl -VerifyOnly 6>$null
    Assert-True ($rc -eq 0) '-VerifyOnly passes on matching files and downloads nothing'

    # -VerifyOnly mismatch does not delete
    [IO.File]::WriteAllText((Join-Path $voice 'ggml-base.en.bin'), 'tampered')
    $rc = Invoke-WhisperSetup -Model 'base.en' -VoiceDir $voice -Pins $pins -Downloader $dl -VerifyOnly 6>$null
    Assert-True ($rc -eq 1) '-VerifyOnly reports mismatch with exit code 1'
    Assert-True (Test-Path -LiteralPath (Join-Path $voice 'ggml-base.en.bin')) '-VerifyOnly does not delete a mismatching file'

    # -VerifyOnly with missing files
    $empty = New-TempDir 'voice-empty'
    $rc = Invoke-WhisperSetup -Model 'base.en' -VoiceDir $empty -Pins $pins -Downloader $dl -VerifyOnly 6>$null
    Assert-True ($rc -eq 1) '-VerifyOnly fails when files are missing'

    # size mismatch on download: nothing lands in the voice folder
    $badSizePins = @{ Zip = $pins.Zip; Models = @{ 'base.en' = @{ FileName = 'ggml-base.en.bin'; Url = $pins.Models['base.en'].Url; Size = 5; Sha256 = $pins.Models['base.en'].Sha256 } } }
    $voice2 = New-TempDir 'voice-size'
    $rc = Invoke-WhisperSetup -Model 'base.en' -VoiceDir $voice2 -Pins $badSizePins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 1) 'size mismatch fails with 1'
    Assert-True ((Get-DirNames $voice2).Count -eq 0) 'size mismatch leaves the voice folder untouched'

    # hash mismatch on the model: voice folder untouched, existing file preserved
    $badHashPins = @{ Zip = $pins.Zip; Models = @{ 'base.en' = @{ FileName = 'ggml-base.en.bin'; Url = $pins.Models['base.en'].Url; Size = $pins.Models['base.en'].Size; Sha256 = ('f' * 64) } } }
    $voice3 = New-TempDir 'voice-hash'
    [IO.File]::WriteAllText((Join-Path $voice3 'keep.txt'), 'keep')
    $rc = Invoke-WhisperSetup -Model 'base.en' -VoiceDir $voice3 -Pins $badHashPins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 1) 'hash mismatch fails with 1'
    Assert-True ((Get-DirNames $voice3) -join ',' -eq 'keep.txt') 'hash mismatch leaves the voice folder untouched (the zip was not installed either)'

    # hostile zip with matching pinned hash: still rejected, nothing installed
    $evilZip = Join-Path $root 'evil-fixture.zip'
    New-Zip $evilZip @{ 'whisper-cli.exe' = 'EXE'; '../escape.dll' = 'X' }
    $evilPins = @{ Zip = @{ Name = 'e.zip'; Url = 'https://example.invalid/e.zip'; Size = (Get-Item $evilZip).Length; Sha256 = (Get-Sha $evilZip) }; Models = $pins.Models }
    $evilDl = { param($Url, $OutFile) if ($Url -like '*e.zip') { Copy-Item -LiteralPath $evilZip -Destination $OutFile } else { Copy-Item -LiteralPath $modelFixture -Destination $OutFile } }
    $voice4 = New-TempDir 'voice-evil'
    $rc = Invoke-WhisperSetup -Model 'base.en' -VoiceDir $voice4 -Pins $evilPins -Downloader $evilDl 6>$null
    Assert-True ($rc -eq 1) 'path-traversal zip fails with 1 even when its hash matches'
    Assert-True ((Get-DirNames $voice4).Count -eq 0) 'path-traversal zip installs nothing'

    # non-https url is refused before downloading
    $httpPins = @{ Zip = @{ Name = 'z.zip'; Url = 'http://example.invalid/z.zip'; Size = 1; Sha256 = ('a' * 64) }; Models = $pins.Models }
    $voice5 = New-TempDir 'voice-http'
    $rc = Invoke-WhisperSetup -Model 'base.en' -VoiceDir $voice5 -Pins $httpPins -Downloader $dl 6>$null
    Assert-True ($rc -eq 1) 'non-https url is refused'

    # temp folder is cleaned up
    $leftover = @(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Directory -Filter 'aurion-whisper-dl-*' -ErrorAction SilentlyContinue)
    Assert-True ($leftover.Count -eq 0) 'download temp folders are cleaned up'

    Write-Host 'Failure handling during install'
    function Invoke-Capture([hashtable]$Splat) {
        $items = @(Invoke-WhisperSetup @Splat 6>&1)
        $rcItem = @($items | Where-Object { $_ -is [int] } | Select-Object -Last 1)
        $text = ($items | Where-Object { $_ -isnot [int] } | ForEach-Object { $_.ToString() }) -join "`n"
        return @{ Rc = $rcItem[0]; Text = $text }
    }
    function Get-Snapshot([string]$Dir) {
        $lines = foreach ($i in (Get-ChildItem -LiteralPath $Dir -Force | Sort-Object Name)) {
            $h = 'locked'
            try { $h = (Get-FileHash -LiteralPath $i.FullName -Algorithm SHA256).Hash } catch { }
            "$($i.Name)|$($i.Length)|$h"
        }
        return ($lines -join "`n")
    }
    function New-OldVoiceDir([string]$Name) {
        $d = New-TempDir $Name
        [IO.File]::WriteAllText((Join-Path $d 'whisper-cli.exe'), 'OLD EXE')
        [IO.File]::WriteAllText((Join-Path $d 'whisper.dll'), 'OLD DLL')
        [IO.File]::WriteAllText((Join-Path $d 'ggml-base.en.bin'), 'OLD MODEL')
        return $d
    }
    $splatBase = @{ Model = 'base.en'; Pins = $pins; Downloader = $okDownloader }

    # (a) a locked destination file must fail the run and never print the success line
    $vLock = New-OldVoiceDir 'voice-lock'
    $lock = [IO.File]::Open((Join-Path $vLock 'whisper.dll'), 'Open', 'Read', 'None')
    try {
        $r = Invoke-Capture ($splatBase + @{ VoiceDir = $vLock })
    } finally { $lock.Dispose() }
    Assert-True ($r.Rc -eq 1) 'locked destination file returns 1'
    Assert-True ($r.Text -notmatch 'Voice is set up\.') 'locked destination never prints the success line'
    Assert-True ($r.Text -match 'whisper\.dll') 'locked destination failure names the file'
    Assert-True ([IO.File]::ReadAllText((Join-Path $vLock 'whisper-cli.exe')) -eq 'OLD EXE') 'whisper-cli.exe is replaced last, so it is still the old one'
    Assert-True (@(Get-ChildItem -LiteralPath $vLock -Filter '*.aurion-part').Count -eq 0) 'no .aurion-part files left after a rename failure'

    # (b) failure while staging the model leaves the voice folder byte-identical
    $vStage = New-OldVoiceDir 'voice-stagefail'
    $blocker = [IO.File]::Open((Join-Path $vStage 'ggml-base.en.bin.aurion-part'), 'Create', 'ReadWrite', 'None')
    try {
        $before = Get-Snapshot $vStage
        $r = Invoke-Capture ($splatBase + @{ VoiceDir = $vStage })
        $after = Get-Snapshot $vStage
    } finally { $blocker.Dispose() }
    Assert-True ($r.Rc -eq 1) 'failure staging the model returns 1'
    Assert-True ($r.Text -notmatch 'Voice is set up\.') 'failure staging the model never prints the success line'
    Assert-True ($before -eq $after) 'failure staging the model leaves the voice folder byte-identical'

    # (c) honest -VerifyOnly wording
    $r = Invoke-Capture @{ Model = 'base.en'; VoiceDir = $voice; Pins = $pins; Downloader = $dl; VerifyOnly = $true }
    Assert-True ($r.Rc -eq 1) '(sanity) tampered model still fails verify'
    Install-StagedFile -Source $modelFixture -Dest (Join-Path $voice 'ggml-base.en.bin')
    $r = Invoke-Capture @{ Model = 'base.en'; VoiceDir = $voice; Pins = $pins; Downloader = $dl; VerifyOnly = $true }
    Assert-True ($r.Rc -eq 0) '-VerifyOnly passes after restoring the model'
    Assert-True ($r.Text -match 'not hash-checked') '-VerifyOnly says whisper-cli.exe is not hash-checked'
    Assert-True ($r.Text -notmatch 'Voice files verified') '-VerifyOnly does not claim everything was verified'

    # (d) dot-sourcing must not leak strict mode into the caller
    $leak = $false
    try { $null = $aurionUndefinedVariable } catch { $leak = $true }
    Assert-True (-not $leak) 'dot-sourcing does not leave Set-StrictMode on in the caller'

    # (e) .gitignore hides the runtime folder at the repo root only
    $repo = Split-Path -Parent $PSScriptRoot
    if (Get-Command git -ErrorAction SilentlyContinue) {
        foreach ($p in @('src-tauri/src/voice/mod.rs', 'ui/src/voice/a.ts', 'crates/voice/src/voice/x.rs', 'tools/voice/x.ps1', 'crates/voice/src/lib.rs')) {
            & git -C $repo check-ignore -q -- $p 2>$null
            Assert-True ($LASTEXITCODE -ne 0) ".gitignore does not hide $p"
        }
        & git -C $repo check-ignore -q -- 'voice/x' 2>$null
        Assert-True ($LASTEXITCODE -eq 0) '.gitignore hides voice/x at the repo root'
        & git -C $repo check-ignore -q -- 'aurion-voice-1.wav' 2>$null
        Assert-True ($LASTEXITCODE -eq 0) '.gitignore hides aurion-voice-*.wav'
    }

    Write-Host 'Script as a separate process (-VerifyOnly with wrong files)'
    $voiceProc = New-TempDir 'voice-proc'
    [IO.File]::WriteAllText((Join-Path $voiceProc 'ggml-base.en.bin'), 'not the real model')
    [IO.File]::WriteAllText((Join-Path $voiceProc 'whisper-cli.exe'), 'not the real exe')
    $hostExe = (Get-Process -Id $PID).Path
    $env:AURION_VOICE_DIR = $voiceProc
    try {
        & $hostExe -NoProfile -ExecutionPolicy Bypass -File $scriptPath -VerifyOnly *> $null
        $code = $LASTEXITCODE
    } finally { Remove-Item Env:\AURION_VOICE_DIR -ErrorAction SilentlyContinue }
    Assert-True ($code -eq 1) 'script -VerifyOnly exits 1 on wrong files'
    Assert-True (Test-Path -LiteralPath (Join-Path $voiceProc 'ggml-base.en.bin')) 'script -VerifyOnly left the files alone'
}
finally {
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host "$script:passes passed, $script:failures failed"
if ($script:failures -gt 0) { exit 1 }
exit 0
