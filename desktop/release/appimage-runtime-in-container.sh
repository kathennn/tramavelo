#!/bin/sh
set -eu
apk add --no-cache bash alpine-sdk util-linux file autoconf automake libtool xz \
  eudev-dev gettext-dev linux-headers meson gcc=14.2.0-r4 zstd-dev=1.6.0-r1 \
  zstd-static=1.6.0-r1 zlib-dev=1.4-r0 zlib-static=1.4-r0 clang19=19.1.4-r0 \
  musl-dev=1.2.5-r12 mimalloc2-dev=2.1.7-r0
cd /build
runtime=$PWD/type2-runtime-dd6cebedcbddde9c82f89b011e8e1d40b6e43868
(
  cd fuse-3.15.0
  patch -p1 < "$runtime/patches/libfuse/mount.c.diff"
  meson setup build --prefix=/usr --default-library=static -Dexamples=false -Dtests=false
  ninja -C build -j3 lib/libfuse3.a
  install -m 644 build/lib/libfuse3.a /usr/lib/
  install -d /usr/include/fuse3 /usr/lib/pkgconfig
  install -m 644 include/fuse*.h include/cuse_lowlevel.h build/libfuse_config.h /usr/include/fuse3/
  install -m 644 build/meson-private/fuse3.pc /usr/lib/pkgconfig/fuse3.pc
  test "$(pkg-config --modversion fuse3)" = 3.15.0
)
(
  cd squashfuse-0.5.2
  export CFLAGS='-ffunction-sections -fdata-sections -Os'
  ./autogen.sh
  ./configure LDFLAGS=-static
  make -j3
  make install
  install -m 644 ./*.h /usr/local/include/squashfuse/
)
cd "$runtime/src/runtime"
printf '%s\n' 'https://github.com/AppImage/type2-runtime/commit/dd6cebedcbddde9c82f89b011e8e1d40b6e43868' > version
make LIBS='-lsquashfuse -lsquashfuse_ll -lzstd -lz -lfuse3 -lmimalloc -Wl,-Map,/result/runtime-x86_64.map' runtime
strip --strip-debug --strip-unneeded runtime
printf 'AI\002' | dd of=runtime bs=1 count=3 seek=8 conv=notrunc
if readelf -d runtime | grep -q NEEDED; then echo 'Unexpected shared dependency' >&2; exit 1; fi
install -m 755 runtime /result/runtime-x86_64
apk info -v > /result/runtime-apk-installed.txt
sha256sum /result/runtime-x86_64 /usr/lib/libc.a /usr/lib/libfuse3.a /usr/lib/libzstd.a \
    /usr/lib/libz.a /usr/lib/libmimalloc.a /usr/local/lib/libsquashfuse.a /usr/local/lib/libsquashfuse_ll.a \
    > /result/runtime-archive-hashes.txt
chown "$HOST_UID:$HOST_GID" /result/runtime-*
