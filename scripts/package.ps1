# Builds the Windows package: dist\SimpleSim\ and dist\SimpleSim-windows-x64.zip
# Needs the Gmsh SDK in third_party\gmsh (scripts\fetch-gmsh.ps1).
param([string]$GmshVersion = "4.13.1")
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
Copy-Item target\release\simplesim-bridge.exe $out
Copy-Item README.md, LICENSE, CHANGELOG.md $out

# Gmsh (GPL-2.0-or-later): its library goes in gmsh\lib, where SimpleSim looks for it,
# with its licence and a note on where its source code is.
$gmshLib = Join-Path $root 'third_party\gmsh\lib'
$dlls = Get-ChildItem $gmshLib -Filter 'gmsh-*.dll' -ErrorAction SilentlyContinue
if (-not $dlls) { throw "Gmsh library not found in $gmshLib. Run scripts\fetch-gmsh.ps1 first." }
$gmshOut = Join-Path $out 'gmsh\lib'
New-Item -ItemType Directory -Force $gmshOut | Out-Null
$dlls | Copy-Item -Destination $gmshOut
$gmshDoc = Join-Path $root 'third_party\gmsh\share\doc\gmsh'
foreach ($f in 'LICENSE.txt', 'CREDITS.txt') {
    $src = Join-Path $gmshDoc $f
    if (Test-Path $src) { Copy-Item $src (Join-Path $out "gmsh\$f") }
}
Set-Content -Encoding utf8 (Join-Path $out 'gmsh\SOURCE.txt') @"
The Gmsh library in this folder is free software under the GNU GPL, version 2 or later
(see LICENSE.txt). SimpleSim uses it to read CAD files and make meshes.
Gmsh version: $GmshVersion. Its source code is attached to every SimpleSim release as
gmsh-$GmshVersion-source.tgz, and is also at https://gmsh.info/src/gmsh-$GmshVersion-source.tgz
"@

# The example projects (examples.json, one .ssim and one picture each; made by
# `simplesim-cli examples build examples`), plus a sample part to try.
$examplesOut = Join-Path $out 'examples'
if (-not (Test-Path 'examples\examples.json')) { throw "examples\examples.json is missing" }
Copy-Item -Recurse examples $examplesOut
Copy-Item crates\simplesim-mesh\tests\data\bracket.step $examplesOut

$zip = Join-Path $root 'dist\SimpleSim-windows-x64.zip'
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $out -DestinationPath $zip
Write-Host "Package written to $zip"
