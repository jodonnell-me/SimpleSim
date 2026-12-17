# Download the Gmsh SDK (GPL-2.0-or-later) into third_party/gmsh, where SimpleSim
# finds it when run from this repository. Usage:  powershell -File scripts/fetch-gmsh.ps1
param([string]$Version = "4.13.1")
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $root "third_party"
$name = "gmsh-$Version-Windows64-sdk"
$zip = Join-Path $dest "$name.zip"
New-Item -ItemType Directory -Force $dest | Out-Null
Write-Host "Downloading $name ..."
Invoke-WebRequest -Uri "https://gmsh.info/bin/Windows/$name.zip" -OutFile $zip -UseBasicParsing
$tmp = Join-Path $dest "extract"
if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
Expand-Archive -Path $zip -DestinationPath $tmp
$target = Join-Path $dest "gmsh"
if (Test-Path $target) { Remove-Item -Recurse -Force $target }
Move-Item (Join-Path $tmp $name) $target
Remove-Item -Recurse -Force $tmp
Remove-Item -Force $zip
Write-Host "Gmsh SDK installed in $target"
Get-ChildItem (Join-Path $target "lib") -Filter "*.dll" | ForEach-Object { Write-Host "  $($_.FullName)" }
