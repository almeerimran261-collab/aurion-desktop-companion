# Self-test for fetch-voice.ps1. Plain assertions, no Pester, no network.
# Run:  powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-voice.tests.ps1
# Exits non-zero if any check fails.
$ErrorActionPreference = 'Stop'
$script:failures = 0
$script:passes = 0

function Assert-True([bool]$Condition, [string]$Name) {
    if ($Condition) { $script:passes++; Write-Host "  PASS  $Name" }
    else { $script:failures++; Write-Host "  FAIL  $Name" -ForegroundColor Red }
}

$scriptPath = Join-Path $PSScriptRoot 'fetch-voice.ps1'
if (-not (Test-Path -LiteralPath $scriptPath)) {
    Write-Host "FAIL: $scriptPath is missing" -ForegroundColor Red
    exit 1
}

# Import the functions only (the script's main body is skipped when dot-sourced).
. $scriptPath

$root = Join-Path ([IO.Path]::GetTempPath()) ("milo-voice-test-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null

function New-TempDir([string]$Name) {
    $p = Join-Path $root $Name
    New-Item -ItemType Directory -Path $p -Force | Out-Null
    return $p
}
function Get-Sha([string]$Path) { return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function Get-DirNames([string]$Dir) {
    return ,@(Get-ChildItem -LiteralPath $Dir -Force | ForEach-Object { $_.Name })
}
function Write-Fixture([string]$Path, [string]$Text) {
    New-Item -ItemType Directory -Path (Split-Path -Parent $Path) -Force | Out-Null
    [IO.File]::WriteAllText($Path, $Text)
}
function New-TarBz2([string]$WorkDir, [string]$ArchiveName, [string[]]$Members, [switch]$KeepPaths) {
    # Builds a .tar.bz2 with Windows' tar.exe from inside WorkDir (relative names only).
    $flags = if ($KeepPaths) { '-cjPf' } else { '-cjf' }
    $r = Invoke-Tar -WorkDir $WorkDir -TarArgs (@($flags, $ArchiveName) + $Members)
    if ($r.Code -ne 0) { throw "could not build fixture $ArchiveName : $($r.Lines -join ' ')" }
}

try {
    Write-Host 'Pinned values'
    $pa = $script:Pins.Archive
    Assert-True ($pa.Url -eq 'https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-multi-lang-v1_0.tar.bz2') 'archive url matches the design'
    Assert-True ($pa.Url.StartsWith('https://')) 'archive url is https'
    Assert-True ($pa.Size -eq 132353410) 'archive size matches the design'
    Assert-True ($pa.Sha256 -eq '72c347230107ef8a31098ec4d468a605244beef5f1ed00db97efa13518800653') 'archive sha256 matches the design'
    Assert-True ($pa.Sha256 -match '^[0-9a-f]{64}$') 'archive sha256 looks valid'
    $names = (@($script:Pins.Files | ForEach-Object { $_.Name }) | Sort-Object) -join ','
    Assert-True ($names -eq 'lexicon-gb-en.txt,lexicon-us-en.txt,LICENSE,model.int8.onnx,tokens.txt,voices.bin') 'exactly the six wanted files are pinned'
    Assert-True (@($script:Pins.Files | Where-Object { $_.Name -like '*espeak*' }).Count -eq 0) 'no espeak file is pinned'
    $byName = @{}; foreach ($f in $script:Pins.Files) { $byName[$f.Name] = $f.Size }
    Assert-True ($byName['model.int8.onnx'] -eq 114202993 -and $byName['voices.bin'] -eq 28200960 -and $byName['tokens.txt'] -eq 687) 'file sizes match the design'
    Assert-True ($byName['lexicon-us-en.txt'] -eq 5956885 -and $byName['lexicon-gb-en.txt'] -eq 6366635) 'lexicon sizes are pinned exactly (same values as kokoro.rs)'
    Assert-True ($byName['LICENSE'] -eq 11358) 'LICENSE size is pinned exactly'
    Assert-True ($script:LoadMarkerName -eq 'kokoro-loading.marker') 'the crash marker name matches the app'

    Write-Host 'Test-FileHash and Test-FileSize'
    $f = Join-Path $root 'sample.bin'
    [IO.File]::WriteAllText($f, 'hello milo')
    $sha = Get-Sha $f
    $size = (Get-Item -LiteralPath $f).Length
    Assert-True (Test-FileHash -Path $f -ExpectedSha256 $sha -ExpectedSize $size) 'correct hash and size passes'
    Assert-True (-not (Test-FileHash -Path $f -ExpectedSha256 ('0' * 64) -ExpectedSize $size)) 'wrong hash fails'
    Assert-True (Test-Path -LiteralPath $f) 'wrong hash keeps the file without -DeleteOnMismatch'
    Assert-True (-not (Test-FileHash -Path $f -ExpectedSha256 $sha -ExpectedSize ($size + 1) -DeleteOnMismatch)) 'wrong size fails'
    Assert-True (-not (Test-Path -LiteralPath $f)) 'wrong size deletes the file with -DeleteOnMismatch'
    [IO.File]::WriteAllText($f, 'hello milo')
    Assert-True (Test-FileSize -Path $f -ExpectedSize $size) 'exact size passes'
    Assert-True (Test-FileSize -Path $f -ExpectedSize 0) 'size 0 means any non-empty file'
    Assert-True (-not (Test-FileSize -Path $f -ExpectedSize ($size + 1))) 'wrong exact size fails'
    [IO.File]::WriteAllText($f, '')
    Assert-True (-not (Test-FileSize -Path $f -ExpectedSize 0)) 'an empty file fails the non-empty check'

    Write-Host 'Fixture archive (built with tar.exe, same layout as the real one plus a GPL data folder)'
    $fxSrc = New-TempDir 'fx-src'
    $top = Join-Path $fxSrc 'kokoro-fixture'
    Write-Fixture (Join-Path $top 'model.int8.onnx') 'pretend model weights'
    Write-Fixture (Join-Path $top 'voices.bin') 'pretend voices'
    Write-Fixture (Join-Path $top 'tokens.txt') 'a 1'
    Write-Fixture (Join-Path $top 'lexicon-us-en.txt') 'hello HH AH L OW'
    Write-Fixture (Join-Path $top 'lexicon-gb-en.txt') 'hello HH AH L OW'
    Write-Fixture (Join-Path $top 'LICENSE') 'Apache-2.0 text'
    Write-Fixture (Join-Path $top 'README.md') 'not wanted'
    Write-Fixture (Join-Path $top 'espeak-ng-data\phontab') 'GPL data'
    Write-Fixture (Join-Path $top 'espeak-ng-data\LICENSE') 'GPL text'
    Write-Fixture (Join-Path $top 'espeak-ng-data\voices.bin') 'GPL data with a wanted name'
    $fixtureFiles = @(
        @{ Name = 'model.int8.onnx'; Size = 21 }
        @{ Name = 'voices.bin'; Size = 14 }
        @{ Name = 'tokens.txt'; Size = 3 }
        @{ Name = 'lexicon-us-en.txt'; Size = 0 }
        @{ Name = 'lexicon-gb-en.txt'; Size = 0 }
        @{ Name = 'LICENSE'; Size = 0 }
    )
    $okDir = New-TempDir 'fx-ok'
    New-TarBz2 -WorkDir $fxSrc -ArchiveName 'ok.tar.bz2' -Members @('kokoro-fixture')
    Move-Item -LiteralPath (Join-Path $fxSrc 'ok.tar.bz2') -Destination (Join-Path $okDir 'ok.tar.bz2')
    $okArchive = Join-Path $okDir 'ok.tar.bz2'
    Assert-True ((Get-Item -LiteralPath $okArchive).Length -gt 0) 'fixture archive was built'

    Write-Host 'Expand-KokoroArchive'
    $before = (Get-Location).Path
    $w1 = New-TempDir 'w-good'
    Copy-Item -LiteralPath $okArchive -Destination (Join-Path $w1 'a.tar.bz2')
    $staged = Expand-KokoroArchive -WorkDir $w1 -ArchiveName 'a.tar.bz2' -StagingName 'stage' -Wanted $fixtureFiles
    Assert-True ($staged.Count -eq 6) 'six wanted files are staged'
    Assert-True ([IO.File]::ReadAllText($staged['voices.bin']) -eq 'pretend voices') 'voices.bin is the top-level one, not the one in espeak-ng-data'
    Assert-True ([IO.File]::ReadAllText($staged['LICENSE']) -eq 'Apache-2.0 text') 'LICENSE is the top-level one, not the one in espeak-ng-data'
    $stagedAll = @(Get-ChildItem -LiteralPath (Join-Path $w1 'stage') -Recurse -Force -File | ForEach-Object { $_.FullName })
    Assert-True (@($stagedAll | Where-Object { $_ -like '*espeak*' }).Count -eq 0) 'the espeak-ng-data folder is never extracted'
    Assert-True (@($stagedAll | Where-Object { $_ -like '*README.md' }).Count -eq 0) 'unlisted files are never extracted'
    Assert-True ((Get-Location).Path -eq $before) 'the caller working directory is restored'

    # a wanted file with the wrong exact size is refused
    $w2 = New-TempDir 'w-size'
    Copy-Item -LiteralPath $okArchive -Destination (Join-Path $w2 'a.tar.bz2')
    $wrongSize = @($fixtureFiles | ForEach-Object { @{ Name = $_.Name; Size = $_.Size } })
    $wrongSize[2].Size = 99
    $threw = $false
    try { Expand-KokoroArchive -WorkDir $w2 -ArchiveName 'a.tar.bz2' -StagingName 'stage' -Wanted $wrongSize | Out-Null } catch { $threw = $true }
    Assert-True $threw 'a wanted file with the wrong size is refused'

    # a wanted file missing from the archive is refused
    $missSrc = New-TempDir 'fx-miss-src'
    Write-Fixture (Join-Path $missSrc 'top\model.int8.onnx') 'pretend model weights'
    $w3 = New-TempDir 'w-miss'
    New-TarBz2 -WorkDir $missSrc -ArchiveName 'a.tar.bz2' -Members @('top')
    Move-Item -LiteralPath (Join-Path $missSrc 'a.tar.bz2') -Destination (Join-Path $w3 'a.tar.bz2')
    $threw = $false
    try { Expand-KokoroArchive -WorkDir $w3 -ArchiveName 'a.tar.bz2' -StagingName 'stage' -Wanted $fixtureFiles | Out-Null } catch { $threw = $true }
    Assert-True $threw 'an archive missing a wanted file is refused'

    # hostile entry names: refuse the whole archive, extract nothing, nothing escapes
    $abs = Join-Path $root 'abs-target.txt'
    [IO.File]::WriteAllText($abs, 'absolute')
    $hostile = @(
        @{ Label = 'parent-directory (..)'; Member = '../evil.txt' },
        @{ Label = 'absolute path with a drive colon'; Member = $abs }
    )
    foreach ($h in $hostile) {
        $hsrc = New-TempDir ('fx-h-' + [guid]::NewGuid().ToString('N'))
        $inner = Join-Path $hsrc 'inner'
        New-Item -ItemType Directory -Path $inner | Out-Null
        Write-Fixture (Join-Path $hsrc 'evil.txt') 'evil'
        Copy-Item -LiteralPath $top -Destination (Join-Path $inner 'kokoro-fixture') -Recurse
        $members = @('kokoro-fixture', $h.Member)
        New-TarBz2 -WorkDir $inner -ArchiveName 'h.tar.bz2' -Members $members -KeepPaths
        $wh = New-TempDir ('w-h-' + [guid]::NewGuid().ToString('N'))
        Move-Item -LiteralPath (Join-Path $inner 'h.tar.bz2') -Destination (Join-Path $wh 'a.tar.bz2')
        $threw = $false; $msg = ''
        try { Expand-KokoroArchive -WorkDir $wh -ArchiveName 'a.tar.bz2' -StagingName 'stage' -Wanted $fixtureFiles | Out-Null } catch { $threw = $true; $msg = $_.Exception.Message }
        Assert-True ($threw -and $msg -match 'Unsafe path') "archive with a $($h.Label) entry is refused for its path"
        Assert-True (-not (Test-Path -LiteralPath (Join-Path $wh 'stage'))) "nothing is extracted for the $($h.Label) archive"
        Assert-True (-not (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $wh) 'evil.txt'))) "no file escaped for the $($h.Label) archive"
    }

    # root-level layout (files directly at the archive root) works too
    $rootSrc = New-TempDir 'fx-root-src'
    foreach ($n in @('model.int8.onnx', 'voices.bin', 'tokens.txt', 'lexicon-us-en.txt', 'lexicon-gb-en.txt', 'LICENSE')) { Copy-Item -LiteralPath (Join-Path $top $n) -Destination (Join-Path $rootSrc $n) }
    $wr = New-TempDir 'w-root'
    New-TarBz2 -WorkDir $rootSrc -ArchiveName 'a.tar.bz2' -Members @('model.int8.onnx', 'voices.bin', 'tokens.txt', 'lexicon-us-en.txt', 'lexicon-gb-en.txt', 'LICENSE')
    Move-Item -LiteralPath (Join-Path $rootSrc 'a.tar.bz2') -Destination (Join-Path $wr 'a.tar.bz2')
    $stagedRoot = Expand-KokoroArchive -WorkDir $wr -ArchiveName 'a.tar.bz2' -StagingName 'stage' -Wanted $fixtureFiles
    Assert-True ($stagedRoot.Count -eq 6) 'a root-level archive layout is accepted'

    # the same file name twice (root and top folder) refuses the archive
    $dupSrc = New-TempDir 'fx-dup-src'
    Copy-Item -LiteralPath $top -Destination (Join-Path $dupSrc 'kokoro-fixture') -Recurse
    Copy-Item -LiteralPath (Join-Path $top 'LICENSE') -Destination (Join-Path $dupSrc 'LICENSE')
    $wd = New-TempDir 'w-dup'
    New-TarBz2 -WorkDir $dupSrc -ArchiveName 'a.tar.bz2' -Members @('kokoro-fixture', 'LICENSE')
    Move-Item -LiteralPath (Join-Path $dupSrc 'a.tar.bz2') -Destination (Join-Path $wd 'a.tar.bz2')
    $threw = $false; $msg = ''
    try { Expand-KokoroArchive -WorkDir $wd -ArchiveName 'a.tar.bz2' -StagingName 'stage' -Wanted $fixtureFiles | Out-Null } catch { $threw = $true; $msg = $_.Exception.Message }
    Assert-True ($threw -and $msg -match 'more than one LICENSE') 'a duplicate wanted file name refuses the archive'
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $wd 'stage'))) 'nothing is extracted for a duplicate-name archive'

    Write-Host 'Invoke-VoiceSetup (local fixtures, injected pins and downloader)'
    $pins = @{
        Archive = @{ Name = 'kokoro-fixture.tar.bz2'; Url = 'https://example.invalid/kokoro-fixture.tar.bz2'; Size = (Get-Item $okArchive).Length; Sha256 = (Get-Sha $okArchive) }
        Files   = $fixtureFiles
    }
    $okDownloader = { param($Url, $OutFile) Copy-Item -LiteralPath $okArchive -Destination $OutFile }
    $noDl = { param($Url, $OutFile) throw 'this step must not download' }

    # success path
    $voice = Join-Path $root 'voice-ok'
    $rc = Invoke-VoiceSetup -VoiceDir $voice -Pins $pins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 0) 'install with a matching fixture returns 0'
    $kdir = Join-Path $voice 'kokoro'
    Assert-True ((Get-DirNames $kdir | Sort-Object) -join ',' -eq 'lexicon-gb-en.txt,lexicon-us-en.txt,LICENSE,model.int8.onnx,tokens.txt,voices.bin') 'kokoro folder holds exactly the six files'
    Assert-True ((Get-DirNames $voice) -join ',' -eq 'kokoro') 'nothing else lands in the voice folder'
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $kdir 'espeak-ng-data'))) 'espeak-ng-data is never copied'
    Assert-True ([IO.File]::ReadAllText((Join-Path $kdir 'voices.bin')) -eq 'pretend voices') 'installed voices.bin is the right one'

    # a successful install removes the marker left by an unfinished load, so Milo tries the voice again
    $voiceM = New-TempDir 'voice-marker'
    Write-Fixture (Join-Path $voiceM 'kokoro-loading.marker') 'left over'
    $rc = Invoke-VoiceSetup -VoiceDir $voiceM -Pins $pins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 0) 'install with a left-over marker returns 0'
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $voiceM 'kokoro-loading.marker'))) 'a successful install removes the load marker'

    # a failed install leaves the marker alone (the files did not change, so the voice stays off)
    $voiceMf = New-TempDir 'voice-marker-fail'
    Write-Fixture (Join-Path $voiceMf 'kokoro-loading.marker') 'left over'
    $badHashPinsM = @{ Archive = @{ Name = $pins.Archive.Name; Url = $pins.Archive.Url; Size = $pins.Archive.Size; Sha256 = ('e' * 64) }; Files = $fixtureFiles }
    $rc = Invoke-VoiceSetup -VoiceDir $voiceMf -Pins $badHashPinsM -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 1 -and (Test-Path -LiteralPath (Join-Path $voiceMf 'kokoro-loading.marker'))) 'a failed install keeps the load marker'

    # -VerifyOnly success and no download
    $rc = Invoke-VoiceSetup -VoiceDir $voice -Pins $pins -Downloader $noDl -VerifyOnly 6>$null
    Assert-True ($rc -eq 0) '-VerifyOnly passes on matching files and downloads nothing'

    # -VerifyOnly mismatch does not delete
    [IO.File]::WriteAllText((Join-Path $kdir 'voices.bin'), 'tampered, wrong size')
    $rc = Invoke-VoiceSetup -VoiceDir $voice -Pins $pins -Downloader $noDl -VerifyOnly 6>$null
    Assert-True ($rc -eq 1) '-VerifyOnly reports a wrong size with exit code 1'
    Assert-True (Test-Path -LiteralPath (Join-Path $kdir 'voices.bin')) '-VerifyOnly does not delete a mismatching file'

    # -VerifyOnly with one file missing
    [IO.File]::WriteAllText((Join-Path $kdir 'voices.bin'), 'pretend voices')
    Remove-Item -LiteralPath (Join-Path $kdir 'LICENSE')
    $rc = Invoke-VoiceSetup -VoiceDir $voice -Pins $pins -Downloader $noDl -VerifyOnly 6>$null
    Assert-True ($rc -eq 1) '-VerifyOnly fails when one file is missing'

    # -VerifyOnly on an empty folder
    $empty = New-TempDir 'voice-empty'
    $rc = Invoke-VoiceSetup -VoiceDir $empty -Pins $pins -Downloader $noDl -VerifyOnly 6>$null
    Assert-True ($rc -eq 1) '-VerifyOnly on an empty folder exits 1'
    Assert-True ((Get-DirNames $empty).Count -eq 0) '-VerifyOnly creates nothing'

    # wrong archive size: nothing lands in the voice folder
    $badSizePins = @{ Archive = @{ Name = $pins.Archive.Name; Url = $pins.Archive.Url; Size = 5; Sha256 = $pins.Archive.Sha256 }; Files = $fixtureFiles }
    $voice2 = New-TempDir 'voice-size'
    $rc = Invoke-VoiceSetup -VoiceDir $voice2 -Pins $badSizePins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 1) 'wrong archive size fails with 1'
    Assert-True ((Get-DirNames $voice2).Count -eq 0) 'wrong archive size installs nothing'

    # wrong archive hash: voice folder untouched, existing file preserved
    $badHashPins = @{ Archive = @{ Name = $pins.Archive.Name; Url = $pins.Archive.Url; Size = $pins.Archive.Size; Sha256 = ('f' * 64) }; Files = $fixtureFiles }
    $voice3 = New-TempDir 'voice-hash'
    Write-Fixture (Join-Path $voice3 'kokoro\keep.txt') 'keep'
    $rc = Invoke-VoiceSetup -VoiceDir $voice3 -Pins $badHashPins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 1) 'wrong archive hash fails with 1'
    Assert-True ((Get-DirNames (Join-Path $voice3 'kokoro')) -join ',' -eq 'keep.txt') 'wrong archive hash installs nothing'

    # verification happens before extraction: a wrong-hash archive never reaches tar
    $script:tarCalls = 0
    $origInvokeTar = ${function:Invoke-Tar}
    function Invoke-Tar { $script:tarCalls++; & $origInvokeTar @args }
    $voice3b = New-TempDir 'voice-hash-notar'
    $rc = Invoke-VoiceSetup -VoiceDir $voice3b -Pins $badHashPins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 1 -and $script:tarCalls -eq 0) 'a wrong-hash archive is never opened by tar'
    $rc = Invoke-VoiceSetup -VoiceDir $voice3b -Pins $badSizePins -Downloader $okDownloader 6>$null
    Assert-True ($rc -eq 1 -and $script:tarCalls -eq 0) 'a wrong-size archive is never opened by tar'
    Set-Item -Path function:Invoke-Tar -Value $origInvokeTar

    # a missing tar.exe fails BEFORE any download
    $origGetTar = ${function:Get-TarExe}
    function Get-TarExe { throw 'tar.exe was not found. (test)' }
    $script:downloads = 0
    $countDl = { param($Url, $OutFile) $script:downloads++ }
    $voice3c = New-TempDir 'voice-notar'
    $rc = Invoke-VoiceSetup -VoiceDir $voice3c -Pins $pins -Downloader $countDl 6>$null
    Set-Item -Path function:Get-TarExe -Value $origGetTar
    Assert-True ($rc -eq 1 -and $script:downloads -eq 0) 'a missing tar.exe fails before downloading anything'
    Assert-True ((Get-DirNames $voice3c).Count -eq 0) 'a missing tar.exe installs nothing'

    # hostile archive with a matching pinned hash: still refused, nothing installed
    $esrc = New-TempDir 'fx-evil-src'
    $einner = Join-Path $esrc 'inner'
    New-Item -ItemType Directory -Path $einner | Out-Null
    Write-Fixture (Join-Path $esrc 'evil.txt') 'evil'
    Copy-Item -LiteralPath $top -Destination (Join-Path $einner 'kokoro-fixture') -Recurse
    New-TarBz2 -WorkDir $einner -ArchiveName 'evil.tar.bz2' -Members @('kokoro-fixture', '../evil.txt') -KeepPaths
    $evilArchive = Join-Path $einner 'evil.tar.bz2'
    $evilPins = @{ Archive = @{ Name = 'e.tar.bz2'; Url = 'https://example.invalid/e.tar.bz2'; Size = (Get-Item $evilArchive).Length; Sha256 = (Get-Sha $evilArchive) }; Files = $fixtureFiles }
    $evilDl = { param($Url, $OutFile) Copy-Item -LiteralPath $evilArchive -Destination $OutFile }
    $voice4 = New-TempDir 'voice-evil'
    $rc = Invoke-VoiceSetup -VoiceDir $voice4 -Pins $evilPins -Downloader $evilDl 6>$null
    Assert-True ($rc -eq 1) 'a path-traversal archive fails with 1 even when its hash matches'
    Assert-True ((Get-DirNames $voice4).Count -eq 0) 'a path-traversal archive installs nothing'

    # non-https url is refused before downloading
    $httpPins = @{ Archive = @{ Name = 'z.tar.bz2'; Url = 'http://example.invalid/z.tar.bz2'; Size = 1; Sha256 = ('a' * 64) }; Files = $fixtureFiles }
    $voice5 = New-TempDir 'voice-http'
    $rc = Invoke-VoiceSetup -VoiceDir $voice5 -Pins $httpPins -Downloader $noDl 6>$null
    Assert-True ($rc -eq 1) 'a non-https url is refused'

    # temp folder is cleaned up
    $leftover = @(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Directory -Filter 'milo-voice-dl-*' -ErrorAction SilentlyContinue)
    Assert-True ($leftover.Count -eq 0) 'download temp folders are cleaned up'

    Write-Host 'Failure handling during install'
    function Invoke-Capture([hashtable]$Splat) {
        $items = @(Invoke-VoiceSetup @Splat 6>&1)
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
        $k = Join-Path $d 'kokoro'
        foreach ($n in @('model.int8.onnx', 'voices.bin', 'tokens.txt', 'lexicon-us-en.txt', 'lexicon-gb-en.txt', 'LICENSE')) { Write-Fixture (Join-Path $k $n) "OLD $n" }
        return $d
    }
    $splatBase = @{ Pins = $pins; Downloader = $okDownloader }

    # (a) a locked destination file fails the run and never prints the success line
    $vLock = New-OldVoiceDir 'voice-lock'
    $lock = [IO.File]::Open((Join-Path $vLock 'kokoro\tokens.txt'), 'Open', 'Read', 'None')
    try {
        $r = Invoke-Capture ($splatBase + @{ VoiceDir = $vLock })
    } finally { $lock.Dispose() }
    Assert-True ($r.Rc -eq 1) 'a locked destination file returns 1'
    Assert-True ($r.Text -notmatch 'Voice is set up\.') 'a locked destination never prints the success line'
    Assert-True ($r.Text -match 'tokens\.txt') 'a locked destination failure names the file'
    $allOld = $true
    foreach ($n in @('model.int8.onnx', 'voices.bin', 'tokens.txt', 'lexicon-us-en.txt', 'lexicon-gb-en.txt', 'LICENSE')) {
        if ([IO.File]::ReadAllText((Join-Path $vLock "kokoro\$n")) -ne "OLD $n") { $allOld = $false }
    }
    Assert-True $allOld 'a failed swap restores ALL six old files'
    Assert-True ((Get-DirNames (Join-Path $vLock 'kokoro')).Count -eq 6) 'a failed swap leaves exactly the six old files (no .milo-part or .milo-old)'

    # (a2) a failure part-way through a mostly fresh install leaves no partial set
    $vFresh = New-TempDir 'voice-freshfail'
    Write-Fixture (Join-Path $vFresh 'kokoro\tokens.txt') 'OLD tokens.txt'
    $held = [IO.File]::Open((Join-Path $vFresh 'kokoro\tokens.txt'), 'Open', 'Read', 'None')
    try {
        $r = Invoke-Capture ($splatBase + @{ VoiceDir = $vFresh })
    } finally { $held.Dispose() }
    Assert-True ($r.Rc -eq 1) 'a failed mostly-fresh install returns 1'
    Assert-True ($r.Text -notmatch 'Voice is set up\.') 'a failed mostly-fresh install never prints the success line'
    Assert-True ((Get-DirNames (Join-Path $vFresh 'kokoro')) -join ',' -eq 'tokens.txt') 'a failed install removes every new file it placed'
    Assert-True ([IO.File]::ReadAllText((Join-Path $vFresh 'kokoro\tokens.txt')) -eq 'OLD tokens.txt') 'the file that was already there is untouched'

    # (b) failure while staging leaves the voice folder byte-identical
    $vStage = New-OldVoiceDir 'voice-stagefail'
    $blocker = [IO.File]::Open((Join-Path $vStage 'kokoro\model.int8.onnx.milo-part'), 'Create', 'ReadWrite', 'None')
    try {
        $before = Get-Snapshot (Join-Path $vStage 'kokoro')
        $r = Invoke-Capture ($splatBase + @{ VoiceDir = $vStage })
        $after = Get-Snapshot (Join-Path $vStage 'kokoro')
    } finally { $blocker.Dispose() }
    Assert-True ($r.Rc -eq 1) 'failure while staging returns 1'
    Assert-True ($r.Text -notmatch 'Voice is set up\.') 'failure while staging never prints the success line'
    Assert-True ($before -eq $after) 'failure while staging leaves the voice folder byte-identical'

    # (c) success prints the success line; honest -VerifyOnly wording
    $vOk = New-TempDir 'voice-ok2'
    $r = Invoke-Capture ($splatBase + @{ VoiceDir = $vOk })
    Assert-True ($r.Rc -eq 0 -and $r.Text -match 'Voice is set up\.') 'success prints "Voice is set up."'
    $r = Invoke-Capture @{ VoiceDir = $vOk; Pins = $pins; Downloader = $noDl; VerifyOnly = $true }
    Assert-True ($r.Rc -eq 0) '-VerifyOnly passes on a fresh install'
    Assert-True ($r.Text -match 'not hash-checked') '-VerifyOnly says the contents are not hash-checked'

    # (d) dot-sourcing must not leak strict mode into the caller
    $leak = $false
    try { $null = $miloUndefinedVariable } catch { $leak = $true }
    Assert-True (-not $leak) 'dot-sourcing does not leave Set-StrictMode on in the caller'

    # (e) .gitignore keeps model files out of the repo
    $repo = Split-Path -Parent $PSScriptRoot
    if (Get-Command git -ErrorAction SilentlyContinue) {
        foreach ($p in @('voice/kokoro/model.int8.onnx', 'voice/kokoro/voices.bin')) {
            & git -C $repo check-ignore -q -- $p 2>$null
            Assert-True ($LASTEXITCODE -eq 0) ".gitignore hides $p"
        }
    }

    Write-Host 'Script as a separate process (-VerifyOnly on an empty folder)'
    $voiceProc = New-TempDir 'voice-proc'
    $hostExe = (Get-Process -Id $PID).Path
    $env:MILO_VOICE_DIR = $voiceProc
    try {
        & $hostExe -NoProfile -ExecutionPolicy Bypass -File $scriptPath -VerifyOnly *> $null
        $code = $LASTEXITCODE
    } finally { Remove-Item Env:\MILO_VOICE_DIR -ErrorAction SilentlyContinue }
    Assert-True ($code -eq 1) 'script -VerifyOnly exits 1 on an empty folder'
    Assert-True ((Get-DirNames $voiceProc).Count -eq 0) 'script -VerifyOnly created nothing'
}
finally {
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host "$script:passes passed, $script:failures failed"
if ($script:failures -gt 0) { exit 1 }
exit 0
