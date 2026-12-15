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

# Muting a node from the dashboard. SSH logins are the one thing a mute lets through,
# and they are what the simulated agent sends.
alerts() { curl -sf -b "$COOKIES" "$BASE/api/admin/dashboard" | json "$1"; }
[ "$(alerts "[a['muted'] for a in d['alerts'] if a.get('node_name') == 'smoke'][0]")" = False ] || fail "notifications not recorded"
[ "$(alerts "len(d['mutes'])")" = 0 ] || fail "dashboard mutes"
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"duration_s":3600}' "$BASE/api/admin/mutes/1" >/dev/null || fail "mute"
sleep 2.5
[ "$(alerts "d['mutes'][0]['node_name'], d['mutes'][0]['until'] is not None")" = "smoke True" ] || fail "dashboard lacks the mute"
[ "$(alerts "any(a['muted'] for a in d['alerts'])")" = False ] || fail "a mute held back SSH logins"
[ "$(curl -s -o /dev/null -w '%{http_code}' -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"duration_s":5}' "$BASE/api/admin/mutes/1")" = 400 ] || fail "too short a mute accepted"
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"duration_s":null}' "$BASE/api/admin/mutes/1" >/dev/null || fail "permanent mute"
[ "$(alerts "d['mutes'][0]['until']")" = None ] || fail "permanent mute has an end"
curl -sf -b "$COOKIES" -X DELETE "$BASE/api/admin/mutes/1" >/dev/null || fail "unmute"
[ "$(alerts "len(d['mutes'])")" = 0 ] || fail "mute not lifted"

# Plugin market: the plugins that used to come with the panel are installed from a
# catalog, here a local one served next to the packages. PLUGINS_DIR holds checkouts
# of the plugin repositories (Plugin-*); by default, next to this repository.
code() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
PLUGINS_DIR=${PLUGINS_DIR:-..}
MARKET_PORT=$((PORT + 1))
mkdir -p "$WORK/market"
python3 - "$WORK/market" "http://127.0.0.1:$MARKET_PORT" "$PLUGINS_DIR" <<'PY' || fail "market catalog"
import hashlib, json, os, sys, zipfile
out, base, src = sys.argv[1], sys.argv[2], sys.argv[3]
plugins = []
for repo in ["Plugin-Traffic-Report", "Plugin-Billing-Calendar", "Plugin-Status-Image"]:
    root = os.path.join(src, repo)
    m = json.load(open(os.path.join(root, "vespera-plugin.json")))
    name = f"{m['id']}-{m['version']}.zip"
    with zipfile.ZipFile(os.path.join(out, name), "w", zipfile.ZIP_DEFLATED) as z:
        for d, _, files in os.walk(root):
            rel = os.path.relpath(d, root)
            if rel.split(os.sep)[0] in (".git", ".github", "dist", "scripts", "test"):
                continue
            for f in files:
                p = os.path.join(d, f)
                if f.endswith(".md") or f.startswith(".") or f == "package.json":
                    continue
                z.write(p, os.path.relpath(p, root))
    data = open(os.path.join(out, name), "rb").read()
    plugins.append({"id": m["id"], "name": m["name"], "version": m["version"], "vespera": m.get("vespera", ""),
                    "download": f"{base}/{name}", "sha256": hashlib.sha256(data).hexdigest(), "size": len(data),
                    "permissions": sorted(m.get("permissions", []))})
