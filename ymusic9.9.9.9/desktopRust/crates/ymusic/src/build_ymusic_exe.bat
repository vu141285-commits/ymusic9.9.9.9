@echo off
cd /d "%~dp0"
cargo build --release -p ymusic
if %errorlevel% neq 0 (
    echo Build that bai!
    pause
    exit /b %errorlevel%
)
echo Build thanh cong: target\release\ymusic.exe
pause
