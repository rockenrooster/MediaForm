#!/bin/bash
# MediaForm's engine (plans/03-platform-release.md §6.1), run inside the pinned build image with no network:
# GNU libiconv and GNU FriBidi, FFmpeg (LGPL 2.1, static), libass (DirectWrite, no fontconfig), libplacebo
# (Direct3D 11 only), then libmpv.
# Inputs: /sources (the verified archives, read-only), /recipe (this folder, read-only). Output: /out.
# STAGES (optional): the stages to run, for iterating; a full build runs all of them in a fresh /work.
set -euo pipefail
src=/sources
out=/out
work=${WORK:-/work}
prefix=$work/prefix
deps=$work/deps
stages=${STAGES:-"libiconv fribidi ffmpeg libass libplacebo mpv package"}
jobs=$(nproc)
mkdir -p "$work" "$prefix" "$out"
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig:$FFBUILD_PREFIX/lib/pkgconfig:$FFBUILD_PREFIX/share/pkgconfig"
commands=$out/commands.txt
: >> "$commands"
log() { printf '%s\n' "$*" >> "$commands"; }
has() { [[ " $stages " == *" $1 "* ]]; }
meson_cross=(--cross-file=/cross.meson --prefix="$prefix" --libdir=lib --buildtype=release --wrap-mode=nodownload)
# The archive and version of a source, from sources.json.
file_of() { python3 -c "import json,sys; print(next(s['file'] for s in json.load(open('/recipe/sources.json'))['sources'] if s['name']==sys.argv[1]))" "$1"; }
# Applies the recorded patches for a source (sources.json "patches"), each checked against its SHA-256.
apply_patches() {
  python3 -c "import json,sys; [print(p['file'], p['sha256']) for p in json.load(open('/recipe/sources.json')).get('patches', []) if p['source']==sys.argv[1]]" "$1" |
  while read -r file sum; do
    echo "$sum  /recipe/$file" | sha256sum -c --quiet - || { echo "patch $file: SHA-256 mismatch"; exit 1; }
    patch -p1 --forward --batch < "/recipe/$file" > /dev/null || { echo "patch $file did not apply"; exit 1; }
    log "$1: applied $file (sha256 $sum)"
  done
}
version_of() { python3 -c "import json,sys; print(next(s['version'] for s in json.load(open('/recipe/sources.json'))['sources'] if s['name']==sys.argv[1]))" "$1"; }

# GNU libiconv and GNU FriBidi are LGPL 2.1: they are built here from the recorded sources, so that the sources archive
# is their complete corresponding source (DEC-050). The image's own copies are deleted inside this throwaway container
# first; ours are installed (DESTDIR) under $deps and copied to the same place in the image's prefix in every run, so
# libass and mpv find them where they found the image's.
rm -rf "$FFBUILD_PREFIX/include/fribidi"
rm -f "$FFBUILD_PREFIX"/lib/libfribidi.* "$FFBUILD_PREFIX/lib/pkgconfig/fribidi.pc" \
  "$FFBUILD_PREFIX"/lib/libiconv.* "$FFBUILD_PREFIX"/lib/libcharset.* \
  "$FFBUILD_PREFIX/include/iconv.h" "$FFBUILD_PREFIX/include/libcharset.h" "$FFBUILD_PREFIX/include/localcharset.h"
left=$(find "$FFBUILD_PREFIX/lib" -maxdepth 2 \( -name 'libiconv*' -o -name 'libcharset*' -o -name 'libfribidi*' -o -name 'fribidi*.pc' \)
  find "$FFBUILD_PREFIX/include" -maxdepth 1 \( -name iconv.h -o -name libcharset.h -o -name localcharset.h -o -name fribidi \))
if [[ -n $left ]]; then echo "the image still has a copy of libiconv or FriBidi: $left"; exit 1; fi
if has libiconv; then log "image: its libiconv and FriBidi deleted from $FFBUILD_PREFIX; built from the recorded sources instead"; fi
if [[ -d $deps$FFBUILD_PREFIX ]]; then cp -a "$deps$FFBUILD_PREFIX/." "$FFBUILD_PREFIX/"; fi

