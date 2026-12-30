#!/bin/bash
# Brings back a backup. Everything that is stored now is replaced.
#   ./restore.sh backups/relay-….relaybackup
set -euo pipefail
cd "$(dirname "$0")"
umask 077
from=${1:?which backup?}
[ -s secrets/relay_master_key ] || { echo "First put the master key back into secrets/relay_master_key." >&2; exit 1; }
admin() { docker compose run --rm -T --entrypoint /usr/local/bin/relay-admin server "$@"; }
# Read it completely before anything is thrown away.
admin backup verify - < "$from"
if [ "${2:-}" != --yes ]; then
  read -rp "Replace everything that is stored now with $from? Type yes: " a
  [ "$a" = yes ] || exit 1
fi
docker compose stop web server
admin backup restore - --replace --yes < "$from"
docker compose up -d --wait
docker compose exec -T server relay-admin doctor
