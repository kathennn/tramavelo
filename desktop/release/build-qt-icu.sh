#!/usr/bin/env bash
# Preserve the official Linux Qt SDK's ICU 73 ABI, but deploy a fresh ICU4C
# 73.2 build with the merged vendor safety fix rather than the SDK copy.
set -euo pipefail
[[ $# == 2 ]]
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
mkdir -p "$1"
work=$(cd -- "$1" && pwd)
sdk=$(cd -- "$2" && pwd)
archive=icu4c-73_2-src.tgz
uri="https://github.com/unicode-org/icu/releases/download/release-73-2/$archive"
cd "$work"
if [[ ! -f "$archive" ]]; then
    curl --proto '=https' --proto-redir '=https' --fail --silent --show-error --location \
        --retry 2 --max-time 90 "$uri" -o "$archive.part"
    mv "$archive.part" "$archive"
fi
printf '%s  %s\n' 818a80712ed3caacd9b652305e01afc7fa167e6f2e94996da44b90c2ab604ce1 "$archive" | sha256sum -c -
patch_file="$here/icu-73.2-vendor-fix.patch"
printf '%s  %s\n' 966b633d56694c8b437c2e2c175724ed56e86a4d1a18d370ba1ac10e6f4de6a5 "$patch_file" | sha256sum -c -
test -f "$sdk/lib/libicuuc.so.73.2"
tar --no-same-owner -xzf "$archive"
patch -d icu --batch --forward --fuzz=0 -p1 -i "$patch_file"
mkdir build
(
    cd build
    ../icu/source/runConfigureICU Linux --prefix="$work/install" --disable-static \
        --disable-tests --disable-samples --with-data-packaging=library
    make -j3
    make install
)
for lib in icudata icui18n icuuc; do
    src="$work/install/lib/lib$lib.so.73.2"
    readelf -d "$src" | grep -F "[lib$lib.so.73]"
    install -m 755 "$src" "$sdk/lib/lib$lib.so.73.2"
done
(cd "$sdk/lib" && sha256sum libicudata.so.73.2 libicui18n.so.73.2 libicuuc.so.73.2) \
    > "$work/rebuilt-icu-library-hashes.txt"
cp "$patch_file" "$here/build-qt-icu.sh" "$here/notices/ICU-73.2-LICENSE.txt" .
tar --sort=name --mtime='UTC 2026-12-26' --owner=0 --group=0 --numeric-owner -cf - \
    "$archive" icu-73.2-vendor-fix.patch build-qt-icu.sh ICU-73.2-LICENSE.txt \
    rebuilt-icu-library-hashes.txt | gzip -n > Tramavelo-Qt-ICU-source.tar.gz