if has libiconv; then
  rm -rf "$work/libiconv"; mkdir -p "$work/libiconv"; tar xf "$src/$(file_of libiconv)" -C "$work/libiconv" --strip-components=1
  cd "$work/libiconv"
  args=(--host="$FFBUILD_TOOLCHAIN" --prefix="$FFBUILD_PREFIX" --enable-static --disable-shared --with-pic
    --enable-extra-encodings --disable-nls)
  log "libiconv $(version_of libiconv): ./configure ${args[*]}"
  ./configure "${args[@]}" > "$work/libiconv-configure.log" 2>&1 || { tail -40 "$work/libiconv-configure.log"; exit 1; }
  make -j"$jobs" > "$work/libiconv-make.log" 2>&1 || { tail -40 "$work/libiconv-make.log"; exit 1; }
  make install DESTDIR="$deps" > /dev/null
  cp -a "$deps$FFBUILD_PREFIX/." "$FFBUILD_PREFIX/"
  echo "libiconv: done"
fi

if has fribidi; then
  rm -rf "$work/fribidi"; mkdir -p "$work/fribidi"; tar xf "$src/$(file_of fribidi)" -C "$work/fribidi" --strip-components=1
  cd "$work/fribidi"
  args=(--cross-file=/cross.meson --prefix="$FFBUILD_PREFIX" --libdir=lib --buildtype=release --wrap-mode=nodownload
    -Ddefault_library=static -Ddocs=false -Dbin=false -Dtests=false)
  log "fribidi $(version_of fribidi): meson setup ${args[*]}"
  meson setup build "${args[@]}" > "$work/fribidi-setup.log" 2>&1 || { tail -40 "$work/fribidi-setup.log"; exit 1; }
  ninja -C build > "$work/fribidi-build.log" 2>&1 || { tail -40 "$work/fribidi-build.log"; exit 1; }
  meson install -C build --destdir "$deps" > /dev/null
  cp -a "$deps$FFBUILD_PREFIX/." "$FFBUILD_PREFIX/"
  echo "fribidi: done"
fi

if has ffmpeg; then
  rm -rf "$work/ffmpeg"; mkdir -p "$work/ffmpeg"; tar xf "$src/$(file_of ffmpeg)" -C "$work/ffmpeg" --strip-components=1
  cd "$work/ffmpeg"
  apply_patches ffmpeg
  # LGPL 2.1: none of --enable-gpl, --enable-version3, --enable-nonfree (G6.4). Everything off, then what a player
  # needs: every decoder, demuxer, parser and bitstream filter; D3D11VA and DXVA2; the file protocol; PNG and MJPEG
  # for screenshots; the filters the engine itself inserts; zlib and dav1d.
  args=(--prefix="$prefix" --pkg-config-flags=--static $FFBUILD_TARGET_FLAGS
    --cc="$CC" --cxx="$CXX" --ar="$AR" --ranlib="$RANLIB" --nm="$NM"
    --extra-cflags="-I$FFBUILD_PREFIX/include" --extra-ldflags="-L$FFBUILD_PREFIX/lib"
    --extra-version=mediaform-mf${REVISION:-0}
    --enable-static --disable-shared --disable-debug --disable-doc --disable-programs --disable-avdevice
    --disable-autodetect --disable-network --disable-everything
    --enable-w32threads --enable-zlib --enable-libdav1d --enable-d3d11va --enable-dxva2
    --enable-hwaccel='*_d3d11va,*_d3d11va2,*_dxva2'
    --enable-protocol=file
    --enable-decoder='*' --enable-demuxer='*' --enable-parser='*' --enable-bsf='*'
    --enable-encoder=png,mjpeg
    --enable-filter=buffer,buffersink,abuffer,abuffersink,null,anull,format,aformat,scale,aresample,yadif,bwdif,transpose,hflip,vflip,rotate)
  log "ffmpeg $(version_of ffmpeg): ./configure ${args[*]}"
  ./configure "${args[@]}" > "$work/ffmpeg-configure.log" 2>&1 || { tail -40 ffbuild/config.log; exit 1; }
  make -j"$jobs" > "$work/ffmpeg-make.log" 2>&1 || { tail -40 "$work/ffmpeg-make.log"; exit 1; }
  make install > /dev/null
  echo "ffmpeg: done"
