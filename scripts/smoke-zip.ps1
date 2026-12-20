# Checks the Windows zip the way a user gets it: unzips it into a NEW folder and tests
# the programs from there (not from dist\SimpleSim). Used by the pull-request check
# (package.yml), the "latest" build and the release.
param(
    [string]$Zip = "dist\SimpleSim-windows-x64.zip",
    [string]$Work = "",
    [string]$GmshVersion = "4.13.1"
)
$ErrorActionPreference = 'Stop'
if (-not $Work) { $Work = Join-Path ([IO.Path]::GetTempPath()) ("simplesim-smoke-" + [guid]::NewGuid().ToString('N')) }
New-Item -ItemType Directory -Force $Work | Out-Null
Expand-Archive -LiteralPath $Zip -DestinationPath $Work
$d = Join-Path $Work 'SimpleSim'

function Fail($m) { throw "SMOKE TEST FAILED: $m" }
function Run($exe, [string[]]$a) {
    $text = & (Join-Path $d $exe) @a 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) { Fail "$exe $($a -join ' ') exited with $LASTEXITCODE`n$text" }
    Write-Host $text
    return $text
}

# 1. Every file the package must hold.
$files = @(
    'simplesim.exe', 'simplesim-cli.exe', 'simplesim-bridge.exe',
    'README.md', 'LICENSE', 'CHANGELOG.md', 'Read me first.txt', 'RELEASE-NOTES.md',
    'Update SimpleSim.cmd', 'update.ps1',
    'gmsh\LICENSE.txt', 'gmsh\SOURCE.txt', "gmsh\gmsh-$GmshVersion-source.tgz",
    'examples\examples.json', 'examples\bracket.step', 'examples\plate-2d.ssim',
    'examples\plate-with-hole.ssim'
)
foreach ($f in $files) { if (-not (Test-Path (Join-Path $d $f))) { Fail "the zip has no $f" } }
if (-not (Get-ChildItem (Join-Path $d 'gmsh\lib') -Filter 'gmsh-*.dll')) { Fail "the zip has no Gmsh library" }
if ((Get-Item (Join-Path $d "gmsh\gmsh-$GmshVersion-source.tgz")).Length -lt 1MB) { Fail "the Gmsh source file is too small" }
if (-not (Test-Path (Join-Path $d 'THIRD-PARTY-LICENSES.txt'))) {
    Write-Warning "THIRD-PARTY-LICENSES.txt is not in the zip yet (required once issue #250 has merged)."
}

# 2. The programs start, find Gmsh and solve an example.
Run 'simplesim-cli.exe' @('--version') | Out-Null
Run 'simplesim-bridge.exe' @('--version') | Out-Null
Run 'simplesim-cli.exe' @('gmsh') | Out-Null
$p = Start-Process -FilePath (Join-Path $d 'simplesim.exe') -ArgumentList '--version' -Wait -PassThru -NoNewWindow
if ($p.ExitCode -ne 0) { Fail "simplesim.exe --version exited with $($p.ExitCode)" }
$solve = Run 'simplesim-cli.exe' @('solve', (Join-Path $d 'examples\plate-2d.ssim'))
if ($solve -notmatch 'Maximum von Mises stress: [0-9.]+ MPa') { Fail "no stress result line from the solve" }
Run 'simplesim-cli.exe' @('import', (Join-Path $d 'examples\bracket.step'), (Join-Path $Work 'bracket.ssim')) | Out-Null
Run 'simplesim-cli.exe' @('info', (Join-Path $Work 'bracket.ssim')) | Out-Null

# 3. The window opens an example, runs it and draws a full picture.
$bmp = Join-Path $Work 'example.bmp'
$p = Start-Process -FilePath (Join-Path $d 'simplesim.exe') -ArgumentList '--screenshot', $bmp, '--run', (Join-Path $d 'examples\plate-with-hole.ssim') -Wait -PassThru -NoNewWindow
if ($p.ExitCode -ne 0) { Fail "simplesim.exe --screenshot --run exited with $($p.ExitCode)" }
if (-not (Test-Path $bmp) -or (Get-Item $bmp).Length -lt 1MB) { Fail "the picture is missing or too small" }

