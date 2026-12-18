@echo off
rem 編譯（release）後前台執行；之後瀏覽器開 http://127.0.0.1:7878
cd /d %~dp0
cargo build --release
if errorlevel 1 exit /b 1
target\release\yue-model-tool.exe
