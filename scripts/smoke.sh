#!/usr/bin/env bash
# End-to-end smoke test: start the panel, log in, create a node and a ping
# task, stream simulated agent data (including an SSH login) and check that
# it shows up through the API. Honors VESPERA_DATABASE_URL (default: SQLite).
#
#   bash scripts/smoke.sh [bin-dir]      # bin-dir defaults to target/debug
set -euo pipefail

BIN=${1:-target/debug}
PORT=${PORT:-25899}
BASE="http://127.0.0.1:$PORT"
WORK=$(mktemp -d)
COOKIES="$WORK/cookies"
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$WORK"' EXIT

fail() { echo "SMOKE FAIL: $*" >&2; echo "--- server log"; cat "$WORK/server.log" >&2 || true; exit 1; }
json() { python3 -c "import json,sys; d=json.load(sys.stdin); print($1)"; }

VESPERA_LISTEN="127.0.0.1:$PORT" VESPERA_DATA_DIR="$WORK/data" VESPERA_ADMIN_PASSWORD=smoke-pass-123 \
  "$BIN/vespera" >"$WORK/server.log" 2>&1 &

for _ in $(seq 1 50); do curl -sf "$BASE/api/health" >/dev/null && break; sleep 0.2; done
curl -sf "$BASE/api/health" >/dev/null || fail "panel did not start"

curl -sf -c "$COOKIES" -H 'content-type: application/json' \
  -d '{"username":"admin","password":"smoke-pass-123"}' "$BASE/api/auth/login" >/dev/null || fail "login"
post() { curl -sf -b "$COOKIES" -H 'content-type: application/json' -d "$2" "$BASE$1"; }

TOKEN=$(post /api/admin/nodes '{"name":"smoke","traffic_limit":1073741824}' | json "d['token']") || fail "create node"
UUID=$(curl -sf -b "$COOKIES" "$BASE/api/admin/nodes" | json "d[0]['uuid']")
post /api/admin/ping-tasks '{"name":"t","kind":"tcp","target":"127.0.0.1:1","interval_s":5,"all_nodes":true}' >/dev/null || fail "ping task"
post /api/admin/rules '{"name":"cpu","kind":"load","params":{"metric":"cpu","threshold":99,"duration_s":60},"all_nodes":true,"enabled":true}' >/dev/null || fail "rule"

"$BIN/vespera-bench" -e "ws://127.0.0.1:$PORT" --tokens "$TOKEN" --interval 0.5 --ssh-every 1 >"$WORK/bench.log" 2>&1 &
sleep 4

curl -sf "$BASE/api/public/nodes" | json "d[0]['online']" | grep -q True || fail "node not online"
N=$(curl -sf "$BASE/api/public/nodes/$UUID/metrics?range=live" | json "len(d['ts'])")
[ "$N" -ge 3 ] || fail "live metrics: $N samples"
E=$(curl -sf -b "$COOKIES" "$BASE/api/admin/ssh/events" | json "len(d['items'])")
[ "$E" -ge 1 ] || fail "ssh events: $E"
curl -sf "$BASE/api/public/nodes/$UUID/ping?range=1h" >/dev/null || fail "ping api"
curl -sf "$BASE/api/public/nodes/$UUID/metrics?range=24h" >/dev/null || fail "history api"
curl -sf -b "$COOKIES" "$BASE/api/admin/ssh/fails?hours=24" >/dev/null || fail "fails api"
curl -sf -b "$COOKIES" "$BASE/api/admin/system" | json "d['db_kind']"

# Private site: guests are locked out, admins are not.
put_settings() {
  curl -sf -b "$COOKIES" "$BASE/api/admin/settings" | python3 -c "import json,sys; d=json.load(sys.stdin); d.update($1); print(json.dumps(d))" \
    | curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d @- "$BASE/api/admin/settings" >/dev/null
}
put_settings "private_site=True"
[ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/public/nodes")" = 401 ] || fail "private site not enforced"
curl -sf -b "$COOKIES" "$BASE/api/public/nodes" >/dev/null || fail "admin blocked on private site"
put_settings "private_site=False"

# Theme: package the example, install, activate, serve, switch back.
python3 - "$WORK/theme.zip" <<'PY'
import os, sys, zipfile
root = os.path.join(os.path.dirname(os.path.abspath("scripts/smoke.sh")), "..", "examples", "theme-minimal")
with zipfile.ZipFile(sys.argv[1], "w") as z:
    for f in os.listdir(root):
        z.write(os.path.join(root, f), f)
PY
curl -sf -b "$COOKIES" -H 'content-type: application/zip' --data-binary @"$WORK/theme.zip" "$BASE/api/admin/themes" >/dev/null || fail "theme upload"
post /api/admin/themes/minimal/activate '{}' >/dev/null || fail "theme activate"
curl -sf "$BASE/" | grep -q 'app.js' || fail "theme not served"
curl -sf "$BASE/admin" | grep -q '/assets/' || fail "admin must keep the built-in UI"
post /api/admin/themes/default/activate '{}' >/dev/null

echo "SMOKE OK ($N live samples, $E ssh events)"
