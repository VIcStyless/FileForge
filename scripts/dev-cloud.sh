#!/usr/bin/env bash
# Local FileForge Cloud for development: PostgreSQL (data in .local-dev/pg) +
# the API on http://127.0.0.1:8787 with local signed storage.
#   scripts/dev-cloud.sh start|stop
# Then: FILEFORGE_SERVER=http://127.0.0.1:8787 fileforge login
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
D=$ROOT/.local-dev
PG_BIN=${PG_BIN:-$(dirname "$(command -v pg_ctl 2>/dev/null || echo "$HOME/.local/opt/postgresql/bin/pg_ctl")")}
case "${1:-start}" in
  start)
    mkdir -p "$D/storage"
    if [ ! -d "$D/pg" ]; then "$PG_BIN/initdb" -D "$D/pg" -U fileforge --auth=trust -E UTF8 >/dev/null; fi
    "$PG_BIN/pg_ctl" -D "$D/pg" -o "-p 54329 -k /tmp" -l "$D/pg.log" start >/dev/null || true
    sleep 1
    "$PG_BIN/psql" -h 127.0.0.1 -p 54329 -U fileforge -d postgres -tc "SELECT 1 FROM pg_database WHERE datname='fileforge'" | grep -q 1 \
      || "$PG_BIN/createdb" -h 127.0.0.1 -p 54329 -U fileforge fileforge
    (cd "$ROOT/backend" && cargo build --release -q)
    DATABASE_URL=postgres://fileforge@127.0.0.1:54329/fileforge PUBLIC_URL=http://127.0.0.1:8787 PORT=8787 \
      STORAGE=local STORAGE_DIR="$D/storage" nohup "$ROOT/backend/target/release/fileforge-server" > "$D/server.log" 2>&1 &
    echo $! > "$D/server.pid"
    sleep 2 && curl -s http://127.0.0.1:8787/healthz && echo
    ;;
  stop)
    [ -f "$D/server.pid" ] && kill "$(cat "$D/server.pid")" 2>/dev/null && rm -f "$D/server.pid"
    "$PG_BIN/pg_ctl" -D "$D/pg" stop -m fast >/dev/null 2>&1 || true
    echo "detenido"
    ;;
esac
