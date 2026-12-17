#!/usr/bin/env sh
# Linux only: install the Gmsh library into third_party/gmsh from the official Gmsh
# wheel on PyPI (published by the Gmsh team, GPL-2.0-or-later). For cloud sessions
# that cannot reach gmsh.info. Usage:  sh scripts/fetch-gmsh-pypi.sh [version]
# The library also needs libGLU: sudo apt-get install -y libglu1-mesa
set -eu
version="${1:-4.13.1}"
root="$(cd "$(dirname "$0")/.." && pwd)"
dest="$root/third_party"
tmp="$dest/extract"
rm -rf "$tmp" "$dest/gmsh"
mkdir -p "$tmp" "$dest/gmsh/lib" "$dest/gmsh/include"
url="$(curl -fsSL "https://pypi.org/pypi/gmsh/$version/json" | python3 -c \
  "import json,sys; print([u['url'] for u in json.load(sys.stdin)['urls'] if 'manylinux' in u['filename']][0])")"
echo "Downloading $url ..."
curl -fsSL -o "$tmp/gmsh.whl" "$url"
python3 -c "import zipfile,sys; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])" "$tmp/gmsh.whl" "$tmp"
data="$tmp/gmsh-$version.data/data"
cp "$data"/lib/libgmsh.so* "$dest/gmsh/lib/"
cp "$data"/include/gmshc.h "$dest/gmsh/include/"
cp "$data"/share/doc/gmsh/LICENSE.txt "$dest/gmsh/"
lib="$(ls "$dest/gmsh/lib" | head -n 1)"
ln -sf "$lib" "$dest/gmsh/lib/libgmsh.so"
rm -rf "$tmp"
echo "Gmsh $version library installed in $dest/gmsh/lib"
ls "$dest/gmsh/lib"
