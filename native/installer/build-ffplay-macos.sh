#!/bin/sh
set -eu

output=${1:?Indica el directorio de salida para FFplay.}
mkdir -p "$output"
output=$(cd "$output" && pwd)
script=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
cache="${2:-$output/sources}"
mkdir -p "$cache"
cache=$(cd "$cache" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
jobs="${JOBS:-$(sysctl -n hw.ncpu)}"

fetch() {
    url=$1
    hash=$2
    file="$cache/${url##*/}"
    if [ ! -f "$file" ]; then
        curl --fail --location --silent --show-error --proto '=https' --retry 2 \
            --output "$work/download" "$url"
        printf '%s  %s\n' "$hash" "$work/download" | shasum -a 256 --check --status
        mv "$work/download" "$file"
    fi
    printf '%s  %s\n' "$hash" "$file" | shasum -a 256 --check
}

ffmpeg=ffmpeg-9.1
sdl=SDL2-2.32.10
sdl_url=https://github.com/libsdl-org/SDL/releases/download/release-2.32.10
fetch "https://ffmpeg.org/releases/$ffmpeg.tar.xz" \
    1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
fetch "$sdl_url/$sdl.tar.gz" \
    5f5993c530f084535c65a6879e9b26ad441169b3e25d789d83287040a9ca5165

tar -xf "$cache/$sdl.tar.gz" -C "$work"
cmake -S "$work/$sdl" -B "$work/sdl-build" -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$work/sdl-prefix" \
    -DSDL_SHARED=OFF -DSDL_STATIC=ON -DSDL_TEST=OFF
cmake --build "$work/sdl-build" --parallel "$jobs"
cmake --install "$work/sdl-build"

tar -xf "$cache/$ffmpeg.tar.xz" -C "$work"
export PKG_CONFIG_LIBDIR="$work/sdl-prefix/lib/pkgconfig"
export PKG_CONFIG_PATH=
cd "$work/$ffmpeg"
./configure --disable-autodetect --pkg-config-flags=--static \
    --disable-doc --disable-debug --disable-ffmpeg --disable-ffprobe \
    --disable-avdevice --disable-encoders --disable-muxers \
    --enable-sdl2 --enable-videotoolbox --enable-audiotoolbox --enable-pthreads \
    --extra-cflags="-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET" \
    --extra-ldflags="-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET"
make -j "$jobs" ffplay
strip ffplay

cp ffplay "$output/"
cp COPYING.LGPLv2.1 "$output/FFmpeg-LICENSE.txt"
cp "$work/$sdl/LICENSE.txt" "$output/SDL2-LICENSE.txt"
cp "$cache/$ffmpeg.tar.xz" "$cache/$sdl.tar.gz" "$work/"
cp "$script" "$work/build-ffplay-macos.sh"
tar -cf "$output/PuroFutbol-FFplay-fuentes-macos.tar" -C "$work" \
    "$ffmpeg.tar.xz" "$sdl.tar.gz" build-ffplay-macos.sh
