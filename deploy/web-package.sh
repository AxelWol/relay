#!/bin/bash
# The files of both web clients, built so that everybody gets the same ones from the same sources.
# That way you can check that a server hands out the published program and nothing else.
#   deploy/web-package.sh build [folder]                       build them and list their checksums
#   deploy/web-package.sh compare https://chat.example.org LIST    compare a server with such a list
set -euo pipefail
case "${1:-}" in
  build)
    cd "$(dirname "$0")/.."
    out=${2:-web-package}
    [ ! -e "$out" ] || { echo "$out exists already" >&2; exit 1; }
    docker build -f deploy/Dockerfile --target web-files --output "type=local,dest=$out/files" .
    (cd "$out/files" && find . -type f | sed 's|^\./||' | LC_ALL=C sort | tr '\n' '\0' | xargs -0 sha256sum) > "$out/SHA256SUMS-web"
    # The same archive every time: no dates, no owner, one order.
    tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX -C "$out/files" -cf - . | gzip -n > "$out/relay-web.tar.gz"
    sha256sum "$out/SHA256SUMS-web"
    ;;
  compare)
    server=${2%/}; list=$3; bad=0; n=0
    while read -r sum file; do
      # The page itself is what you get for the address without a file.
      got=$(curl -fsS --max-time 60 "$server/${file%index.html}" | sha256sum | cut -d' ' -f1) || got=missing
      if [ "$got" != "$sum" ]; then echo "different: $file"; bad=$((bad + 1)); fi
      n=$((n + 1))
    done < "$list"
    if [ $n = 0 ] || [ $bad != 0 ]; then echo "$bad of $n files are different" >&2; exit 1; fi
    echo "all $n files are the same"
    ;;
  *) sed -n '2,5s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
