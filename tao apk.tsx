ls -la /mnt/c/Users/Administrator/Downloads/ymusic9.9.9.9/ymusic9.9.9.9/androidApp/build.gradle*



1. Mở PowerShell (Windows) và dán đúng 1 dòng này (không cần mật khẩu):
Powershell
wsl -u root -- sh -c "apt update && apt install -y openjdk-21-jdk git patchelf build-essential autoconf automake libtool pkg-config nasm cmake ninja-build curl unzip rsync dos2unix nodejs npm"



bash /tmp/build-ymusic-apk.sh


sed -i 's|if \[\[ -f "\$BASE/ffmpeg-build/scripts/build-android.sh" \]\]; then|if [[ ! -f "$FFMPEG_DIR/scripts/build-android.sh" \&\& -f "$BASE/ffmpeg-build/scripts/build-android.sh" ]]; then|' /tmp/build-ymusic-apk.sh
find "$HOME/ffmpeg-build" -name 'aclocal.m4' -exec touch {} +
sleep 1
find "$HOME/ffmpeg-build" \( -name 'config.h.in' -o -name 'configure' -o -name 'Makefile.in' \) -exec touch {} +
mkdir -p /tmp/at-shim
printf '#!/bin/sh\nexit 0\n' > /tmp/at-shim/aclocal-1.20
printf '#!/bin/sh\nexit 0\n' > /tmp/at-shim/automake-1.20
chmod +x /tmp/at-shim/aclocal-1.20 /tmp/at-shim/automake-1.20
PATH="/tmp/at-shim:$PATH" bash /tmp/build-ymusic-apk.sh




sed -i 's/val inks = remember(DesignColors\.isDark) { EqInks(DesignColors\.isDark) }/val isDark = DesignColors.isDark\n    val inks = remember(isDark) { EqInks(isDark) }/' \
  "$HOME/ymusic-apk/commonUi/src/commonMain/kotlin/io/ymusic/ui/EqualizerSheet.kt" \
  "/mnt/c/Users/Administrator/Downloads/ymusic9.9.9.9/ymusic9.9.9.9/commonUi/src/commonMain/kotlin/io/ymusic/ui/EqualizerSheet.kt"
cd "$HOME/ymusic-apk" && \
export ANDROID_HOME="$HOME/Android/Sdk" ANDROID_NDK_ROOT="$ANDROID_HOME/ndk/28.2.13676358" && \
./gradlew :androidApp:assembleDebug && \
cp -f androidApp/build/outputs/apk/debug/*.apk /mnt/c/Users/Administrator/Downloads/ymusic9.9.9.9/ && \
ls -lh /mnt/c/Users/Administrator/Downloads/ymusic9.9.9.9/*.apk