plugins.append({"id": "tampered", "name": "x", "version": "1.0.0", "download": f"{base}/{plugins[0]['download'].rsplit('/', 1)[1]}", "sha256": "0" * 64})
plugins.append({"id": "Broken", "version": "x"})
json.dump({"schema": 1, "updated_at": "2026-11-16T00:00:00Z", "plugins": sorted(plugins, key=lambda p: p["id"])}, open(os.path.join(out, "v1.json"), "w"))
PY
(cd "$WORK/market" && exec python3 -m http.server "$MARKET_PORT" --bind 127.0.0.1 >"$WORK/market.log" 2>&1) &
for _ in $(seq 1 50); do curl -sf "http://127.0.0.1:$MARKET_PORT/v1.json" >/dev/null && break; sleep 0.1; done
put_settings_early() {
  curl -sf -b "$COOKIES" "$BASE/api/admin/settings" | python3 -c "import json,sys; d=json.load(sys.stdin); d.update($1); print(json.dumps(d))" \
    | curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d @- "$BASE/api/admin/settings" >/dev/null
}
[ "$(curl -sf -b "$COOKIES" "$BASE/api/admin/plugins" | json "len(d)")" = 0 ] || fail "plugins come with a fresh panel"
put_settings_early "plugin_market_url='http://127.0.0.1:$MARKET_PORT/v1.json'"
MARKET=$(curl -sf -b "$COOKIES" "$BASE/api/admin/plugins/market?refresh=true") || fail "market listing"
[ "$(echo "$MARKET" | json "sorted(p['id'] for p in d['plugins']), d['skipped'], d['error']")" = "['billing-calendar', 'status-image', 'tampered', 'traffic-report'] 1 None" ] || fail "market listing: $MARKET"
[ "$(code -b "$COOKIES" -X POST "$BASE/api/admin/plugins/market/tampered/install")" = 400 ] || fail "a package with the wrong digest was installed"
[ "$(code -b "$COOKIES" -X POST "$BASE/api/admin/plugins/market/nope/install")" = 400 ] || fail "a plugin not in the market was installed"
[ "$(code "$BASE/api/admin/plugins/market")" = 401 ] || fail "market open to guests"
for P in status-image billing-calendar traffic-report; do
  [ "$(curl -sf -b "$COOKIES" -X POST "$BASE/api/admin/plugins/market/$P/install" | json "d['id']")" = "$P" ] || fail "market install $P"
  [ "$(curl -sf -b "$COOKIES" "$BASE/api/admin/plugins" | json "[p for p in d if p['id']=='$P'][0]['enabled']")" = False ] || fail "$P from the market started on its own"
  H=$(curl -sf -b "$COOKIES" "$BASE/api/admin/plugins" | json "[p for p in d if p['id']=='$P'][0]['approval_hash']")
  post /api/admin/plugins/$P/enable "{\"approve\":\"$H\"}" >/dev/null || fail "enable $P"
done
[ "$(curl -sf -b "$COOKIES" "$BASE/api/admin/plugins/market" | json "[p['installed'] is not None and not p['update'] for p in d['plugins'] if p['id'] != 'tampered']")" = "[True, True, True]" ] || fail "market does not know what is installed"

