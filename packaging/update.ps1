# Updates the SimpleSim program files in THIS folder (the folder of the unzipped download).
# It runs only when you start it (double-click "Update SimpleSim.cmd"). SimpleSim itself
# never goes online. Your settings, own materials and recovery copies are in
# %APPDATA%\SimpleSim and are not touched.
#
# Switches for tests:
#   -DryRun         ask the question and say what would happen; download and change nothing
#   -FromFile <zip> use this zip file instead of downloading
#   -TestFail       force a failure after the new files are copied (proves the old ones come back)
param(
    [switch]$DryRun,
    [string]$FromFile = '',
    [switch]$TestFail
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
Write-Host "  1 = newest release (there is none before version 1.0)"
Write-Host "  2 = latest build (use this one until version 1.0)"
$choice = Read-Host "Type 1 or 2 (anything else stops)"
switch ($choice.Trim()) {
    '1' { $url = "$repo/latest/download/$file"; $what = 'the newest release' }
    '2' { $url = "$repo/download/latest/$file"; $what = 'the latest build' }
    default { Write-Host "Nothing was changed."; exit 0 }
}

$running = Get-Process -ErrorAction SilentlyContinue |
    Where-Object { $_.ProcessName -in 'simplesim', 'simplesim-bridge', 'simplesim-cli' }
if ($running) {
    Write-Host "SimpleSim is running. Close it, then run the update again."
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
            Write-Host "Could not download $what. Check the internet connection. ($url)"
            Write-Host "If you typed 1: there is no release before version 1.0. Run the update again and type 2."
            exit 1
        }
    }
    $new = Join-Path $work 'new'
    Expand-Archive -LiteralPath $zip -DestinationPath $new
    $src = Join-Path $new 'SimpleSim'
    if (-not (Test-Path (Join-Path $src 'simplesim.exe'))) {
        Write-Host "The downloaded file is not a SimpleSim package. Nothing was changed."
        exit 1
    }

    $answer = Read-Host "Replace the program files in this folder with $what now? Type y for yes"
    if ($answer.Trim().ToLower() -ne 'y') { Write-Host "Nothing was changed."; exit 0 }

    # The old files are moved to a backup folder first. If anything fails, they are moved
    # back, so the folder is never left half old and half new.
    # "Update SimpleSim.cmd" is not replaced: it is running now.
    $names = @(Get-ChildItem -LiteralPath $src | Where-Object { $_.Name -ne 'Update SimpleSim.cmd' } | ForEach-Object { $_.Name })
    $backup = Join-Path $here '.update-backup'
    if (Test-Path $backup) { Remove-Item -Recurse -Force $backup }
    New-Item -ItemType Directory -Force $backup | Out-Null
    try {
        foreach ($n in $names) {
            $old = Join-Path $here $n
            if (Test-Path -LiteralPath $old) { Move-Item -LiteralPath $old -Destination (Join-Path $backup $n) }
        }
        foreach ($n in $names) {
            Copy-Item -LiteralPath (Join-Path $src $n) -Destination $here -Recurse -Force
        }
        if ($TestFail) { throw "forced failure for the test" }
    } catch {
        Write-Host ""
        Write-Host "The update failed ($($_.Exception.Message)). Putting the old files back."
        try {
            foreach ($n in $names) {
                $cur = Join-Path $here $n
                if (Test-Path -LiteralPath $cur) { Remove-Item -LiteralPath $cur -Recurse -Force }
                $saved = Join-Path $backup $n
                if (Test-Path -LiteralPath $saved) { Move-Item -LiteralPath $saved -Destination $cur }
            }
            Remove-Item -Recurse -Force $backup
            Write-Host "The old files are back. Nothing was changed. Close other programs that use this folder and try again."
        } catch {
            Write-Host "The old files could not all be put back: $($_.Exception.Message)"
            Write-Host "They are safe in the folder $backup. Move them back by hand, or unzip a new download."
        }
        exit 1
    }
    Remove-Item -Recurse -Force $backup
    Write-Host ""
    Write-Host "Done. Start SimpleSim with: $(Join-Path $here 'simplesim.exe')"
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
