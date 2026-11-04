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
curl -sf "$BASE/api/public/ping-overview" | json "len(d['nodes'])" | grep -q 1 || fail "ping overview"

# One-off latency test: the simulated agent does not announce it.
T=$(post /api/admin/ping-tasks/test '{"kind":"tcp","target":"127.0.0.1:1","all_nodes":true}' | json "d[0]['status']")
[ "$T" = unsupported ] || fail "ping test: $T"

# Latency rule and maintenance window.
post /api/admin/rules '{"name":"lat","kind":"ping","params":{"task_id":1,"metric":"loss","threshold":50},"all_nodes":true,"enabled":true}' >/dev/null || fail "ping rule"
NOW=$(date +%s)
post /api/admin/maintenance "{\"name\":\"m\",\"all_nodes\":true,\"starts_at\":$NOW,\"ends_at\":$((NOW + 3600))}" >/dev/null || fail "maintenance"

# Status page: public, at its own path, without anything private; paths the panel uses are refused.
post /api/admin/status-pages '{"slug":"status","title":"S","node_ids":[1],"task_ids":[1],"show_latency":true,"enabled":true}' >/dev/null || fail "status page"
BODY=$(curl -sf "$BASE/api/status/status") || fail "status api"
[ "$(echo "$BODY" | json "d['nodes'][0]['status']")" = up ] || fail "status page node"
echo "$BODY" | grep -q '127.0.0.1' && fail "status page leaks the probe target"
[ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/status/nope")" = 404 ] || fail "unknown status page"
[ "$(curl -s -o /dev/null -w '%{http_code}' -b "$COOKIES" -H 'content-type: application/json' -d '{"slug":"admin","title":"x"}' "$BASE/api/admin/status-pages")" = 400 ] || fail "reserved path"

# First-run wizard: pending on a fresh install, done after submitting it.
get() { curl -sf -b "$COOKIES" "$BASE$1"; }
[ "$(get /api/admin/setup | json "d['done']")" = False ] || fail "setup should be pending"
post /api/admin/setup '{"retention":{"bucket_1m_minutes":720,"metric_days":{"cpu":30}},"site_name":"Smoke","panel_url":"","private_site":false}' >/dev/null || fail "setup"
[ "$(get /api/admin/setup | json "d['done']")" = True ] || fail "setup not marked done"
[ "$(get /api/admin/settings | json "d['retention']['bucket_1m_minutes']")" = 720 ] || fail "retention not saved"
[ "$(get /api/admin/settings | json "d['retention']['metric_days']['cpu']")" = 30 ] || fail "metric retention not saved"
# Metrics left out keep their default days.
[ "$(get /api/admin/settings | json "d['retention']['metric_days']['mem']")" = 365 ] || fail "metric retention defaults"

# Monitoring store: migrate to another SQLite file and keep the history.
if [ -z "${VESPERA_DATABASE_URL:-}" ]; then
  post /api/admin/storage/switch '{"storage":{"kind":"sqlite","path":"moved.db"},"mode":"migrate"}' >/dev/null || fail "storage switch"
  for _ in $(seq 1 50); do
    STATE=$(get /api/admin/storage/status | json "d['state']")
    [ "$STATE" = running ] || break
    sleep 0.2
  done
  [ "$STATE" = done ] || fail "storage migration: $(get /api/admin/storage/status)"
  [ -f "$WORK/data/moved.db" ] || fail "moved.db not created"
  E2=$(get /api/admin/ssh/events | json "len(d['items'])")
  [ "$E2" -ge "$E" ] || fail "ssh events after migration: $E2 < $E"
  sleep 1.5
  E3=$(get /api/admin/ssh/events | json "len(d['items'])")
  [ "$E3" -gt "$E2" ] || fail "no new ssh events written after migration"
else
  [ "$(get /api/admin/storage | json "d['locked']")" = True ] || fail "storage should be locked by VESPERA_DATABASE_URL"
fi

# Private site: guests are locked out, admins are not.
put_settings() {
  curl -sf -b "$COOKIES" "$BASE/api/admin/settings" | python3 -c "import json,sys; d=json.load(sys.stdin); d.update($1); print(json.dumps(d))" \
    | curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d @- "$BASE/api/admin/settings" >/dev/null
}
put_settings "private_site=True"
[ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/public/nodes")" = 401 ] || fail "private site not enforced"
curl -sf -b "$COOKIES" "$BASE/api/public/nodes" >/dev/null || fail "admin blocked on private site"
# A share link lets guests in until it is revoked.
SHARE=$(post /api/admin/share '{"hours":1}' | json "d['path']") || fail "share link"
GUEST="$WORK/guest"
[ "$(curl -s -c "$GUEST" -o /dev/null -w '%{http_code}' "$BASE$SHARE")" = 302 ] || fail "share link redirect"
curl -sf -b "$GUEST" "$BASE/api/public/nodes" >/dev/null || fail "share cookie not accepted"
curl -sf -b "$COOKIES" -X DELETE "$BASE/api/admin/share" >/dev/null || fail "share revoke"
[ "$(curl -s -b "$GUEST" -o /dev/null -w '%{http_code}' "$BASE/api/public/nodes")" = 401 ] || fail "revoked share still works"
put_settings "private_site=False"

# Dashboard, traffic report preview and a backup.
get /api/admin/dashboard | json "d['online']" | grep -q 1 || fail "dashboard"
RID=$(post /api/admin/rules '{"name":"r","kind":"traffic_report","params":{},"all_nodes":true,"enabled":true}' | json "d['id']") || fail "report rule"
post "/api/admin/rules/$RID/report" '{"kind":"weekly","preview":true}' | json "d['body']" | grep -q smoke || fail "report preview"
curl -sf -b "$COOKIES" -o "$WORK/backup.zip" "$BASE/api/admin/backup/download" || fail "backup download"
python3 -c "import zipfile,sys; n=zipfile.ZipFile(sys.argv[1]).namelist(); assert 'manifest.json' in n and 'vespera.db' in n, n" "$WORK/backup.zip" || fail "backup content"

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
