#!/bin/bash
# Brings back a backup. Everything that is stored now is replaced.
#   ./restore.sh backups/relay-….tar.gz
set -euo pipefail
cd "$(dirname "$0")"
umask 077
from=${1:?which backup?}
[ -s secrets/relay_master_key ] || { echo "First put the master key back into secrets/relay_master_key." >&2; exit 1; }
if [ "${2:-}" != --yes ]; then
  read -rp "Replace everything that is stored now with $from? Type yes: " a
  [ "$a" = yes ] || exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -C "$work" -xzf "$from"
docker compose stop web server
docker compose up -d --wait db
pg() { docker compose exec -T db sh -c "export PGPASSWORD=\$(cat /run/secrets/postgres_password); $1"; }
pg 'dropdb -U postgres --if-exists --force relay && createdb -U postgres -O relay -T template0 relay'
pg 'pg_restore -U postgres -d relay --exit-on-error' < "$work/relay.dump"
docker compose run --rm -T --no-deps --user root --entrypoint sh -v "${COMPOSE_PROJECT_NAME:-relay}_files":/files db -c 'find /files -mindepth 1 -delete && tar -C /files -xpf -' < "$work/files.tar"
docker compose up -d --wait
docker compose exec -T server relay-admin doctor
