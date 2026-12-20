# Builds the Windows package: dist\SimpleSim\ and dist\SimpleSim-windows-x64.zip
# Needs the Gmsh SDK in third_party\gmsh (scripts\fetch-gmsh.ps1).
# The Gmsh source (GPL) goes inside the zip and is also left in dist\ for the release page.
# -GmshSource: path of gmsh-<version>-source.tgz. Without it, the script downloads it.
param(
    [string]$GmshVersion = "4.13.1",
    [string]$GmshSource = ""
)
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

# Files for people who unzip the download (see packaging\).
Copy-Item 'packaging\Read me first.txt' $out
Copy-Item 'packaging\Update SimpleSim.cmd' $out
Copy-Item 'packaging\update.ps1' $out
if (Test-Path RELEASE-NOTES.md) {
    Copy-Item RELEASE-NOTES.md $out
} else {
    Write-Warning "RELEASE-NOTES.md is missing; the package has no release notes."
}
# Becomes a required file once issue #250 has merged.
if (Test-Path THIRD-PARTY-LICENSES.txt) {
    Copy-Item THIRD-PARTY-LICENSES.txt $out
} else {
    Write-Warning "THIRD-PARTY-LICENSES.txt is missing; the package has no list of third-party licences."
}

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
Gmsh version: $GmshVersion. Its source code is in this folder as gmsh-$GmshVersion-source.tgz,
is attached to every SimpleSim release, and is also at https://gmsh.info/src/gmsh-$GmshVersion-source.tgz
"@
# Gmsh is GPL: its source goes inside the zip, next to the library we redistribute.
$srcName = "gmsh-$GmshVersion-source.tgz"
$srcDist = Join-Path $root "dist\$srcName"
if ($GmshSource) {
    Copy-Item -LiteralPath $GmshSource $srcDist -Force
} elseif (-not (Test-Path $srcDist)) {
    Invoke-WebRequest "https://gmsh.info/src/$srcName" -OutFile $srcDist -UseBasicParsing
}
Copy-Item $srcDist (Join-Path $out "gmsh\$srcName")

# The example projects (examples.json, one .ssim and one picture each; made by
# `simplesim-cli examples build examples`), plus a sample part to try.
$examplesOut = Join-Path $out 'examples'
if (-not (Test-Path 'examples\examples.json')) { throw "examples\examples.json is missing" }
Copy-Item -Recurse examples $examplesOut
Copy-Item crates\simplesim-mesh\tests\data\bracket.step $examplesOut

# The package must have every one of these files. A missing one stops the build.
$required = @(
    'simplesim.exe', 'simplesim-cli.exe', 'simplesim-bridge.exe',
    'README.md', 'LICENSE', 'CHANGELOG.md', 'Read me first.txt',
    'RELEASE-NOTES.md', 'Update SimpleSim.cmd', 'update.ps1',
    'gmsh\LICENSE.txt', 'gmsh\SOURCE.txt', "gmsh\$srcName",
    'examples\examples.json', 'examples\bracket.step'
)
foreach ($name in $required) {
    if (-not (Test-Path (Join-Path $out $name))) { throw "The package is missing $name" }
}
if (-not (Get-ChildItem (Join-Path $out 'gmsh\lib') -Filter 'gmsh-*.dll')) { throw "The package is missing the Gmsh library" }

$zip = Join-Path $root 'dist\SimpleSim-windows-x64.zip'
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $out -DestinationPath $zip
Write-Host "Package written to $zip"
