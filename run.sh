#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ ! -d ui/node_modules ]; then
    pnpm --dir ui install
fi
pnpm --dir ui build
cargo build --release -p hyperclix-p2pd -p hyperclixd
if pgrep -x hyperclixd >/dev/null 2>&1; then
    echo "[run.sh] Restarting existing hyperclixd so UI talks to freshly built daemon..." >&2
    pkill -TERM -x hyperclixd 2>/dev/null || true
    sleep 0.4
fi
exec cargo run --release -p hyperclix-ui -- "$@"
