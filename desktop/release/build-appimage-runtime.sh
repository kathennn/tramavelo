#!/usr/bin/env bash
# Build the binary prefix for the Linux AppImage in a fixed Alpine environment.
# Run on a trusted Linux host with Docker; no repository credentials are mounted.
set -euo pipefail
[[ $# == 1 ]]
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
mkdir -p -- "$1"
work=$(cd -- "$1" && pwd)
sources="$work/runtime-source"
python3 "$here/appimage-source.py" "$work"
mkdir -p "$work/build" "$work/result"
for archive in type2-runtime.tar.gz fuse-3.15.0.tar.xz squashfuse-0.5.2.tar.gz; do
    tar --no-same-owner -xf "$sources/$archive" -C "$work/build"
done
image=$(docker import "$work/environment/alpine-minirootfs-3.21.10-x86_64.tar.gz")
trap 'docker image rm "$image"' EXIT
container=(docker run --rm --platform linux/amd64 --volume "$work/build:/build"
    --volume "$work/result:/result" --volume "$here/appimage-runtime-in-container.sh:/recipe.sh:ro"
    --env HOST_UID="$(id -u)" --env HOST_GID="$(id -g)")
"${container[@]}" "$image" /bin/sh /recipe.sh
append_notice() {
    printf '\n========== %s ==========\n' "$1"
    tar -xOf "$sources/$2" "$3"
}
{
    append_notice 'AppImage runtime (MIT)' type2-runtime.tar.gz type2-runtime-dd6cebedcbddde9c82f89b011e8e1d40b6e43868/LICENSE
    append_notice 'libfuse library' fuse-3.15.0.tar.xz fuse-3.15.0/LICENSE
    append_notice 'libfuse LGPL 2.1 text' fuse-3.15.0.tar.xz fuse-3.15.0/LGPL2.txt
    append_notice 'squashfuse' squashfuse-0.5.2.tar.gz squashfuse-0.5.2/LICENSE
    append_notice 'musl and startup code' aports/musl/musl-1.2.5.tar.gz musl-1.2.5/COPYRIGHT
    append_notice 'mimalloc' aports/mimalloc2/mimalloc-2.1.7.tar.gz mimalloc-2.1.7/LICENSE
    append_notice 'zlib' aports/zlib/zlib-1.4.tar.gz zlib-1.4/LICENSE
    append_notice 'zstd (BSD-3-Clause option)' aports/zstd/zstd-1.6.0.tar.gz zstd-1.6.0/LICENSE
    append_notice 'GCC runtime exception' aports/gcc/gcc-14.2.0.tar.xz gcc-14.2.0/COPYING.RUNTIME
    append_notice 'GPL 3 text accompanying the GCC runtime exception' aports/gcc/gcc-14.2.0.tar.xz gcc-14.2.0/COPYING3
} > "$work/result/Runtime-LICENSE.txt"
cp "$here"/{appimage-source.py,build-appimage-runtime.sh,appimage-runtime-in-container.sh} "$sources/"
doc="$here/../../docs/appimage-runtime.md"
if [[ ! -f "$doc" ]]; then doc="$here/AppImage-rebuild.md"; fi
cp "$doc" "$sources/AppImage-rebuild.md"
cp "$work/result"/{runtime-x86_64.map,runtime-apk-installed.txt,runtime-archive-hashes.txt,Runtime-LICENSE.txt} "$sources/"
tar --sort=name --mtime='UTC 2026-12-26' --owner=0 --group=0 --numeric-owner \
    -cf - -C "$work" runtime-source | gzip -n > "$work/result/Tramavelo-AppImage-runtime-source.tar.gz"
