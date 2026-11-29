#!/usr/bin/env sh
# Server statico locale per dist/ (qualsiasi web server statico va bene).
set -eu
cd "$(dirname "$0")/../dist"
PORT="${PORT:-8080}"
echo "Cumbinin su http://localhost:$PORT"
exec python3 -m http.server "$PORT" --bind 127.0.0.1
