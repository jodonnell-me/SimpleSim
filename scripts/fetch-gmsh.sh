#!/usr/bin/env sh
# Download the Gmsh SDK (GPL-2.0-or-later) into third_party/gmsh, where SimpleSim
# finds it when run from this repository. Usage:  sh scripts/fetch-gmsh.sh [version]
set -eu
version="${1:-4.13.1}"
root="$(cd "$(dirname "$0")/.." && pwd)"
dest="$root/third_party"
case "$(uname -s)" in
  Linux) name="gmsh-$version-Linux64-sdk"; url="https://gmsh.info/bin/Linux/$name.tgz" ;;
  Darwin)
    if [ "$(uname -m)" = "arm64" ]; then name="gmsh-$version-MacOSARM-sdk"; else name="gmsh-$version-MacOSX-sdk"; fi
    url="https://gmsh.info/bin/macOS/$name.tgz" ;;
  MINGW*|MSYS*|CYGWIN*) name="gmsh-$version-Windows64-sdk"; url="https://gmsh.info/bin/Windows/$name.zip" ;;
  *) echo "unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac
mkdir -p "$dest"
tmp="$dest/extract"
rm -rf "$tmp" "$dest/gmsh"
mkdir -p "$tmp"
echo "Downloading $name ..."
case "$url" in
  *.zip)
    curl -fsSL -o "$tmp/sdk.zip" "$url"
    if command -v unzip >/dev/null 2>&1; then
      unzip -q "$tmp/sdk.zip" -d "$tmp"
    else
      powershell -NoProfile -Command "Expand-Archive -Path '$(cygpath -w "$tmp/sdk.zip")' -DestinationPath '$(cygpath -w "$tmp")'"
    fi ;;
  *) curl -fsSL "$url" | tar -xz -C "$tmp" ;;
esac
mv "$tmp/$name" "$dest/gmsh"
rm -rf "$tmp"
echo "Gmsh SDK installed in $dest/gmsh"
ls "$dest/gmsh/lib"
