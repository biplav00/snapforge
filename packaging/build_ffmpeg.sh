#!/bin/bash
# Build the small static ffmpeg that ships with Snapforge, into dist/ffmpeg/.
# It has only what crates/encode/src/record/ffmpeg.rs uses. A change to the
# arguments there may need another component below; keep the test in step too.
#
# macOS: needs only the Xcode command line tools. Windows: run it in an MSYS2
# MINGW64 shell with base-devel, gcc and nasm. Compiles only if not built yet.
set -euo pipefail

cd "$(dirname "$0")/.."
SCRIPT="$PWD/packaging/build_ffmpeg.sh"
OUT="$PWD/dist/ffmpeg"
case "$(uname -s)" in
    # Static, so ffmpeg.exe needs no DLLs from MSYS2.
    MINGW*) BIN=ffmpeg.exe EXTRA=--extra-ldflags=-static ;;
    *) BIN=ffmpeg EXTRA= ;;
esac
command -v shasum >/dev/null || shasum() { shift 2; sha256sum "$@"; }

# Checksums: ffmpeg's matches the release signature by key FCF986EA15E6E293A5644F10B4322F04D67658D8;
# x264 (its "stable" branch, it has no releases) matches the git tree of that commit.
FFMPEG=ffmpeg-9.1
FFMPEG_SHA=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
X264_REV=b35605ace3ddf7c1a5d67a2eb553f034aef41d55
X264=x264-$X264_REV
X264_SHA=6eeb82934e69fd51e043bd8c5b0d152839638d1ce7aa4eea65a3fedcf83ff224

export MACOSX_DEPLOYMENT_TARGET=15.0

fetch() { # <url> <sha256>
    local file="$OUT/sources/${1##*/}"
    [ -f "$file" ] || curl -fL --retry 3 --connect-timeout 20 -o "$file" "$1"
    echo "$2  $file" | shasum -a 256 -c - || { rm -f "$file"; exit 1; }
}

build() {
    rm -rf "$OUT/build" "$OUT/$BIN"
    mkdir -p "$OUT/build/x264" "$OUT/build/ffmpeg"
    tar -xf "$OUT/sources/$X264.tar.bz2" -C "$OUT/build/x264" --strip-components 1
    tar -xf "$OUT/sources/$FFMPEG.tar.xz" -C "$OUT/build/ffmpeg" --strip-components 1

    cd "$OUT/build/x264"
    ./configure --enable-static --disable-cli --disable-opencl --disable-interlaced \
        --bit-depth=8 --chroma-format=420
    make -j6

    # ffmpeg only finds x264 through pkg-config, which may not be installed.
    # Relative paths, because ffmpeg prints its configure line to anyone who asks.
    cat >"$OUT/build/pkg-config" <<'EOF'
#!/bin/sh
case "$*" in
    *--cflags*) echo "-I../x264" ;;
    *--libs*) echo "-L../x264 -lx264" ;;
esac
EOF
    chmod +x "$OUT/build/pkg-config"
    cd "$OUT/build/ffmpeg"
    ./configure $EXTRA --pkg-config=../pkg-config --enable-gpl --enable-libx264 \
        --disable-everything --disable-autodetect --disable-network --disable-debug \
        --disable-doc --disable-ffplay --disable-ffprobe --disable-avdevice \
        --enable-protocol=file,fd --enable-demuxer=rawvideo --enable-decoder=rawvideo \
        --enable-encoder=libx264,gif --enable-muxer=mp4,gif \
        --enable-filter=scale,format,setparams,split,palettegen,paletteuse
    make -j6 "$BIN"
    cp "$BIN" "$OUT/$BIN"
    cp COPYING.GPLv2 "$OUT/COPYING.GPLv2"
    cp LICENSE.md "$OUT/LICENSE-ffmpeg.md"
    rm -rf "$OUT/build"
}

# Encode 30 frames of noise with the arguments the app uses. macOS sends bgra,
# Windows rgba.
check() { # <pixel format>
    local t in
    t="$(mktemp -d)"
    in=(-y -nostats -loglevel error -f rawvideo -pix_fmt "$1" -s 64x48 -r 10 -i - -an)
    head -c $((64 * 48 * 4 * 30)) /dev/urandom >"$t/raw"
    "$OUT/$BIN" "${in[@]}" -c:v libx264 -preset fast -crf 28 \
        -vf "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv" \
        -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv \
        -g 20 -movflags +frag_keyframe+empty_moov+default_base_moof -- "$t/out.mp4" <"$t/raw"
    "$OUT/$BIN" "${in[@]}" \
        -vf "split[s0][s1];[s0]palettegen=stats_mode=single[p];[s1][p]paletteuse=new=1" \
        -loop 0 -- "$t/out.gif" <"$t/raw"
    [ "$(head -c 8 "$t/out.mp4" | tail -c 4)" = ftyp ]
    [ "$(head -c 6 "$t/out.gif")" = GIF89a ]
    rm -rf "$t"
}

mkdir -p "$OUT/sources"
fetch "https://ffmpeg.org/releases/$FFMPEG.tar.xz" "$FFMPEG_SHA"
fetch "https://code.videolan.org/videolan/x264/-/archive/$X264_REV/$X264.tar.bz2" "$X264_SHA"
[ "$OUT/$BIN" -nt "$SCRIPT" ] || (build)
check bgra
check rgba
echo "ffmpeg: $OUT/$BIN ($(du -h "$OUT/$BIN" | cut -f1 | tr -d ' '))"
