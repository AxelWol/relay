#!/bin/bash
# Tests the containers as an administrator would use them: set up, look from outside, back up,
# restore. Works on a copy and with volumes of its own, which are removed at the end.
#   deploy/test.sh          KEEP=1 leaves it running (https://localhost:18443) for browser tests
set -euo pipefail
cd "$(dirname "$0")/.."
export COMPOSE_PROJECT_NAME=relay-test
work=${WORK:-$(mktemp -d)}
end() {
  code=$?
  cd "$work/deploy"
  [ $code = 0 ] || docker compose logs --tail 40 || true
  if [ -z "${KEEP:-}" ] || [ $code != 0 ]; then docker compose down -v --timeout 5 >/dev/null 2>&1 || true; rm -rf "$work"; fi
  exit $code
}
git ls-files -z --cached --others --exclude-standard | tar --null -T - -c | tar -x -C "$work"
trap end EXIT
cd "$work/deploy"
sed -e 's/^RELAY_SERVER_NAME=.*/RELAY_SERVER_NAME=localhost/' -e 's/^RELAY_TLS=.*/RELAY_TLS=internal/' -e 's/^RELAY_BIND=.*/RELAY_BIND=127.0.0.1/' \
  -e 's/^RELAY_HTTP_PORT=.*/RELAY_HTTP_PORT=18080/' -e 's/^RELAY_HTTPS_PORT=.*/RELAY_HTTPS_PORT=18443/' -e 's/^RELAY_REGISTRATION=.*/RELAY_REGISTRATION=member/' \
  -e 's/^RELAY_SIGN_UPS_PER_HOUR=.*/RELAY_SIGN_UPS_PER_HOUR=100000/' .env.example > .env
./setup.sh | tee "$work/setup.log"

ok() { echo "ok: $1"; }
fail() { echo "FAILED: $1" >&2; exit 1; }
web() { curl -sS --cacert "$work/ca.crt" --max-time 20 "$@"; }
docker compose exec -T web cat /data/caddy/pki/authorities/local/root.crt > "$work/ca.crt"
grep -q "https://localhost" "$work/setup.log" || fail "invitation for the first administrator"
ok "invitation for the first administrator"
head=$(web -I https://localhost:18443/)
for h in "strict-transport-security: max-age" "content-security-policy: default-src 'none'" "x-content-type-options: nosniff" "cache-control: no-cache"; do
  grep -qi "^$h" <<< "$head" || fail "header $h"
done
! grep -qi "^server:" <<< "$head" || fail "the server names itself"
ok "security headers"
web https://localhost:18443/ | grep -q '<div id="root"' || fail "React client"
web https://localhost:18443/app-rs/ | grep -q "app-rs/assets/relay-" || fail "Rust client"
web https://localhost:18443/.well-known/relay | grep -q '"localhost"' || fail "server"
ok "both clients and the server answer"
! web --tls-max 1.2 https://localhost:18443/ >/dev/null 2>&1 || fail "TLS 1.2 is accepted"
[ "$(curl -sS -o /dev/null -w '%{http_code}' http://localhost:18080/)" = 308 ] || fail "no redirect to HTTPS"
ok "only TLS 1.3, HTTP is redirected"
for s in server web; do
  id=$(docker compose ps -q $s)
  uid=$(docker top "$id" -o pid,uid | awk 'NR==2 {print $2}')
  [ "${uid:-0}" != 0 ] || fail "$s runs as root"
  [ "$(docker inspect -f '{{.HostConfig.ReadonlyRootfs}} {{.HostConfig.CapDrop}} {{.HostConfig.SecurityOpt}}' "$id")" = "true [ALL] [no-new-privileges:true]" ] || fail "$s is not hardened"
done
[ -z "$(docker compose port db 5432 2>/dev/null | grep -v ':0$' || true)" ] || fail "the database can be reached from outside"
docker compose exec -T db sh -c 'PGPASSWORD=$(cat /run/secrets/relay_db_password) psql -h db -U relay -Atc "select rolsuper from pg_roles where rolname=current_user" relay' | grep -qx f || fail "the server is a superuser of the database"
ok "no root, read-only, database not reachable, no superuser"
! docker compose exec -T server relay-admin doctor | grep -v -i imprint | grep '!!' | grep -v 'Administrators\|Backup' || fail "doctor"
docker compose exec -T server relay-admin plugin install /plugins/poll.wasm >/dev/null || fail "plugin"
docker compose exec -T server relay-admin team create Backup >/dev/null || fail "team"
file=$(./backup.sh "$work/backups" 2>/dev/null)
! grep -qi "master" "$file.env" || fail "the settings hold the master key"
! grep -qaF "$(cat secrets/relay_master_key)" "$file" || fail "the backup holds the master key"
head -c 100000 "$file" > "$work/half"
! ./restore.sh "$work/half" --yes >/dev/null 2>&1 || fail "a damaged backup was accepted"
docker compose exec -T server relay-admin team list | grep -q Backup || fail "a damaged backup changed something"
docker compose down -v --timeout 5 >/dev/null 2>&1
./restore.sh "$file" --yes >/dev/null 2>&1 || fail "restore"
docker compose exec -T server relay-admin team list | grep -q Backup || fail "the team is missing after restoring"
docker compose exec -T server relay-admin plugin list | grep -qi poll || fail "the plugin is missing after restoring"
ok "backup and restore into empty volumes"
echo "All container tests passed."
