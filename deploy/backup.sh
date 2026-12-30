#!/bin/bash
# Writes database and files into one archive. Messages of protected channels stay encrypted in it.
#   ./backup.sh [folder]        default: ./backups
# Daily with cron:  15 3 * * * /opt/relay/deploy/backup.sh /mnt/backup
set -euo pipefail
cd "$(dirname "$0")"
umask 077
to=${1:-backups}
mkdir -p "$to"
work=$(mktemp -d "$to/.work.XXXXXX")
trap 'rm -rf "$work"' EXIT
# The database first: a file without a message is harmless, a message without its file is not.
docker compose exec -T db sh -c 'PGPASSWORD=$(cat /run/secrets/postgres_password) pg_dump -U postgres -Fc relay' > "$work/relay.dump"
docker compose run --rm -T --no-deps --user root --entrypoint tar -v "${COMPOSE_PROJECT_NAME:-relay}_files":/files:ro db -C /files -cf - . > "$work/files.tar"
grep '^RELAY_' .env > "$work/settings.env"
out="$to/relay-$(date -u +%Y%m%dT%H%M%SZ).tar.gz"
tar -C "$work" -czf "$out" relay.dump files.tar settings.env
echo "$out"
echo "The master key is not in it. Keep secrets/relay_master_key somewhere else." >&2