# 4. The update script: parses, asks, and (with a dry run) changes nothing.
$upd = Join-Path $d 'update.ps1'
$errs = $null
[System.Management.Automation.Language.Parser]::ParseFile($upd, [ref]$null, [ref]$errs) | Out-Null
if ($errs.Count -gt 0) { Fail "update.ps1 does not parse: $errs" }
function Update($inputText, [string[]]$extra) {
    $text = $inputText | & pwsh -NoProfile -File $upd @extra 2>&1 | Out-String
    Write-Host $text
    return @{ Code = $LASTEXITCODE; Text = $text }
}
$r = Update "1" @('-DryRun')
if ($r.Code -ne 0 -or $r.Text -notmatch 'releases/latest/download/SimpleSim-windows-x64\.zip') { Fail "update.ps1 choice 1 did not name the newest release" }
$r = Update "2" @('-DryRun')
if ($r.Code -ne 0 -or $r.Text -notmatch 'releases/download/latest/SimpleSim-windows-x64\.zip') { Fail "update.ps1 choice 2 did not name the latest build" }
$r = Update "x" @('-DryRun')
if ($r.Code -ne 0 -or $r.Text -notmatch 'Nothing was changed') { Fail "update.ps1 did not stop on a wrong choice" }

# 5. A real replace from the local zip (no internet): a stale file goes, a deleted folder returns,
#    the user's own file stays, and answering n changes nothing.
New-Item -ItemType Directory -Force (Join-Path $d 'gmsh') | Out-Null
Set-Content (Join-Path $d 'gmsh\stale.txt') 'old'
Remove-Item -Recurse -Force (Join-Path $d 'examples')
Set-Content (Join-Path $d 'mine.txt') 'keep'
$r = Update "1`nn" @('-FromFile', (Resolve-Path $Zip).Path)
if (Test-Path (Join-Path $d 'examples')) { Fail "update.ps1 changed files after the answer n" }
# A forced failure after the copy: the old files must come back exactly.
$r = Update "1`ny" @('-FromFile', (Resolve-Path $Zip).Path, '-TestFail')
if ($r.Code -eq 0) { Fail "update.ps1 -TestFail did not fail" }
if ($r.Text -notmatch 'old files are back') { Fail "update.ps1 did not say the old files are back" }
if (-not (Test-Path (Join-Path $d 'gmsh\stale.txt'))) { Fail "the failed update did not restore the old gmsh folder" }
if (Test-Path (Join-Path $d 'examples')) { Fail "the failed update left new files behind" }
if (-not (Test-Path (Join-Path $d 'simplesim.exe')) -or -not (Test-Path (Join-Path $d 'mine.txt'))) { Fail "the failed update lost a file" }
if (Test-Path (Join-Path $d '.update-backup')) { Fail "the failed update left its backup folder" }
$r = Update "1`ny" @('-FromFile', (Resolve-Path $Zip).Path)
if (Test-Path (Join-Path $d '.update-backup')) { Fail "the update left its backup folder" }
if ($r.Code -ne 0) { Fail "update.ps1 from file failed" }
if (Test-Path (Join-Path $d 'gmsh\stale.txt')) { Fail "update.ps1 left a stale file in gmsh" }
if (-not (Test-Path (Join-Path $d 'examples\examples.json'))) { Fail "update.ps1 did not restore examples" }
if (-not (Test-Path (Join-Path $d 'mine.txt'))) { Fail "update.ps1 removed a file it does not own" }
Run 'simplesim-cli.exe' @('--version') | Out-Null

Write-Host "Smoke test passed: $Zip"
