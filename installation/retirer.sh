#!/usr/bin/env bash
# Retire Binome de cette machine, serveur ou worker. Garde les projets, le coffre
# et sa clé.
#
#   sudo ./retirer.sh [--essai] [--effacer-donnees-et-cle]
#
#   --essai                   montre ce qui serait fait, sans rien changer
#   --effacer-donnees-et-cle  efface aussi /var/lib/binome, /etc/binome et le
#                             compte binome. Rien ne permet d'y revenir.
set -euo pipefail
# shellcheck source=commun.sh
. "$(dirname "${BASH_SOURCE[0]}")/commun.sh"

EFFACER=
while [ $# -gt 0 ]; do
  case $1 in
    --essai) ESSAI=1 ;;
    --effacer-donnees-et-cle) EFFACER=1 ;;
    -h | --aide | --help) aide; exit 0 ;;
    *) echouer "option inconnue : $1 (voir --aide)." ;;
  esac
  shift
done
exiger_root

for service in binome.service binome-worker.service; do
  [ -e "$UNITES/$service" ] || continue
  faire systemctl disable --now "$service"
  faire rm -f "$UNITES/$service"
  faire systemctl daemon-reload
done
faire rm -f "$PROGRAMME"
faire rm -rf "$RESERVE"

if numero=$(id -u "$COMPTE" 2> /dev/null); then
  # Ferme la session permanente, et avec elle les conteneurs qui restent.
  faire loginctl disable-linger "$COMPTE"
  faire systemctl stop "user@$numero.service"
fi

if [ -n "$EFFACER" ]; then
  faire rm -rf --one-file-system "$MAISON" "$CONFIG"
  if [ -n "$numero" ]; then faire userdel "$COMPTE"; fi
  dire "Binome, ses données et sa clé sont effacés."
else
  dire "Binome est retiré. Restent, pour une réinstallation :"
  if [ -e "$INSCRIPTION" ]; then
    dire "  /var/lib/binome            l'inscription de ce worker, et ce qui n'est pas parti au serveur"
    dire "  le compte $COMPTE, à qui ces fichiers appartiennent"
    dire "Retire aussi ce worker dans Binome : Réglages, « Machines »."
    [ -z "$ESSAI" ] || dire "Essai seulement : rien n'a changé."
    exit 0
  fi
  dire "  /var/lib/binome            les projets, les sauvegardes et le coffre"
  dire "  /etc/binome/coffre.cle     la clé du coffre : sans elle, il est illisible"
  dire "  le compte $COMPTE, à qui ces fichiers appartiennent"
fi
[ -z "$ESSAI" ] || dire "Essai seulement : rien n'a changé."