fi

if has libass; then
  rm -rf "$work/libass"; mkdir -p "$work/libass"; tar xf "$src/$(file_of libass)" -C "$work/libass" --strip-components=1
  cd "$work/libass"
  args=("${meson_cross[@]}" -Ddefault_library=static -Dfontconfig=disabled -Ddirectwrite=enabled -Dcoretext=disabled
    -Dlibunibreak=disabled -Drequire-system-font-provider=true -Dasm=enabled
    -Dtest=disabled -Dcompare=disabled -Dprofile=disabled -Dfuzz=disabled -Dcheckasm=disabled)
  log "libass $(version_of libass): meson setup ${args[*]}"
  meson setup build "${args[@]}" > "$work/libass-setup.log" 2>&1 || { tail -40 "$work/libass-setup.log"; exit 1; }
  ninja -C build install > "$work/libass-build.log" 2>&1 || { tail -40 "$work/libass-build.log"; exit 1; }
  echo "libass: done"
fi

if has libplacebo; then
  rm -rf "$work/libplacebo"; mkdir -p "$work/libplacebo"; tar xf "$src/$(file_of libplacebo)" -C "$work/libplacebo" --strip-components=1
  cd "$work/libplacebo"
  args=("${meson_cross[@]}" -Ddefault_library=static -Dd3d11=enabled -Dshaderc=enabled -Dglslang=disabled
    -Dvulkan=disabled -Dopengl=disabled -Dlcms=disabled -Ddovi=enabled -Dlibdovi=disabled -Dunwind=disabled
    -Dxxhash=disabled -Ddemos=false -Dtests=false -Dbench=false -Dfuzz=false)
  log "libplacebo $(version_of libplacebo): meson setup ${args[*]}"
  meson setup build "${args[@]}" > "$work/libplacebo-setup.log" 2>&1 || { tail -40 "$work/libplacebo-setup.log"; exit 1; }
  ninja -C build install > "$work/libplacebo-build.log" 2>&1 || { tail -40 "$work/libplacebo-build.log"; exit 1; }
  # Vulkan is off (pl_has_vulkan=0); the pkg-config file still names it for the headers libplacebo compiles against,
  # which would put the image's static Vulkan loader on libmpv's link line. Nothing uses it: the name goes.
  sed -i -E 's/, vulkan$//; s/, vulkan,/,/' "$prefix/lib/pkgconfig/libplacebo.pc"
  log "libplacebo.pc: 'vulkan' removed from Requires (headers only; pl_has_vulkan=0)"
  echo "libplacebo: done"
fi

