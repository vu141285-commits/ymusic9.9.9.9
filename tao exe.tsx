pacman -Syu --needed git make diffutils autoconf automake libtool patch mingw-w64-ucrt-x86_64-toolchain mingw-w64-ucrt-x86_64-cmake mingw-w64-ucrt-x86_64-meson mingw-w64-ucrt-x86_64-ninja mingw-w64-ucrt-x86_64-nasm mingw-w64-ucrt-x86_64-pkgconf mingw-w64-ucrt-x86_64-zlib




cd /c/Users/Administrator/Downloads/ymusic9.9.9.9/ffmpeg-build
scripts/build-desktop.sh




winget install -e --id EclipseAdoptium.Temurin.21.JDK


Cài JDK 21:
Powershell
winget install -e --id EclipseAdoptium.Temurin.21.JDK



Trỏ JAVA_HOME sang JDK 21, tắt daemon cũ rồi build Engine JS:
Powershell
cd C:\Users\Administrator\Downloads\ymusic9.9.9.9\ymusic9.9.9.9
$env:JAVA_HOME = (Get-ChildItem "C:\Program Files\Eclipse Adoptium\jdk-21*" -Directory | Select-Object -First 1).FullName
$env:PATH = "$env:JAVA_HOME\bin;$env:PATH"
java -version
.\gradlew.bat --stop
.\gradlew.bat :engine-js:closureJs :engine-js:closurePlayerJs


Cửa sổ 2: MSYS2 UCRT64 (cửa sổ vừa báo [desktop] BUILD_OK)
Chạy đóng gói .exe:
Bash
export PATH="/c/Users/Administrator/.cargo/bin:$PATH"
cd /c/Users/Administrator/Downloads/ymusic9.9.9.9/ymusic9.9.9.9/desktopRust
sed -i 's/\r$//' tools/package-windows.sh
FFMPEG_BUILD_DIR="/c/Users/Administrator/Downloads/ymusic9.9.9.9/ffmpeg-build" tools/package-windows.sh --setup

