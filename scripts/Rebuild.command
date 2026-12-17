#!/bin/sh
# Double-click to rebuild Yo Chat and reopen it. Output: local/Freefall.app
set -eu
cd "$(dirname "$0")/.."

echo "Rebuilding Yo Chat (this takes about a minute)..."
osascript -e 'tell application id "ai.freefall.app" to quit' >/dev/null 2>&1 || true
sleep 1

if ./scripts/assistant-build; then
    echo
    echo "Built local/Freefall.app. Opening it..."
    open local/Freefall.app
    echo "Done. You can close this window."
else
    echo
    echo "The build failed. Scroll up for the error." >&2
    exit 1
fi
