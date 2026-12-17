# Updates this folder from GitHub and downloads the newest SimpleSim build into app\.
# Run by double-clicking "Update SimpleSim.cmd". No programming tools needed except Git.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

Write-Host "== Updating the project folder"
if (Get-Command git -ErrorAction SilentlyContinue) {
    $branch = (git rev-parse --abbrev-ref HEAD).Trim()
    if ($branch -eq 'main') {
        git pull --ff-only
        if ($LASTEXITCODE -ne 0) { Write-Warning "Could not update the folder (it has local changes). Ask Claude to sort it out. Continuing with the download." }
    } else {
        Write-Warning "The folder is on branch '$branch', not main, so it was not updated. Continuing with the download."
    }
} else {
    Write-Warning "Git is not installed, so the folder was not updated. Continuing with the download."
}

Write-Host "== Downloading the newest build"
$url = 'https://github.com/jodonnell-me/SimpleSim/releases/download/latest/SimpleSim-windows-x64.zip'
$tmp = Join-Path $env:TEMP 'SimpleSim-latest.zip'
try {
    Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing
} catch {
    Write-Error "Could not download the newest build. Check the internet connection, or there may be no build yet. ($url)"
    exit 1
}

if (Get-Process simplesim -ErrorAction SilentlyContinue) {
    Write-Error "SimpleSim is running. Close it, then run the update again."
    exit 1
}

$app = Join-Path $root 'app'
if (Test-Path $app) { Remove-Item -Recurse -Force $app }
Expand-Archive -Path $tmp -DestinationPath $app
Remove-Item -Force $tmp

Write-Host ""
Write-Host "Done. Run: $app\SimpleSim\simplesim.exe"
