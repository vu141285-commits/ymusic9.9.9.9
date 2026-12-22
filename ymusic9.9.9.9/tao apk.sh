chmod +x gradlew
./gradlew :androidApp:assembleRelease







Build APK (Android):
Bash




export ANDROID_HOME="C:/Users/lenanalebaobao/Android/Sdk"
export PATH="/c/Program Files/nodejs:$PATH"
cd /c/Users/lenanalebaobao/Documents/GitHub/YMusicV4
./gradlew :androidApp:assembleDebug
(File đầu ra: androidApp/build/outputs/apk/debug/androidApp-debug.apk)
   
   
   
   
   
   
   
   
   
   
   Build EXE & bộ cài đặt (Windows):
Bash




export PATH="/ucrt64/bin:$PATH"
export FFMPEG_BUILD_DIR="/c/Users/lenanalebaobao/Documents/GitHub/ffmpeg ymusic"
cd /c/Users/lenanalebaobao/Documents/GitHub/YMusicV4/desktopRust
YMUSIC_V4_DIR="$(cd .. && pwd)" YMUSIC_VERSION_NAME="9.9.9.9" cargo build --release --features production -p ymusic
mkdir -p target/bundle/YMusic
cp -f "$FFMPEG_BUILD_DIR/out/windows-x86_64/pack/"*.dll target/bundle/YMusic/ 2>/dev/null || true
cp -f target/release/*.dll target/bundle/YMusic/ 2>/dev/null || true
cp -f /ucrt64/bin/libwinpthread-1.dll /ucrt64/bin/libz-1.dll target/bundle/YMusic/ 2>/dev/null || true
cp -f target/release/ymusic.exe target/bundle/YMusic/YMusic.exe
cp -f tools/windows/ffmpeg.exe target/bundle/YMusic/ffmpeg.exe
rm -f target/bundle/YMusic-*-setup.exe
tools/package-windows.sh --setup-only --out "$PWD/target/bundle"
(File đầu ra: desktopRust/target/bundle/YMusic/YMusic.exe và desktopRust/target/bundle/YMusic-*-setup.exe)








cp /mnt/c/Users/Administrator/Downloads/eq-icon/YMusicV4-31.zip ~/
unzip -o -q ~/YMusicV4-31.zip -d ~/ymusic9.9.9.9









