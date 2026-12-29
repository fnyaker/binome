#!/bin/bash
# « binome », dans le conteneur du serveur : le vrai programme, sous le compte
# binome, avec le jeton et le port du moteur (docs/compose.md).
#
#   docker compose exec binome binome associer
#   docker compose exec binome binome adresse             avec son jeton : le secours
#   docker compose exec binome binome --compte podman ps  une commande de ce compte
set -euo pipefail

export HOME=/var/lib/binome USER=binome SHELL=/bin/bash XDG_RUNTIME_DIR=/run/user/990
cd "$HOME"
compte=()
if [ "$(id -u)" = 0 ]; then
  BINOME_TOKEN=$(cat /etc/binome/jeton 2> /dev/null || true)
  export BINOME_TOKEN
  compte=(setpriv --reuid binome --regid binome --init-groups --inh-caps=-all)
fi
case ${1:-} in
  --compte)
    shift
    unset BINOME_TOKEN
    exec "${compte[@]}" "$@"
    ;;
  adresse) echo "http://127.0.0.1:$BINOME_PORT/#token=$BINOME_TOKEN" ;;
  *) exec "${compte[@]}" /usr/local/lib/binome/binome "$@" ;;
esac
