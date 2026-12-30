#!/bin/bash
# Sets up Relay on Ubuntu. Safe to run again: existing settings and keys are kept.
#   ./setup.sh                          asks for what it needs
#   ./setup.sh chat.example.org "Name"  asks nothing
set -euo pipefail
cd "$(dirname "$0")"
umask 077

say() { printf '\n%s\n' "$*"; }
command -v docker >/dev/null || { say "Docker is missing. On Ubuntu: sudo apt install docker.io docker-compose-v2 docker-buildx"; exit 1; }
docker compose version >/dev/null 2>&1 || { say "Docker Compose is missing. On Ubuntu: sudo apt install docker-compose-v2"; exit 1; }
docker info >/dev/null 2>&1 || { say "This user may not use Docker. Try: sudo ./setup.sh"; exit 1; }

if [ ! -f .env ]; then
  name=${1:-} title=${2:-}
  if [ -z "$name" ]; then
    read -rp "Address of the server, for example chat.example.org: " name
    read -rp "Name people see, for example Example Ltd: " title
  fi
  [[ $name =~ ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$ ]] || { say "'$name' is not a host name (small letters, digits, dots)."; exit 1; }
  title=${title//[\"\$\`\\]/}
  sed -e "s|^RELAY_SERVER_NAME=.*|RELAY_SERVER_NAME=$name|" -e "s|^RELAY_DISPLAY_NAME=.*|RELAY_DISPLAY_NAME=\"${title//[|&]/}\"|" .env.example > .env
fi

mkdir -p secrets plugins
new() { [ -s "secrets/$1" ] || { printf %s "$2" > "secrets/$1"; }; }
random() { head -c 32 /dev/urandom | base64 -w0 | tr '+/' '-_' | tr -d '='; }
new postgres_password "$(random)"
new relay_db_password "$(random)"
new relay_database_url "postgres://relay:$(cat secrets/relay_db_password)@db:5432/relay"
new relay_master_key "$(head -c 32 /dev/urandom | base64 -w0)"
[ -f secrets/relay_smtp_url ] || : > secrets/relay_smtp_url
# Before version 2, this setting was called differently.
if ! grep -q '^RELAY_REGISTRATION=' .env; then
  if grep -Eq '^RELAY_OPEN_REGISTRATION="?(true|1|yes)' .env; then r=newcomer; else r=invite; fi
  printf '\nRELAY_REGISTRATION=%s\n' "$r" >> .env
fi
# The folder is closed to others; the files must be readable for the users inside the containers.
chmod 700 secrets; chmod 444 secrets/*; chmod 755 plugins init-db.sh

say "Building and starting. The first time this takes a while."
docker compose up -d --build --wait
docker compose exec -T server relay-admin doctor
users=$(docker compose exec -T server relay-admin --json user list)
if ! grep -Eq '"role": *"admin"' <<< "$users"; then
  say "Open this link to create the first administrator:"
  docker compose exec -T server relay-admin invite --role admin
fi
say "Keep a copy of deploy/secrets/relay_master_key in a safe place, away from the backups.
Without it a backup is useless; together with a backup it opens everything that is not end-to-end encrypted."