# Status images, from the plugin: public pictures of a node, never of a hidden one.
IMG="$BASE/api/plugin/status-image"
curl -sf "$IMG/badge/node/$UUID.svg" | grep -q '>online<' || fail "node badge"
curl -sf "$IMG/badge/node/$UUID.svg?lang=zh&label=box" | grep -q '>box<' || fail "badge label"
curl -sf "$IMG/badge/node/$UUID.svg?metric=uptime" | grep -q '%<' || fail "uptime badge"
curl -s -D - -o /dev/null "$IMG/badge/node/$UUID.svg" | grep -qi 'content-type: image/svg+xml' || fail "badge type"
curl -sf "$IMG/card/$UUID.svg?theme=dark" | grep -q 'smoke' || fail "node card"
curl -sf "$IMG/board.svg" | grep -q '1 / 1 online' || fail "status board"
# The same pictures as PNG and JPEG, drawn by the panel, and as a live MJPEG stream.
magic() { curl -sf -o "$WORK/pic" "$1" && od -An -tx1 -N4 "$WORK/pic" | tr -d ' \n'; }
[ "$(magic "$IMG/card/$UUID.png")" = 89504e47 ] || fail "PNG card"
[ "$(magic "$IMG/board.jpg?theme=dark&scale=2" | cut -c1-6)" = ffd8ff ] || fail "JPEG board"
curl -s -D - -o /dev/null "$IMG/badge/node/$UUID.png" | grep -qi 'content-type: image/png' || fail "PNG type"
# The plugin's shortest refresh is 2 seconds by default, so 5 seconds bring 3 pictures.
curl -s --max-time 5 -D "$WORK/mjpeg.h" -o "$WORK/mjpeg" "$IMG/board.mjpeg?interval=1" || true
grep -qi 'content-type: multipart/x-mixed-replace; boundary=vespera-frame' "$WORK/mjpeg.h" || fail "MJPEG type"
grep -qi 'content-encoding' "$WORK/mjpeg.h" && fail "MJPEG stream was compressed"
[ "$(grep -c -a -- '--vespera-frame' "$WORK/mjpeg")" -ge 3 ] || fail "MJPEG stream did not keep going"
grep -q -a 'Content-Type: image/jpeg' "$WORK/mjpeg" || fail "MJPEG frames"
[ "$(code "$IMG/badge/node/nope.svg")" = 404 ] || fail "badge for an unknown node"
[ "$(code "$IMG/targets")" = 401 ] || fail "the plugin's admin route is open"
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"name":"smoke","hidden":true,"traffic_limit":1073741824}' "$BASE/api/admin/nodes/1" >/dev/null || fail "hide node"
sleep 3.5
[ "$(code "$IMG/badge/node/$UUID.svg")" = 404 ] || fail "badge for a hidden node"
curl -sf "$IMG/board.svg" | grep -q 'smoke' && fail "hidden node on the board"
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"name":"smoke","hidden":false,"traffic_limit":1073741824}' "$BASE/api/admin/nodes/1" >/dev/null || fail "show node"
sleep 3.5
# Status images stay public on a private site.
put_settings_early "private_site=True"
curl -sf "$IMG/badge/node/$UUID.svg" | grep -q '>online<' || fail "badge on a private site"
put_settings_early "private_site=False"

# Billing calendar: a month of dates, and a feed behind a secret address.
CALP="$BASE/api/plugin/billing-calendar"
EXP=$(python3 -c "import time; print(int(time.time()) + 5 * 86400)")
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d "{\"name\":\"smoke\",\"traffic_limit\":1073741824,\"price\":5,\"currency\":\"USD\",\"billing_cycle\":30,\"auto_renew\":true,\"expired_at\":$EXP}" "$BASE/api/admin/nodes/1" >/dev/null || fail "bill node"
[ "$(curl -sf -b "$COOKIES" "$CALP/month" | json "d['upcoming'][0]['name'], d['upcoming'][0]['days'], d['average']")" = "smoke 5 {'USD': 5.07}" ] || fail "calendar month"
[ "$(code "$CALP/month")" = 401 ] || fail "calendar open to guests"
[ "$(curl -sf -b "$COOKIES" "$CALP/feed-link" | json "d['path']")" = None ] || fail "calendar feed exists unasked"
[ "$(code "$CALP/feed/anything.ics")" = 404 ] || fail "calendar feed without an address"
CAL=$(post /api/plugin/billing-calendar/feed-link '{}' | json "d['path']") || fail "calendar address"
curl -sf "$BASE$CAL" | grep -q 'SUMMARY:smoke 续费' || fail "calendar feed"
curl -sf "$BASE$CAL?lang=en" | grep -q 'RRULE:FREQ=DAILY;INTERVAL=30' || fail "calendar feed repeats"
curl -s -D - -o /dev/null "$BASE$CAL" | grep -qi 'content-type: text/calendar' || fail "calendar type"
OLD=$CAL; CAL=$(post /api/plugin/billing-calendar/feed-link '{}' | json "d['path']")
[ "$(code "$BASE$OLD")" = 404 ] || fail "old calendar address still works"
curl -sf -b "$COOKIES" -X DELETE "$CALP/feed-link" >/dev/null || fail "calendar off"
[ "$(code "$BASE$CAL")" = 404 ] || fail "calendar still on"

