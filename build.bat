@echo off
chcp 65001 >nul
title RBX Cursor Studio - Derleme
cd /d "%~dp0"
where cargo >nul 2>nul
if errorlevel 1 (
    echo [HATA] Rust bulunamadi. https://rustup.rs adresinden kurup tekrar dene.
    start https://rustup.rs
    pause
    exit /b 1
)
cargo build --release -p rbxcs-app
if errorlevel 1 ( pause & exit /b 1 )
echo.
echo [OK] Hazir: target\release\rbx-cursor-studio.exe
start "" "target\release"
pause
