# Updates the SimpleSim program files in THIS folder (the folder of the unzipped download).
# It runs only when you start it (double-click "Update SimpleSim.cmd"). SimpleSim itself
# never goes online. Your settings, own materials and recovery copies are in
# %APPDATA%\SimpleSim and are not touched.
#
# Switches for tests:
#   -DryRun         ask the question and say what would happen; download and change nothing
#   -FromFile <zip> use this zip file instead of downloading
param(
    [switch]$DryRun,
    [string]$FromFile = ''
)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$repo = 'https://github.com/jodonnell-me/SimpleSim/releases'
$file = 'SimpleSim-windows-x64.zip'

if (-not (Test-Path (Join-Path $here 'simplesim.exe'))) {
    throw "This update file must stay in the SimpleSim folder, next to simplesim.exe."
}

Write-Host "Update SimpleSim in: $here"
Write-Host ""
Write-Host "  1 = newest release (tested; best for most people)"
Write-Host "  2 = latest build (newest changes, less tested)"
$choice = Read-Host "Type 1 or 2 (anything else stops)"
switch ($choice.Trim()) {
    '1' { $url = "$repo/latest/download/$file"; $what = 'the newest release' }
    '2' { $url = "$repo/download/latest/$file"; $what = 'the latest build' }
    default { Write-Host "Nothing was changed."; exit 0 }
}

$running = Get-Process -ErrorAction SilentlyContinue |
    Where-Object { $_.ProcessName -in 'simplesim', 'simplesim-bridge', 'simplesim-cli' }
if ($running) {
    Write-Error "SimpleSim is running. Close it, then run the update again."
    exit 1
}

if ($DryRun) {
    Write-Host "Dry run: would download $what from $url"
    Write-Host "Dry run: would replace the program files in $here. Nothing was downloaded or changed."
    exit 0
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("SimpleSim-update-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $work | Out-Null
try {
    $zip = Join-Path $work $file
    if ($FromFile) {
        Copy-Item -LiteralPath $FromFile -Destination $zip
    } else {
        Write-Host "Downloading $what ..."
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $ProgressPreference = 'SilentlyContinue'
        try {
            Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
        } catch {
            Write-Error "Could not download $what. Check the internet connection. ($url)"
            exit 1
        }
    }
    $new = Join-Path $work 'new'
    Expand-Archive -LiteralPath $zip -DestinationPath $new
    $src = Join-Path $new 'SimpleSim'
    if (-not (Test-Path (Join-Path $src 'simplesim.exe'))) {
        Write-Error "The downloaded file is not a SimpleSim package. Nothing was changed."
        exit 1
    }

    $answer = Read-Host "Replace the program files in this folder with $what now? Type y for yes"
    if ($answer.Trim().ToLower() -ne 'y') { Write-Host "Nothing was changed."; exit 0 }

    # Folders are replaced as a whole, so old files do not stay behind.
    foreach ($dir in 'gmsh', 'examples') {
        $old = Join-Path $here $dir
        if (Test-Path $old) { Remove-Item -Recurse -Force $old }
    }
    # "Update SimpleSim.cmd" is not replaced: it is running now.
    Get-ChildItem -LiteralPath $src | Where-Object { $_.Name -ne 'Update SimpleSim.cmd' } |
        Copy-Item -Destination $here -Recurse -Force
    Write-Host ""
    Write-Host "Done. Start SimpleSim with: $(Join-Path $here 'simplesim.exe')"
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
