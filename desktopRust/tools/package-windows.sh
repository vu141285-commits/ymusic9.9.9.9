#!/usr/bin/env bash
# Builds the release ymusic on Windows (Git Bash; MinGW gcc, or clang on arm64, on PATH) and stages
# the app folder: YMusic.exe, the packed ffmpeg.exe and the libav / MinGW runtime DLLs beside it,
# plus any runtime DLL the executable imports from the compiler's bin folder. --setup also
# compiles the Inno Setup installer that the JVM app's updater runs over its own install
# (tools/windows/ymusic.iss), named as the release asset YMusic-<version>-windows-<x64|arm64>-setup.exe.
#
# usage: tools/package-windows.sh [--no-build] [--debug] [--setup | --setup-only] [--arch <x86_64|arm64>] [--out <dir>]
#   --debug       stage target/debug/ymusic.exe (local update tests; dev hooks stay on)
#   --setup-only  no build or staging: compile the installer from an app folder already at <out>/YMusic
#   --arch        the app folder's architecture (default: rustc's host)
# env:   YMUSIC_V4_DIR      YMusicV4 checkout (default: the one this workspace sits in): icon, version line
#        FFMPEG_BUILD_DIR   ffmpeg-build checkout (default: beside or inside the YMusicV4 checkout)
#        ISCC               Inno Setup's compiler (default: the newest installed Inno Setup)
#        YMUSIC_VERSION_NAME, YMUSIC_VERSION_CODE  as for the build (crates/ymusic/build.rs)
#        CARGO_TARGET_DIR   default <workspace>/target
#        SIGN_SCRIPT        a bash script that Authenticode-signs the files it is given in place; set, it signs
#                           the app folder's executables and DLLs, then the uninstaller and the setup (Inno's SignTool)
set -euo pipefail

# Dong bo runtime DLL UCRT64 cho libsrt.dll
for dll in libstdc++-6.dll libgcc_s_seh-1.dll libwinpthread-1.dll libsrt.dll; do
  if [ -f "/c/msys64/ucrt64/bin/$dll" ] && [ -n "${FFMPEG_BUILD_DIR:-}" ] && [ -d "${FFMPEG_BUILD_DIR:-}/bin" ]; then
    cp -f "/c/msys64/ucrt64/bin/$dll" "$FFMPEG_BUILD_DIR/bin/"
  fi
done

APP_NAME=YMusic

root=$(cd "$(dirname "$0")/.." && pwd)
build=1
profile=release
setup=0
stage=1
arch=""
out=""
while [[ $# -gt 0 ]]; do
    case $1 in
        --no-build) build=0 ;;
        --debug) profile=debug ;;
        --setup) setup=1 ;;
        --setup-only) setup=1; stage=0 ;;
        --arch) arch=$2; shift ;;
        --out) out=$2; shift ;;
        *) echo "usage: $0 [--no-build] [--debug] [--setup | --setup-only] [--arch <x86_64|arm64>] [--out <dir>]" >&2; exit 2 ;;
    esac
    shift
done

die() { echo "package-windows: $*" >&2; exit 1; }
v4=$(cd "${YMUSIC_V4_DIR:-$root/..}" && pwd)
if [[ -z $arch ]]; then
    # rustc's host, not uname: Git Bash may run emulated as x64 on an arm64 machine.
    case $(rustc -vV | sed -n 's/^host: //p') in
        aarch64-*) arch=arm64 ;;
        *) arch=x86_64 ;;
    esac
fi
case $arch in
    arm64) inno_arch=arm64; asset_arch=arm64 ;;
    x86_64) inno_arch=x64compatible; asset_arch=x64 ;;
    *) die "unknown --arch $arch (x86_64 or arm64)" ;;
esac
target_dir=${CARGO_TARGET_DIR:-$root/target}
out=${out:-$target_dir/bundle}
app=$out/$APP_NAME
icon=$v4/desktopApp/ymusic.ico
[[ -f $icon ]] || die "no icon at $icon (set YMUSIC_V4_DIR)"
# The version line the binary reports (crates/ymusic/build.rs reads the same inputs).
version=${YMUSIC_VERSION_NAME:-$(sed -n 's/^ymusic\.versionName=//p' "$v4/gradle.properties" | tr -d '[:space:]')}
[[ -n $version ]] || die "no version in $v4/gradle.properties"

