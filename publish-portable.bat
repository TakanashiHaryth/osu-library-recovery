@echo off
echo ========================================================
echo Building Osu_Library_Recovery (Rust + egui, win-x64)
echo ========================================================
cargo build --release --bin Osu_Library_Recovery
if errorlevel 1 exit /b 1
if not exist "publish\Osu_Library_Recovery" mkdir "publish\Osu_Library_Recovery"
copy /Y "target\release\Osu_Library_Recovery.exe" "publish\Osu_Library_Recovery\Osu_Library_Recovery.exe" >nul
echo.
echo ========================================================
echo Build complete! Executable is located at:
echo   publish\Osu_Library_Recovery\Osu_Library_Recovery.exe
echo ========================================================
pause
