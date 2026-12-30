#!/bin/bash
# Writes database and attachments into one encrypted file, and checks it by reading it again.
#   ./backup.sh [folder] [how many to keep]        default: ./backups, keep all
# Daily with cron:  15 3 * * * /opt/relay/deploy/backup.sh /mnt/backup 30
set -euo pipefail
cd "$(dirname "$0")"
umask 077
to=${1:-backups} keep=${2:-0}
mkdir -p "$to"
name=$(sed -n 's/^RELAY_SERVER_NAME=//p' .env | tr -d '"')
out="$to/relay-$name-$(date -u +%Y%m%dT%H%M%SZ).relaybackup"
trap 'rm -f "$out.part"' EXIT
docker compose exec -T server relay-admin backup create - > "$out.part"
docker compose exec -T server relay-admin backup verify - < "$out.part" >&2
mv "$out.part" "$out"
# The settings, for setting up a new machine. They hold no passwords.
grep '^RELAY_' .env > "$out.env"
if [ "$keep" -gt 0 ]; then
  find "$to" -maxdepth 1 -name "relay-$name-*Z.relaybackup" | sort -r | tail -n +$((keep + 1)) | while read -r old; do rm -f "$old" "$old.env"; done
fi
echo "$out"
echo "The master key is not in it. Keep secrets/relay_master_key somewhere else." >&2
