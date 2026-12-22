$env:TMP = "C:\Users\lenanalebaobao\AppData\Local\Temp"
$env:TEMP = $env:TMP
Remove-Item Env:TMPDIR -ErrorAction SilentlyContinue
$env:FFMPEG_BUILD_DIR = "H:\ymusic9.9.9.9\ffmpeg-build"
$env:YMUSIC_V4_DIR = "H:\ymusic9.9.9.9"
$env:PATH = "C:\Users\lenanalebaobao\.cargo\bin;C:\msys64\ucrt64\bin;C:\Program Files\Git\cmd;" + $env:PATH
cargo build --release --features production -p ymusic 2>&1 | Select-String -Pattern "undefined|ld\.exe|Permission|error" | Select-Object -First 15
