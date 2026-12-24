@echo off
cd /d "%~dp0"
cargo 3gx build %*
echo.
pause