# The accent picked in the admin UI is the site's, for everyone.
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"color":"#3e63dd"}' "$BASE/api/admin/accent" >/dev/null || fail "accent"
curl -sf "$BASE/" | grep -q -- '--accent:#3e63dd' || fail "accent not on the public page"
[ "$(code -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"color":"blue"}' "$BASE/api/admin/accent")" = 400 ] || fail "bad accent accepted"
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"color":""}' "$BASE/api/admin/accent" >/dev/null || fail "accent reset"
curl -sf "$BASE/" | grep -q -- '--accent:#3e63dd' && fail "accent not reset"

# On-demand node reports stay private, including on a public panel.
REPORT="/api/admin/nodes/$UUID/report"
[ "$(code "$BASE$REPORT")" = 401 ] || fail "node report open to guests"
[ "$(code -b "$COOKIES" "$BASE$REPORT?range=1y")" = 400 ] || fail "invalid report range accepted"
[ "$(code -b "$COOKIES" "$BASE/api/admin/nodes/missing/report")" = 404 ] || fail "unknown report node"
for pair in 24h:1 7d:7 30d:30; do
  BODY=$(curl -sf -b "$COOKIES" "$BASE$REPORT?range=${pair%:*}") || fail "node report: $pair"
  [ "$(echo "$BODY" | json "d['to'] - d['from']")" = "$((${pair#*:} * 86400))" ] || fail "report window: $pair"
  [ "$(echo "$BODY" | json "d['node']['name'], d['node']['current'] is not None, d['ssh']['logins'] > 0, d['probes'][0]['name']")" = 'smoke True True t' ] || fail "report snapshot: $pair"
  if echo "$BODY" | grep -Eq '"(token|ipv4|ipv6|username|ip|key_fp|target|body|remark)":|127\.0\.0\.1'; then fail "private fields in report"; fi
done

# One-off latency test: the simulated agent does not announce it.
result() { grep '"type":"result"' | head -1 | sed 's/^data: *//'; }
T=$(post /api/admin/ping-tasks/test '{"kind":"tcp","target":"127.0.0.1:1","all_nodes":true}' | result | json "d['status']")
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
[ "$(curl -s -b "$GUEST" -o /dev/null -w '%{http_code}' "$BASE$REPORT")" = 401 ] || fail "node report open to shared access"
curl -sf -b "$GUEST" "$BASE/api/public/nodes" >/dev/null || fail "share cookie not accepted"
curl -sf -b "$COOKIES" -X DELETE "$BASE/api/admin/share" >/dev/null || fail "share revoke"
[ "$(curl -s -b "$GUEST" -o /dev/null -w '%{http_code}' "$BASE/api/public/nodes")" = 401 ] || fail "revoked share still works"
put_settings "private_site=False"

# Dashboard and a backup.
get /api/admin/dashboard | json "d['online']" | grep -q 1 || fail "dashboard"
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

# Latency test on a card: admins only until opened to visitors, then rate limited.
CARD="$BASE/api/public/nodes/$UUID/ping-test"
code() { curl -s -o /dev/null -w '%{http_code}' -X POST "$@"; }
[ "$(code "$CARD")" = 403 ] || fail "card test open to guests"
post "/api/public/nodes/$UUID/ping-test" '{}' | result | json "d['status']" | grep -q unsupported || fail "card test as admin"
put_settings "card_ping_test_public=True"
BODY=$(curl -sf -X POST "$CARD") || fail "card test as guest"
echo "$BODY" | grep -q '127.0.0.1' && fail "card test leaks the probe target"
[ "$(curl -sf -X POST "$CARD" | result | json "d['status']")" = unsupported ] || fail "card test replay"
for _ in 1 2 3 4; do curl -sf -X POST "$CARD" >/dev/null || fail "card test within the limit"; done
[ "$(code "$CARD")" = 429 ] || fail "card test not rate limited"
[ "$(code -H 'origin: https://evil.example.net' "$CARD")" = 403 ] || fail "card test accepts other origins"
put_settings "card_ping_test_public=False"

