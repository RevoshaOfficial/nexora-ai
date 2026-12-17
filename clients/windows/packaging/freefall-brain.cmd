@echo off
rem Start the bundled Freefall brain on ws://127.0.0.1:8765 (loopback only).
rem Then, in another terminal: freefall-windows --text "..." [--private APP]
rem -I: isolated, so user site-packages, PYTHONPATH and PYTHONUSERBASE cannot load code into the brain.
setlocal EnableExtensions DisableDelayedExpansion
rem Prefer an app-local .env; in a source checkout, use the repository .env.
if not defined FREEFALL_ENV_FILE if exist "%~dp0.env" set "FREEFALL_ENV_FILE=%~dp0.env"
if not defined FREEFALL_ENV_FILE if exist "%~dp0..\..\..\.env" set "FREEFALL_ENV_FILE=%~dp0..\..\..\.env"
if not defined FREEFALL_ENV_FILE if exist "%APPDATA%\Freefall\.env" set "FREEFALL_ENV_FILE=%APPDATA%\Freefall\.env"
rem Windows defaults use the Gemini API key in the selected .env file.
if not defined FREEFALL_PROVIDER set "FREEFALL_PROVIDER=gemini:gemini-3.1-flash-lite"
if not defined FREEFALL_DECIDER set "FREEFALL_DECIDER=gemini:gemini-decision-2"
if not defined FREEFALL_LIVE_PROVIDER set "FREEFALL_LIVE_PROVIDER=gemini-live:gemini-4-live"
if exist "%~dp0brain\python\python.exe" (
  "%~dp0brain\python\python.exe" -I -B -m freefall.cli serve %*
) else if exist "%~dp0..\..\..\.venv\Scripts\python.exe" (
  "%~dp0..\..\..\.venv\Scripts\python.exe" -I -B -m freefall.cli serve %*
) else (
  echo Freefall Python runtime not found.
  exit /b 1
)