if [[ $stage == 1 ]]; then
    if [[ -n ${FFMPEG_BUILD_DIR:-} ]]; then
        ffmpeg_build=$(cd "$FFMPEG_BUILD_DIR" && pwd)
    elif [[ -d "$root/../../ffmpeg-build/out/windows-$arch/include" ]]; then
        ffmpeg_build=$(cd "$root/../../ffmpeg-build" && pwd)
    elif [[ -d "$v4/ffmpeg-build/out/windows-$arch/include" ]]; then
        ffmpeg_build=$(cd "$v4/ffmpeg-build" && pwd)
    elif [[ -d "$root/../../out/windows-$arch/include" ]]; then
        ffmpeg_build=$(cd "$root/../.." && pwd)
    elif [[ -d "$v4/ffmpeg-build" ]]; then
        ffmpeg_build=$(cd "$v4/ffmpeg-build" && pwd)
    elif [[ -d "$root/../../ffmpeg-build" ]]; then
        ffmpeg_build=$(cd "$root/../../ffmpeg-build" && pwd)
    elif [[ -d "$root/../../ffmpeg ymusic" ]]; then
        ffmpeg_build=$(cd "$root/../../ffmpeg ymusic" && pwd)
    else
        ffmpeg_build=$(cd "$root/../.." && pwd)
    fi
    ffmpeg_root=$ffmpeg_build/out/windows-$arch
    ffmpeg_candidates=(
        "$ffmpeg_root/bin/ffmpeg.exe"
        "$root/tools/windows/ffmpeg.exe"
        "/c/Program Files/YMusic/ffmpeg.exe"
        "$ffmpeg_root/pack/ffmpeg.exe"
        "/c/msys64/ucrt64/bin/ffmpeg.exe"
    )
    ffmpeg_exe=""
    for cand in "${ffmpeg_candidates[@]}"; do
        if [[ -f $cand ]] && (( $(wc -c < "$cand") > 1048576 )); then
            ffmpeg_exe=$cand
            break
        fi
    done
    if [[ -z $ffmpeg_exe ]]; then
        for cand in "${ffmpeg_candidates[@]}"; do
            if [[ -f $cand ]]; then
                ffmpeg_exe=$cand
                break
            fi
        done
    fi
    [[ -n $ffmpeg_exe ]] || die "no ffmpeg.exe at $ffmpeg_root/bin/ffmpeg.exe, $root/tools/windows/ffmpeg.exe, or $ffmpeg_root/pack/ffmpeg.exe (set FFMPEG_BUILD_DIR)"
    msystem_bin=""
    if [[ -n ${MSYSTEM_PREFIX:-} && -d $MSYSTEM_PREFIX/bin ]]; then
        msystem_bin=$(cd "$MSYSTEM_PREFIX/bin" && pwd)
    fi
    if [[ $arch == arm64 ]]; then
        compiler=$(command -v clang) || die "no CLANGARM64 clang on PATH (the C sources need GCC/Clang)"
        objdump=$(command -v llvm-objdump) || die "no llvm-objdump on PATH"
    else
        compiler=$(command -v gcc) || die "no MinGW gcc on PATH (the C sources need GCC/Clang)"
        objdump=$(command -v objdump) || die "no objdump on PATH"
    fi

    if [[ $build == 1 ]]; then
        [[ -f $v4/gradlew ]] || die "no Gradle wrapper at $v4/gradlew (set YMUSIC_V4_DIR)"
        echo "package-windows: building engine-js bundles"
        (cd "$v4" && ./gradlew :engine-js:closureJs :engine-js:closurePlayerJs)
        [[ -f $v4/engine-js/build/dist/engine.js ]] || die "Gradle did not produce engine-js/build/dist/engine.js"
        [[ -f $v4/engine-js/build/dist/player.js ]] || die "Gradle did not produce engine-js/build/dist/player.js"
        cargo_profile=()
        [[ $profile == release ]] && cargo_profile=(--release --features production)
        (cd "$root" && YMUSIC_V4_DIR="$v4" FFMPEG_BUILD_DIR="$ffmpeg_build" cargo build ${cargo_profile[@]+"${cargo_profile[@]}"} -p ymusic)
    fi
    binary=$target_dir/$profile/ymusic.exe
    [[ -f $binary ]] || die "no $profile binary at $binary"

    rm -rf "$app"
    mkdir -p "$app"
    cp "$binary" "$app/$APP_NAME.exe"
    shopt -s nullglob
    pack_dlls=("$ffmpeg_root"/pack/*.dll)
    bin_dlls=("$ffmpeg_root"/bin/*.dll)
    shopt -u nullglob
    if (( ${#pack_dlls[@]} > 0 )); then
        cp "${pack_dlls[@]}" "$app/"
    elif (( ${#bin_dlls[@]} > 0 )); then
        cp "${bin_dlls[@]}" "$app/"
    fi
    cp "$ffmpeg_exe" "$app/ffmpeg.exe"
    if [[ -f $target_dir/$profile/WebView2Loader.dll ]]; then
        cp "$target_dir/$profile/WebView2Loader.dll" "$app/"
    else
        wv2_dll=$(find "$target_dir/$profile/build" -maxdepth 4 -name "WebView2Loader.dll" 2>/dev/null | head -n 1 || true)
        [[ -n $wv2_dll ]] && cp "$wv2_dll" "$app/"
    fi
    # Every DLL the executable and its bundled FFmpeg binaries/libraries import is shipped here or
    # part of Windows (api-ms-win-* / ext-ms-win-* are API sets); transitive toolchain runtimes
    # (e.g. libz-1.dll, libwinpthread-1.dll, libgcc_s_seh-1.dll) come from beside the compiler.
    compiler_bin=$(dirname "$compiler")
    dll_search_dirs=("$compiler_bin" "$ffmpeg_root/pack" "$ffmpeg_root/bin" "/c/Program Files/YMusic")
    while true; do
        added=0
        missing=""
        for bin in "$app"/*.exe "$app"/*.dll; do
            [[ -f $bin ]] || continue
            while read -r dll; do
                dll=${dll//$'\r'/}
                [[ -z $dll || $dll == api-ms-win-* || $dll == ext-ms-win-* ]] && continue
                [[ -f $app/$dll || -f /c/Windows/System32/$dll ]] && continue
                found_dll=""
                for search_dir in "${dll_search_dirs[@]}"; do
                    if [[ -f $search_dir/$dll ]]; then
                        found_dll=$search_dir/$dll
                        break
                    fi
                done
                if [[ -n $found_dll ]]; then
                    cp "$found_dll" "$app/"
                    added=1
                else
                    missing="$missing $dll"
                fi
            done < <("$objdump" -p "$bin" | sed -n 's/^\s*DLL Name: //p')
        done
        [[ $added == 0 ]] && break
    done
    missing=$(printf '%s\n' $missing | sort -u | tr '\n' ' ')
    [[ -z ${missing// /} ]] || die "imports neither shipped nor in System32: $missing"
    if [[ -f $app/libsrt.dll && -f $app/libstdc++-6.dll ]] &&
        "$objdump" -p "$app/libsrt.dll" | grep -F '_ZNSi5seekgESt4fposI9_MbstatetE' >/dev/null; then
        if ! "$objdump" -p "$app/libstdc++-6.dll" | grep -F '_ZNSi5seekgESt4fposI9_MbstatetE' >/dev/null; then
            ucrt_stdlib="$msystem_bin/libstdc++-6.dll"
            [[ -f $ucrt_stdlib ]] || die "libsrt.dll requires the UCRT64 libstdc++ runtime; package from a UCRT64 shell"
            "$objdump" -p "$ucrt_stdlib" | grep -F '_ZNSi5seekgESt4fposI9_MbstatetE' >/dev/null \
                || die "the active MSYS2 runtime does not match libsrt.dll; build and package in the same MSYS2 environment"
            cp "$ucrt_stdlib" "$app/libstdc++-6.dll"
        fi
    fi
    echo "package-windows: $app"
fi

[[ $setup == 1 ]] || exit 0
[[ -f $app/$APP_NAME.exe ]] || die "no app folder at $app"
iscc=${ISCC:-}
if [[ -z $iscc ]]; then
    for candidate in "${LOCALAPPDATA:-}"/Programs/Inno\ Setup\ */ISCC.exe "/c/Program Files (x86)"/Inno\ Setup\ */ISCC.exe \
        "/c/Program Files"/Inno\ Setup\ */ISCC.exe; do
        [[ -f $candidate ]] && iscc=$candidate
    done
fi
[[ -n $iscc && -f $iscc ]] || die "no Inno Setup compiler (install Inno Setup or set ISCC)"
win() { cygpath -w "$1"; }
signing=()
if [[ -n ${SIGN_SCRIPT:-} ]]; then
    bash "$SIGN_SCRIPT" "$app"/*.exe "$app"/*.dll
    # ISCC runs the command itself: $q is a quote, $f the quoted file to sign.
    signing=("/DSignTool=signer" "/Ssigner=\$q$(cygpath -m "$BASH")\$q \$q$(cygpath -m "$SIGN_SCRIPT")\$q \$f")
fi
# Git Bash would rewrite ISCC's /D… switches as POSIX paths.
MSYS2_ARG_CONV_EXCL='*' "$iscc" /Qp "/DAppVersion=$version" "/DAppSourceDir=$(win "$app")" "/DIconFile=$(win "$icon")" \
    "/DOutputDir=$(win "$out")" "/DArch=$inno_arch" "/DOutputBaseName=$APP_NAME-$version-windows-$asset_arch-setup" \
    ${signing[@]+"${signing[@]}"} "$(win "$root/tools/windows/ymusic.iss")"
echo "package-windows: $out/$APP_NAME-$version-windows-$asset_arch-setup.exe"