# Sessions: the least recently used goes past the limit, others can be revoked at once.
sessions() { get /api/admin/sessions | json "len(d)"; }
login() { curl -sf -c "$1" -H 'content-type: application/json' -d '{"username":"admin","password":"smoke-pass-123"}' "$BASE/api/auth/login" >/dev/null || fail "login $1"; }
me() { curl -s -b "$1" -o /dev/null -w '%{http_code}' "$BASE/api/auth/me"; }
login "$WORK/s1"
login "$WORK/s2"
[ "$(sessions)" -ge 3 ] || fail "sessions before the limit: $(sessions)"
put_settings "session_max=2"
[ "$(sessions)" = 2 ] || fail "limit on save: $(sessions)"
[ "$(me "$COOKIES")" = 200 ] || fail "saving the limit ended the current session"
put_settings "session_max=0"
login "$WORK/s3"
[ "$(me "$WORK/s3")" = 200 ] || fail "new session"
curl -sf -b "$COOKIES" -X DELETE "$BASE/api/admin/sessions" >/dev/null || fail "revoke others"
[ "$(sessions)" = 1 ] || fail "others still signed in: $(sessions)"
[ "$(me "$WORK/s3")" = 401 ] || fail "revoked session still works"
[ "$(me "$COOKIES")" = 200 ] || fail "revoking others ended the current session"
put_settings "session_ttl_hours=2"
LEFT=$(get /api/admin/sessions | json "d[0]['expires_at'] - d[0]['last_seen']")
[ "$LEFT" -le 7200 ] || fail "shorter lifetime not applied: $LEFT"

# Card chart: unknown values fall back to latency.
put_settings "card_chart='nope'"
[ "$(get /api/admin/settings | json "d['card_chart']")" = ping ] || fail "card chart not validated"
put_settings "card_chart='cpu'"
[ "$(curl -sf "$BASE/api/public/info" | json "d['card_chart']")" = cpu ] || fail "card chart not served"

# Fully private: guests get a login page with nothing of the site, admins everything.
SHARE=$(post /api/admin/share '{"hours":1}' | json "d['path']") || fail "share link"
curl -s -c "$GUEST" -o /dev/null "$BASE$SHARE"
put_settings "strict_private=True, custom_head='<meta name=smoke-marker>'"
[ "$(get /api/admin/settings | json "d['private_site']")" = True ] || fail "fully private must imply private"
curl -sf "$BASE/" | grep -qE 'Smoke|smoke-marker' && fail "index leaks the site to guests"
[ "$(curl -sf "$BASE/api/public/info" | json "d['site_name']")" = Vespera ] || fail "info leaks the site name"
[ -z "$(curl -sf "$BASE/api/public/info" | json "d['version']")" ] || fail "info leaks the version"
curl -sf -b "$COOKIES" "$BASE/" | grep -q smoke-marker || fail "admin lost the customized index"
[ "$(curl -sf -b "$COOKIES" "$BASE/api/public/info" | json "d['site_name']")" = Smoke ] || fail "admin lost the site name"
status() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
[ "$(status "$BASE/api/public/nodes")" = 401 ] || fail "nodes open to guests"
[ "$(status -H 'connection: upgrade' -H 'upgrade: websocket' -H 'sec-websocket-version: 13' -H 'sec-websocket-key: c21va2Utc21va2Utc21va2U=' "$BASE/api/ws")" = 401 ] || fail "live feed open to guests"
[ "$(status "$BASE/api/status/status")" = 404 ] || fail "status page open to guests"
[ "$(status -b "$COOKIES" "$BASE/api/status/status")" = 200 ] || fail "admin cannot preview the status page"
[ "$(status -b "$GUEST" "$BASE/api/public/nodes")" = 401 ] || fail "share cookie still works"
curl -s -o /dev/null -D - "$BASE$SHARE" | grep -qi '^set-cookie' && fail "share link still sets a cookie"
[ "$(status -b "$COOKIES" -H 'content-type: application/json' -d '{"hours":1}' "$BASE/api/admin/share")" = 400 ] || fail "share link created"
curl -sf "$BASE/api/health" >/dev/null || fail "health check blocked"
[ "$(curl -sf -b "$COOKIES" "$BASE/api/public/nodes" | json "d[0]['online']")" = True ] || fail "agents cut off"
put_settings "strict_private=False"
[ "$(status "$BASE/api/status/status")" = 200 ] || fail "status page not back"
[ "$(status -b "$GUEST" "$BASE/api/public/nodes")" = 200 ] || fail "share cookie not back"
put_settings "private_site=False, custom_head=''"

