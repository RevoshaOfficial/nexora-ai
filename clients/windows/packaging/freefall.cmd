@echo off
rem Start the Freefall Windows desktop companion.
rem The companion runs the existing Python agent for each Preview, Live or Talk request.
setlocal EnableExtensions DisableDelayedExpansion
set "HERE=%~dp0"
if not exist "%HERE%freefall-buddy.ps1" (
  echo Freefall companion is missing. Repair or reinstall Freefall.
  exit /b 1
)
start "Freefall companion" powershell.exe -NoProfile -STA -WindowStyle Hidden -ExecutionPolicy Bypass -File "%HERE%freefall-buddy.ps1"
exit /b 0
