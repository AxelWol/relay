#!/bin/bash
# Runs once, when the database is empty: Relay gets a user of its own that is no superuser.
set -euo pipefail
PGPASSWORD=$(cat "/run/secrets/postgres_password") psql -v ON_ERROR_STOP=1 -U postgres -v pw="$(cat /run/secrets/relay_db_password)" <<'S'
CREATE ROLE relay LOGIN PASSWORD :'pw';
CREATE DATABASE relay OWNER relay ENCODING 'UTF8' TEMPLATE template0;
REVOKE ALL ON DATABASE relay FROM PUBLIC;
S