# Plugins: the example runs once its permissions are approved, behind the right doors;
# scripts that hang or hog memory are refused.
pack() { python3 - "$1" "$2" <<'PY'
import sys, zipfile, os
src, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out, "w") as z:
    for root, _, files in os.walk(src):
        for f in files:
            p = os.path.join(root, f)
            z.write(p, os.path.relpath(p, src))
PY
}
upload() { curl -s -o /dev/null -w '%{http_code}' -b "$COOKIES" -H 'content-type: application/zip' --data-binary "@$1" "$BASE/api/admin/plugins"; }
plugin() { get /api/admin/plugins | json "[p for p in d if p['id']=='$1'][0]$2"; }
pack examples/plugin-hello "$WORK/hello.zip"
[ "$(upload "$WORK/hello.zip")" = 200 ] || fail "plugin upload"
[ "$(plugin hello "['enabled']")" = False ] || fail "a new plugin must start off"
[ "$(status "$BASE/api/plugin/hello/ping")" = 404 ] || fail "a disabled plugin answers"
[ "$(status -b "$COOKIES" -X POST "$BASE/api/admin/plugins/hello/enable")" = 409 ] || fail "enabled without approval"
HASH=$(plugin hello "['approval_hash']")
post /api/admin/plugins/hello/enable "{\"approve\":\"$HASH\"}" >/dev/null || fail "plugin enable"
[ "$(plugin hello "['running']")" = True ] || fail "plugin not running"
[ "$(get /api/plugin/hello/summary | json "d['greeting'], d['nodes']")" = "Hello 1" ] || fail "plugin route"
[ "$(status "$BASE/api/plugin/hello/summary")" = 401 ] || fail "plugin route open to guests"
[ "$(curl -sf "$BASE/api/plugin/hello/ping" | json "d['pong'], d['admin']")" = "True False" ] || fail "public plugin route"
curl -s -D - -o /dev/null "$BASE/api/plugin/hello/ping" | grep -qi '^content-security-policy: sandbox' || fail "plugin answers are not confined"
[ "$(status -b "$COOKIES" "$BASE/api/plugin/hello/nope")" = 404 ] || fail "unknown plugin route"
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' -d '{"greeting":"Hi there"}' "$BASE/api/admin/plugins/hello/config" >/dev/null || fail "plugin config"
[ "$(get /api/plugin/hello/summary | json "d['greeting']")" = "Hi there" ] || fail "plugin config not applied"
get /api/admin/plugins/hello/logs | grep -q 'starting' || fail "plugin logs"
TOKEN_UI=$(post /api/admin/plugins/hello/ui-token '{}' | json "d['token']") || fail "ui token"
curl -sf "$BASE/api/plugin/hello/ui/~$TOKEN_UI/index.html" | grep -q '_sdk.js' || fail "plugin page"
curl -sf "$BASE/api/plugin/hello/ui/~$TOKEN_UI/_sdk.js" | grep -q 'vespera' || fail "plugin sdk"
[ "$(status "$BASE/api/plugin/hello/ui/~wrong/index.html")" = 404 ] || fail "plugin page without a token"
[ "$(status --path-as-is "$BASE/api/plugin/hello/ui/~$TOKEN_UI/../main.js")" = 404 ] || fail "plugin page escapes ui/"
# An upgrade that asks for more is turned off until approved again.
mkdir -p "$WORK/more" && cp -R examples/plugin-hello/. "$WORK/more/"
python3 - "$WORK/more/vespera-plugin.json" <<'PY'
import json, sys
m = json.load(open(sys.argv[1])); m["permissions"].append("notify"); m["version"] = "1.1.0"
json.dump(m, open(sys.argv[1], "w"))
PY
pack "$WORK/more" "$WORK/more.zip"
[ "$(upload "$WORK/more.zip")" = 200 ] || fail "plugin upgrade"
[ "$(plugin hello "['enabled']") $(plugin hello "['needs_approval']")" = "False True" ] || fail "upgrade kept new permissions without approval"
[ "$(get /api/admin/plugins/hello/config | json "d['values']['greeting']")" = "Hi there" ] || fail "upgrade lost the configuration"
# Bad scripts.
bad_plugin() {
  mkdir -p "$WORK/$1" && printf '{"id":"%s","name":"%s","limits":{"timeout_ms":300,"memory_mb":8}}' "$1" "$1" > "$WORK/$1/vespera-plugin.json"
  printf '%s' "$2" > "$WORK/$1/main.js"
  pack "$WORK/$1" "$WORK/$1.zip"
  [ "$(upload "$WORK/$1.zip")" = 200 ] || fail "$1 upload"
  H=$(plugin "$1" "['approval_hash']")
  [ "$(status -b "$COOKIES" -H 'content-type: application/json' -d "{\"approve\":\"$H\"}" "$BASE/api/admin/plugins/$1/enable")" = 400 ] || fail "$1 was enabled"
  [ "$(plugin "$1" "['enabled']")" = False ] && [ -n "$(plugin "$1" "['last_error']")" ] || fail "$1 not turned off with a reason"
  curl -sf -b "$COOKIES" -X DELETE "$BASE/api/admin/plugins/$1" >/dev/null || fail "$1 delete"
}
bad_plugin hang 'for (;;) {}'
bad_plugin hog 'const a = []; for (;;) a.push("x".repeat(100000) + a.length);'
bad_plugin broken 'this is not javascript'
bad_plugin sneaky 'require("vespera").nodes.list().then(() => { throw 1 }); undefinedFunction();'
printf 'not a zip' > "$WORK/junk.zip"
[ "$(upload "$WORK/junk.zip")" = 400 ] || fail "junk accepted as a plugin"
curl -sf -b "$COOKIES" -X DELETE "$BASE/api/admin/plugins/hello" >/dev/null || fail "plugin delete"
[ "$(get /api/admin/plugins | json "sorted(p['id'] for p in d)")" = "['billing-calendar', 'status-image', 'traffic-report']" ] || fail "plugins left behind"
# Traffic reports, installed from the market and configured like any other plugin.
[ "$(plugin traffic-report "['running']")" = True ] || fail "traffic reports are not running"
curl -sf -b "$COOKIES" -X PUT -H 'content-type: application/json' \
  -d '{"reports":[{"id":"r1","name":"All","enabled":true,"daily":true,"weekly":false,"monthly":false,"hour":0,"weekday":"1","channels":[],"nodes":{"all_nodes":true,"node_ids":[]},"template":""}]}' \
  "$BASE/api/admin/plugins/traffic-report/config" >/dev/null || fail "report config"
[ "$(get /api/plugin/traffic-report/reports | json "d[0]['name'], d[0]['kinds']")" = "All ['daily']" ] || fail "report list"
PREVIEW=$(post /api/plugin/traffic-report/send '{"report":"r1","kind":"daily","preview":true}') || fail "report preview"
echo "$PREVIEW" | grep -q '流量日报' || fail "report title"
echo "$PREVIEW" | grep -q 'smoke：' || fail "report lacks the node"
[ "$(echo "$PREVIEW" | json "d['sent']")" = False ] || fail "a preview was sent"
# With no channel there is nowhere to send to, and the plugin says so.
[ "$(status -b "$COOKIES" -H 'content-type: application/json' -d '{"report":"r1","kind":"daily"}' "$BASE/api/plugin/traffic-report/send")" = 400 ] || fail "report sent without a channel"
[ "$(status -b "$COOKIES" -H 'content-type: application/json' -d '{"name":"x","kind":"traffic_report","all_nodes":true,"enabled":true}' "$BASE/api/admin/rules")" = 400 ] || fail "traffic_report is still a rule kind"
curl -sf "$BASE/api/health" >/dev/null || fail "panel died of a plugin"

# Performance page: a summary of the panel's own process.
[ "$(get /api/admin/perf/summary | json "d['hub']['nodes']")" = 1 ] || fail "perf summary"
[ "$(status "$BASE/api/admin/perf/summary")" = 401 ] || fail "perf summary open to guests"

# Visitor info: off by default, then the caller's own address, limited per address.
[ "$(status "$BASE/api/public/visitor")" = 404 ] || fail "visitor info is on by default"
put_settings "visitor_info=True"
[ "$(curl -sf "$BASE/api/public/info" | json "d['visitor_info']")" = True ] || fail "info lacks visitor_info"
[ "$(curl -sf -H 'x-real-ip: 8.8.8.8' "$BASE/api/public/visitor" | json "d['ip']")" = 8.8.8.8 ] || fail "visitor address"
curl -s -D - -o /dev/null "$BASE/api/public/visitor" | grep -qi 'cache-control: private, no-store' || fail "visitor info may be cached"
for _ in $(seq 1 25); do curl -s -o /dev/null -H 'x-real-ip: 9.9.9.9' "$BASE/api/public/visitor"; done
[ "$(status -H 'x-real-ip: 9.9.9.9' "$BASE/api/public/visitor")" = 429 ] || fail "visitor info not rate limited"
put_settings "private_site=True"
[ "$(status -H 'x-real-ip: 1.1.1.1' "$BASE/api/public/visitor")" = 401 ] || fail "visitor info open on a private site"
put_settings "private_site=False, visitor_info=False"

# Admin path: movable, and only pages under it (and signed-in admins) learn where it is.
curl -sf "$BASE/admin" | grep -q 'vespera-admin-base" content="/admin"' || fail "admin page lacks its base"
[ "$(status -b "$COOKIES" -X PUT -H 'content-type: application/json' -d "$(get /api/admin/settings | python3 -c "import json,sys; d=json.load(sys.stdin); d['admin_path']='status'; print(json.dumps(d))")" "$BASE/api/admin/settings")" = 400 ] || fail "admin path may not take a status page's"
put_settings "admin_path='Console-2'"
[ "$(get /api/admin/settings | json "d['admin_path']")" = console-2 ] || fail "admin path not saved"
curl -sf "$BASE/console-2/nodes" | grep -q 'vespera-admin-base" content="/console-2"' || fail "moved admin page lacks its base"
curl -sf "$BASE/admin" | grep -q 'vespera-admin-base" content' && fail "old admin path still answers as admin"
curl -sf "$BASE/" | grep -q 'console-2' && fail "index names the admin path"
curl -sf "$BASE/api/public/info" | grep -q 'console-2' && fail "info names the admin path"
[ "$(get /api/auth/me | json "d['admin_path']")" = /console-2 ] || fail "admin is not told the path"
[ "$(status -b "$COOKIES" -H 'content-type: application/json' -d '{"slug":"console-2","title":"x"}' "$BASE/api/admin/status-pages")" = 400 ] || fail "status page took the admin path"
put_settings "admin_path='admin'"

echo "SMOKE OK ($N live samples, $E ssh events)"
