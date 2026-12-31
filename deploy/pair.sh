#!/bin/bash
# Two connected Relay servers on one computer, each with its own database and its own Caddy, and a
# mail server for tests. For trying out federation and for load tests, never for real use.
#   deploy/pair.sh up              builds and starts everything; again after changes in the code
#   deploy/pair.sh fill            1000 accounts and 100 channels on each server
#   deploy/pair.sh load [STEP …]   load test, see crates/relay-client/examples/load.rs
#   deploy/pair.sh admin north …   relay-admin on one of the servers
#   deploy/pair.sh compose south … docker compose for one of the servers
#   deploy/pair.sh stop            stops; "start" continues with the same data
#   deploy/pair.sh start           starts without building, for example after a restart of the computer
#   deploy/pair.sh remove          deletes the containers and everything they stored
# Apps on this computer connect to localhost:18081 (north) and localhost:18082 (south), and
# browsers open http://localhost:18081 and http://127.0.0.1:18082. Not localhost for both: browsers
# share cookies between ports, so signing in to one would sign you out of the other.
# E-mails: http://localhost:18025
set -euo pipefail
cd "$(dirname "$0")/.."
export PAIR_DIR=${PAIR_DIR:-$HOME/relay-pair}
root=$PWD

compose() { # north|south, then arguments for docker compose
  export PAIR=$1; shift
  (cd "$PAIR_DIR/$PAIR/deploy" && COMPOSE_PROJECT_NAME=relay-$PAIR COMPOSE_FILE=compose.yaml:pair/compose.yaml docker compose "$@")
}
admin() { local s=$1; shift; compose "$s" exec -T server relay-admin "$@"; }
mail() { docker compose -f deploy/pair/mail.yaml "$@"; }

certificates() {
  mkdir -p "$PAIR_DIR/tls"; cd "$PAIR_DIR/tls"
  [ -s ca.crt ] || openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -noenc -days 90 -subj "/CN=Relay test, not for real use" \
    -addext basicConstraints=critical,CA:TRUE,pathlen:0 -addext keyUsage=critical,keyCertSign -keyout ../ca.key -out ca.crt 2>/dev/null
  for n in north south mail; do
    [ -s $n.crt ] || openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -noenc -days 90 -subj "/CN=$n.relay.test" -CA ca.crt -CAkey ../ca.key \
      -addext "subjectAltName=DNS:$n.relay.test" -addext basicConstraints=critical,CA:FALSE -addext extendedKeyUsage=serverAuth -keyout $n.key -out $n.crt 2>/dev/null
  done
  # Closed for others by the folder above; readable for the users inside the containers.
  chmod 600 ../ca.key; chmod 755 .; chmod 444 ./*
  cd "$root"
}
copy() { # the same state of the code for both, so that the second one builds nothing again
  git ls-files -z --cached --others --exclude-standard | tar --null -T - -c > "$PAIR_DIR/code.tar"
  for n in north south; do mkdir -p "$PAIR_DIR/$n/deploy/secrets"; tar -x -C "$PAIR_DIR/$n" -f "$PAIR_DIR/code.tar"; done
  rm "$PAIR_DIR/code.tar"
}
server() { # name, port for http, port for https
  local d=$PAIR_DIR/$1
  [ -f "$d/deploy/.env" ] || sed -e "s/^RELAY_SERVER_NAME=.*/RELAY_SERVER_NAME=$1.relay.test/" -e "s/^RELAY_DISPLAY_NAME=.*/RELAY_DISPLAY_NAME=\"Relay ${1^}\"/" \
    -e "s|^RELAY_TLS=.*|RELAY_TLS=\"/tls/$1.crt /tls/$1.key\"|" -e "s/^RELAY_MAIL_FROM=.*/RELAY_MAIL_FROM=\"Relay ${1^} <relay@$1.relay.test>\"/" \
    -e 's/^RELAY_BIND=.*/RELAY_BIND=127.0.0.1/' -e "s/^RELAY_HTTP_PORT=.*/RELAY_HTTP_PORT=$2/" -e "s/^RELAY_HTTPS_PORT=.*/RELAY_HTTPS_PORT=$3/" \
    -e 's/^RELAY_REGISTRATION=.*/RELAY_REGISTRATION=member/' -e 's/^RELAY_SIGN_UPS_PER_HOUR=.*/RELAY_SIGN_UPS_PER_HOUR=1000000/' "$d/deploy/.env.example" > "$d/deploy/.env"
  [ -s "$d/deploy/secrets/relay_smtp_url" ] || printf 'smtp://mail.relay.test:1025' > "$d/deploy/secrets/relay_smtp_url"
  (export PAIR=$1 COMPOSE_PROJECT_NAME=relay-$1 COMPOSE_FILE=compose.yaml:pair/compose.yaml; "$d/deploy/setup.sh")
}
connect() { # this server gets to know the other one
  local f; f=$(admin "$2" --json peer identity | grep -o '"fingerprint": *"[^"]*"' | cut -d'"' -f4)
  admin "$1" peer add "https://$2.relay.test:8443" --fingerprint "$f"
}
awake() { # Windows ends WSL, and the containers with it, seconds after its last program has ended
  [ -z "${WSL_DISTRO_NAME:-}" ] || pgrep -f "^relay-pair-awake" >/dev/null || setsid -f bash -c 'exec -a relay-pair-awake sleep infinity' >/dev/null 2>&1 </dev/null
}
load() {
  mkdir -p "$PAIR_DIR/load"
  docker run --rm --init --name relay-load --network relay-pair --read-only --cap-drop ALL --security-opt no-new-privileges --ulimit nofile=65536 --user "$(id -u):$(id -g)" \
    -e SSL_CERT_FILE=/tls/ca.crt -v "$PAIR_DIR/tls/ca.crt:/tls/ca.crt:ro" -v "$PAIR_DIR/load:/data" relay-load "$@"
}

what=${1:-}; shift || true
case $what in
  up)
    mkdir -p "$PAIR_DIR"; chmod 700 "$PAIR_DIR"
    certificates
    docker network inspect relay-pair >/dev/null 2>&1 || docker network create relay-pair >/dev/null
    mail up -d --wait
    copy
    server north 18081 18441
    server south 18082 18442
    connect north south; connect south north
    docker build -q -f "$PAIR_DIR/north/deploy/Dockerfile" --target load -t relay-load "$PAIR_DIR/north"
    awake ;;
  start) awake; mail up -d --wait; for s in north south; do compose $s up -d --wait; done ;;
  fill)
    load fill /data https://north.relay.test:8443 https://south.relay.test:8443
    # The first person on each server looks after it.
    for s in north south; do admin $s user role "$(cat "$PAIR_DIR/load/admin-$s")" admin; done ;;
  load) load run /data "$@" ;;
  admin) admin "$@" ;;
  compose) compose "$@" ;;
  stop) for s in north south; do compose $s stop; done; mail stop; pkill -f "^relay-pair-awake" || true ;;
  remove)
    for s in north south; do [ ! -d "$PAIR_DIR/$s/deploy" ] || compose $s down -v; done
    mail down -v; docker network rm relay-pair; rm -rf "$PAIR_DIR"; pkill -f "^relay-pair-awake" || true ;;
  *) sed -n '2,17s/^# \{0,1\}//p' "$0"; exit 1 ;;
esac
