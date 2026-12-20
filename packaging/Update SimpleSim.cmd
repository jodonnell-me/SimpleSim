@echo off
rem Double-click to update SimpleSim in this folder. It asks which version you want.
rem It only runs when you start it. SimpleSim itself never goes online.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0update.ps1"
echo.
pause
