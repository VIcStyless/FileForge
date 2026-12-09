#!/usr/bin/env bash
# End-to-end test of FileForge Cloud with the real CLI against a running server.
#   FILEFORGE_SERVER=http://127.0.0.1:8787 FF=engine/target/debug/fileforge scripts/e2e-cloud.sh
# Uses throwaway accounts (e2e-<random>@example.test) and temp folders; two
# FILEFORGE_HOME directories simulate two devices for the sync/conflict tests.
set -euo pipefail
FF=${FF:-engine/target/release/fileforge}
FF=$(realpath "$FF")
S=${FILEFORGE_SERVER:?set FILEFORGE_SERVER}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
A() { FILEFORGE_HOME=$T/A FILEFORGE_SERVER=$S "$FF" "$@"; }
B() { FILEFORGE_HOME=$T/B FILEFORGE_SERVER=$S "$FF" "$@"; }
ok() { printf '  ✔ %s\n' "$1"; }
fail() { printf '  ✘ %s\n' "$1"; exit 1; }
mkdir -p "$T/A" "$T/B" "$T/dl" "$T/dA" "$T/dB"
EMAIL="e2e-$RANDOM$RANDOM@example.test"; PW="e2e-$(head -c 9 /dev/urandom | base64 | tr -dc a-zA-Z0-9)xx"

echo "== cuenta"
echo "$PW" | A register --email "$EMAIL" --name E2E --password-stdin >/dev/null && ok "registro"
echo "$PW" | B login --email "$EMAIL" --password-stdin >/dev/null && ok "login en un segundo dispositivo"
[ "$(A --json cloud sessions | python3 -c 'import sys,json;print(len(json.load(sys.stdin)["sessions"]))')" = 2 ] && ok "2 sesiones" || fail "sesiones"

echo "== archivos"
head -c 20000000 /dev/urandom > "$T/big.bin"; printf '# Hola\n' > "$T/doc.md"
A cloud mkdir /Docs/Sub >/dev/null && ok "mkdir -p"
A cloud upload "$T/big.bin" "$T/doc.md" --to /Docs >/dev/null && ok "subida multiparte (20 MB) + pequeña"
A cloud download /Docs/big.bin -o "$T/dl" >/dev/null
[ "$(sha256sum < "$T/big.bin")" = "$(sha256sum < "$T/dl/big.bin")" ] && ok "descarga íntegra (SHA-256)" || fail "hash"
printf 'v2\n' >> "$T/doc.md"; A cloud upload "$T/doc.md" --to /Docs --on-conflict version >/dev/null
[ "$(A --json cloud versions /Docs/doc.md | python3 -c 'import sys,json;print(len(json.load(sys.stdin)["items"]))')" = 2 ] && ok "versiones" || fail "versiones"
A cloud search big | grep -q big.bin && ok "búsqueda"
A cloud mv /Docs/doc.md /Docs/Sub >/dev/null && A cloud ls /Docs/Sub | grep -q doc.md && ok "mover"
A cloud cp /Docs/Sub/doc.md / >/dev/null && A cloud ls / | grep -q doc.md && ok "copiar"

echo "== compartir"
URL=$(A --json cloud share /Docs/big.bin --password secreto1 --max-downloads 1 | python3 -c 'import sys,json;print(json.load(sys.stdin)["url"])'); TOK=${URL##*/}
[ "$(curl -s -o /dev/null -w '%{http_code}' "$S/s/$TOK")" = 401 ] && ok "pide contraseña"
DL=$(curl -s -X POST -H 'content-type: application/json' -d '{"password":"secreto1"}' "$S/api/v1/public/shares/$TOK/download" | python3 -c 'import sys,json;print(json.load(sys.stdin)["url"])')
[ "$(curl -s "$DL" | sha256sum)" = "$(sha256sum < "$T/big.bin")" ] && ok "descarga pública firmada"
[ "$(curl -s -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' -d '{"password":"secreto1"}' "$S/api/v1/public/shares/$TOK/download")" = 410 ] && ok "límite de descargas"

echo "== papelera"
A cloud rm /Docs/big.bin >/dev/null
ID=$(A --json cloud trash list | python3 -c 'import sys,json;print(json.load(sys.stdin)["items"][0]["id"])')
A cloud trash restore "$ID" >/dev/null && A cloud ls /Docs | grep -q big.bin && ok "restaurar"

echo "== sincronización (dos dispositivos)"
echo "hola" > "$T/dA/nota.txt"; mkdir -p "$T/dA/fotos"; head -c 300000 /dev/urandom > "$T/dA/fotos/a.bin"
A cloud sync --add "$T/dA" --remote /Sync >/dev/null; B cloud sync --add "$T/dB" --remote /Sync >/dev/null
A cloud sync >/dev/null; B cloud sync >/dev/null
diff -r "$T/dA" "$T/dB" >/dev/null && ok "réplica inicial"
echo "editado" >> "$T/dA/nota.txt"; A cloud sync >/dev/null; B cloud sync >/dev/null
diff "$T/dA/nota.txt" "$T/dB/nota.txt" >/dev/null && ok "propagación de cambios"
echo "A" > "$T/dA/nota.txt"; echo "B" > "$T/dB/nota.txt"; A cloud sync >/dev/null; B cloud sync >/dev/null || true
ls "$T/dB" | grep -q "conflicto" && [ "$(cat "$T/dB/nota.txt")" = "A" ] && ok "conflicto: se conservan las dos versiones"
rm "$T/dB/fotos/a.bin"; B cloud sync >/dev/null; A cloud sync >/dev/null
[ ! -e "$T/dA/fotos/a.bin" ] && ok "borrado propagado (a papeleras)"

echo "== conversión en la nube"
A cloud convert /Docs/Sub/doc.md --to html --save cloud >/dev/null && A cloud ls /Docs/Sub | grep -q doc.html && ok "md → html sin salir del flujo de la nube"

echo "== sesión"
A cloud revoke "$(A --json cloud sessions | python3 -c 'import sys,json;print([s["id"] for s in json.load(sys.stdin)["sessions"] if not s["current"]][0])')" >/dev/null 2>&1 || true
set +e; B cloud ls / >/dev/null 2>&1; code=$?; set -e
[ "$code" = 7 ] && ok "sesión revocada → código de salida 7" || fail "revocación ($code)"
A logout >/dev/null && ok "logout"
echo "E2E OK"
