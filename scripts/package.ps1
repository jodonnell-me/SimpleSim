# Builds the Windows package: dist\SimpleSim\ and dist\SimpleSim-windows-x64.zip
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo build --release --workspace
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$out = Join-Path $root 'dist\SimpleSim'
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force $out | Out-Null

Copy-Item target\release\simplesim.exe $out
Copy-Item target\release\simplesim-cli.exe $out
Copy-Item README.md, LICENSE, CHANGELOG.md $out
# When Gmsh is bundled (M1): copy its library into $out\gmsh\lib and, because Gmsh is GPL,
# publish its matching source alongside the release.

$zip = Join-Path $root 'dist\SimpleSim-windows-x64.zip'
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $out -DestinationPath $zip
Write-Host "Package written to $zip"