if has mpv; then
  rm -rf "$work/mpv"; mkdir -p "$work/mpv"; tar xf "$src/$(file_of mpv)" -C "$work/mpv" --strip-components=1
  cd "$work/mpv"
  # The archive has no git history: the version names the recipe revision and the commit instead of UNKNOWN.
  version="v0.42.0-mf${REVISION:-0}-g$(version_of mpv | cut -c1-10)"
  sed -i "s|fallback: 'v' + meson.project_version(),|fallback: '$version',|" common/meson.build
  grep -q "fallback: '$version'" common/meson.build || { echo "version patch failed"; exit 1; }
  log "mpv: version fallback set to $version (common/meson.build)"
  # libmpv only, LGPL: every optional feature off (auto_features), then Direct3D 11 output and hardware decoding,
  # WASAPI, Windows threads, zlib and iconv (subtitle code pages).
  args=("${meson_cross[@]}" -Ddefault_library=shared -Dprefer_static=true -Dauto_features=disabled -Dgl=disabled
    -Dgpl=false -Dlibmpv=true -Dcplayer=false -Dbuild-date=false -Dtests=false -Dfuzzers=false
    -Dd3d11=enabled -Dshaderc=enabled -Dspirv-cross=enabled -Dd3d-hwaccel=enabled -Dwasapi=enabled
    -Dwin32-threads=enabled -Dzlib=enabled -Diconv=enabled
    -Dc_link_args="-L$FFBUILD_PREFIX/lib -liconv -Wl,--gc-sections" -Dcpp_link_args="-L$FFBUILD_PREFIX/lib -liconv -Wl,--gc-sections")
  # GNU libiconv (built above, in the image's prefix) has no pkg-config file; meson's own check links it only when it
  # is named.
  log "mpv $(version_of mpv): meson setup ${args[*]}"
  meson setup build "${args[@]}" > "$work/mpv-setup.log" 2>&1 || { tail -60 "$work/mpv-setup.log"; exit 1; }
  ninja -C build > "$work/mpv-build.log" 2>&1 || { tail -60 "$work/mpv-build.log"; exit 1; }
  sed -n '/^mpv [0-9]/,/User defined options/p' "$work/mpv-setup.log" | grep -v 'User defined options' > "$work/mpv-features.txt"
  echo "mpv: done"
fi

if has package; then
  dll=$(find "$work/mpv/build" -maxdepth 1 -name 'libmpv-2.dll' | head -1)
  [[ -n $dll ]] || { echo "libmpv-2.dll was not built"; exit 1; }
  "${FFBUILD_CROSS_PREFIX}strip" -o "$out/libmpv-2.dll" "$dll"
  cp "$work/mpv/build/mpv.def" "$out/" 2>/dev/null || true
  # The external packages linked, as pkg-config resolves them here (THIRD-PARTY.txt is made from this list).
  pc=pkg-config
  declare -A seen=()
  queue=(libplacebo libass dav1d zlib shaderc spirv-cross-c-shared spirv-cross-c)
  : > "$out/linked-packages.txt"
  while ((${#queue[@]})); do
    p=${queue[0]}; queue=("${queue[@]:1}")
    [[ -n ${seen[$p]:-} ]] && continue
    seen[$p]=1
    "$pc" --exists "$p" || continue
    echo "$p $("$pc" --modversion "$p")" >> "$out/linked-packages.txt"
    while read -r name _; do [[ -n $name ]] && queue+=("$name"); done < <("$pc" --print-requires "$p"; "$pc" --print-requires-private "$p")
  done
  sort -o "$out/linked-packages.txt" "$out/linked-packages.txt"
  # The features mpv reports as enabled, from its own configure summary.
  cp "$work/mpv-features.txt" "$out/mpv-features.txt" 2>/dev/null || true
  cp "$work/ffmpeg/COPYING.LGPLv2.1" "$out/LICENSE.LGPL-2.1.txt"
  mkdir -p "$out/licences"
  cp "$work/ffmpeg/LICENSE.md" "$out/licences/ffmpeg-LICENSE.md"
  cp "$work/mpv/LICENSE.LGPL" "$out/licences/mpv-LICENSE.LGPL" 2>/dev/null || true
  cp "$work/mpv/Copyright" "$out/licences/mpv-Copyright" 2>/dev/null || true
  cp "$work/libplacebo/LICENSE" "$out/licences/libplacebo-LICENSE" 2>/dev/null || true
  cp "$work/libass/COPYING" "$out/licences/libass-COPYING" 2>/dev/null || true
  cp "$work/fribidi/COPYING" "$out/licences/fribidi-COPYING"
  cp "$work/libiconv/COPYING.LIB" "$out/licences/libiconv-COPYING.LIB"
  echo "package: done"
fi
