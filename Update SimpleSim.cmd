@echo off
rem Double-click to update this folder and download the newest SimpleSim build into app\
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\update.ps1"
echo.
pause
