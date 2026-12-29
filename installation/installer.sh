#!/usr/bin/env bash
# Installe Binome sur un serveur Linux, ou le met à jour.
#
# « sudo binome serveur » lance ce script, porté par le programme, avec les mêmes
# options et lui-même pour --binaire. Une machine neuve : installation/setup.sh.
#
#   sudo ./installer.sh --binaire <chemin> [--paquets] [--essai]
#   sudo ./installer.sh --binaire <chemin> [--paquets] [--essai] --worker [<invitation> [options]]
#   sudo ./installer.sh --associer [--mode tailscale|certificat] [--nom <nom>]
#   sudo ./installer.sh --adresse
#
#   --binaire <chemin>  le programme binome à installer (docs/installation-serveur.md
#                       dit comment le construire). Plus récent que celui en
#                       place : c'est une mise à jour, et l'ancien revient si le
#                       nouveau ne démarre pas.
#   --paquets           installe d'abord ce qui manque (Podman…), avec les paquets
#                       de la distribution
#   --essai             montre ce qui serait fait, sans rien changer
#   --worker            fait de cette machine un worker : elle lance des conteneurs
#                       pour un serveur Binome (docs/workers.md). Ce qui suit va
#                       à « binome connecter » ; sans rien, met seulement à jour
#   --associer          donne l'accès à ton téléphone ou à ton ordinateur : ouvre
#                       l'accès s'il est fermé, puis montre un QR et un code.
#                       Ce qui suit va à « binome associer »
#   --adresse           affiche l'adresse de Binome sur cette machine, avec son
#                       jeton : le secours, par un tunnel SSH
#
# Se relance sans dégât : ce qui est déjà en place n'est pas refait, la clé du
# coffre et les réglages de /etc/binome ne sont jamais remplacés.
set -euo pipefail
ICI=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=commun.sh
. "$ICI/commun.sh"

BINAIRE=
PAQUETS=
ADRESSE=
ASSOCIER=
WORKER=
while [ $# -gt 0 ]; do
  case $1 in
    --binaire)
      [ $# -gt 1 ] || echouer "--binaire attend un chemin."
      BINAIRE=$(readlink -m -- "$2")
      shift
      ;;
    --essai) ESSAI=1 ;;
    --paquets) PAQUETS=1 ;;
    --adresse) ADRESSE=1 ;;
    --associer)
      ASSOCIER=1
      shift
      break
      ;;
    --worker)
      WORKER=1
      shift
      break
      ;;
    -h | --aide | --help) aide; exit 0 ;;
    *) echouer "option inconnue : $1 (voir --aide)." ;;
  esac
  shift
done
exiger_root
SERVICE=binome.service
AUTRE=binome-worker.service
if [ -n "$WORKER" ]; then
  SERVICE=binome-worker.service
  AUTRE=binome.service
fi
UNITE=$UNITES/$SERVICE
JOURNAL="sudo journalctl -u ${SERVICE%.service} -n 50"
CLE=$CONFIG/coffre.cle
REGLAGES=$CONFIG/moteur.env

reglage() { sed -n "s/^$1=//p" "$REGLAGES" 2> /dev/null | tail -n 1; }
port() {
  local p
  p=$(reglage BINOME_PORT)
  echo "${p:-7070}"
}

if [ -n "$ADRESSE$ASSOCIER" ]; then
  [ -r "$REGLAGES" ] || echouer "Binome n'est pas installé, ou /etc/binome/moteur.env n'est pas lisible (relance avec sudo)."
fi
if [ -n "$ASSOCIER" ]; then
  # Par l'environnement : une ligne de commande se lit de toute la machine.
  BINOME_PORT=$(port)
  BINOME_TOKEN=$(reglage BINOME_TOKEN)
  export BINOME_PORT BINOME_TOKEN
  cd /
  exec runuser -u "$COMPTE" -- "$PROGRAMME" associer "$@"
fi
if [ -n "$ADRESSE" ]; then
  dire "http://127.0.0.1:$(port)/#token=$(reglage BINOME_TOKEN)"
  exit 0
fi

[ -n "$BINAIRE" ] || echouer "donne le programme à installer : --binaire <chemin>. Pour le construire, voir docs/installation-serveur.md."
[ -f "$BINAIRE" ] || echouer "le programme $BINAIRE n'existe pas."
[ ! -e "$UNITES/$AUTRE" ] ||
  echouer "cette machine est déjà $([ -n "$WORKER" ] && echo "un serveur Binome, qui lance ses conteneurs lui-même" || echo "un worker : retire-le d'abord, avec retirer.sh")."
if [ -n "$WORKER" ] && [ $# = 0 ] && [ ! -e "$INSCRIPTION" ]; then
  echouer "ce worker n'a pas encore de serveur. Demande sa commande dans Binome : Réglages, « Machines », « Ajouter un worker »."
fi
# Le compte de service n'entre pas forcément dans le dossier de départ.
cd /

# --- La machine ---------------------------------------------------------------

if [ -n "$PAQUETS" ]; then
  dire "Paquets"
  "$BASH" "$ICI/dependances.sh" ${ESSAI:+--essai} ${WORKER:+--pc} || exit 1
fi
dire "Vérification de la machine"
if ! "$BASH" "$ICI/verifier.sh" --machine ${WORKER:+--worker}; then
  # Un essai n'a pas installé les paquets annoncés.
  if [ -z "$PAQUETS" ] || [ -z "$ESSAI" ]; then echouer "règle les points bloquants ci-dessus, puis relance."; fi
fi

# --- Le compte ----------------------------------------------------------------

dire "Compte $COMPTE"
if id -u "$COMPTE" > /dev/null 2>&1; then
  dire "  déjà là"
else
  faire useradd --system --user-group --home-dir /var/lib/binome --no-create-home \
    --shell "$(command -v nologin || echo /usr/sbin/nologin)" --comment "Binome" "$COMPTE"
fi

# Des identifiants pour ses conteneurs, après tous ceux déjà donnés. Un compte
# système n'en reçoit pas de useradd.
subuids() { grep -q "^$COMPTE:" "$RACINE/etc/$1" 2> /dev/null; }
if ! subuids subuid || ! subuids subgid; then
  debut=$(cat "$RACINE/etc/subuid" "$RACINE/etc/subgid" 2> /dev/null |
    awk -F: 'BEGIN { m = 100000 } $2 + $3 > m { m = $2 + $3 } END { printf "%d", m }')
  plage=$debut-$((debut + 65535))
  subuids subuid || faire usermod --add-subuids "$plage" "$COMPTE"
  subuids subgid || faire usermod --add-subgids "$plage" "$COMPTE"
fi
[ -e "$RACINE/var/lib/systemd/linger/$COMPTE" ] || faire loginctl enable-linger "$COMPTE"

# --- Les dossiers, la clé, les réglages ---------------------------------------

dire "Dossiers et réglages"
if [ ! -d "$MAISON" ]; then
  faire mkdir -m 700 "$MAISON"
  faire chown "$COMPTE:$COMPTE" "$MAISON"
fi

if [ -z "$WORKER" ]; then
  # Ce dossier est au compte, qui peut y poser un lien : root n'y écrit rien et
  # n'y change aucun droit, c'est le compte qui le fait.
  for d in projets coffre; do
    [ -d "$MAISON/$d" ] || faire runuser -u "$COMPTE" -- mkdir -p -m 700 "$MAISON/$d"
  done
  [ -d "$CONFIG" ] || faire mkdir -m 700 "$CONFIG"

  hasard() { head -c 32 /dev/urandom | od -An -v -tx1 | tr -d ' \n'; }

  # Écrit l'entrée dans un fichier neuf, lisible de root seul, d'un seul coup et
  # sans jamais remplacer : ln échoue si le fichier existe.
  deposer() {
    local neuf
    neuf=$(mktemp "$1.XXXXXX")
    cat > "$neuf"
    ln "$neuf" "$1"
    rm -f "$neuf"
  }

  if [ -e "$CLE" ]; then
    grep -qxE '[0-9a-f]{64}' "$CLE" ||
      echouer "/etc/binome/coffre.cle n'est pas une clé (64 caractères hexadécimaux). Remets-la depuis ta sauvegarde ; rien ne l'a remplacée."
    dire "  clé du coffre déjà là"
  elif [ -e "$MAISON/coffre/secrets.json" ]; then
    echouer "il y a un coffre (/var/lib/binome/coffre/secrets.json) mais plus sa clé. Remets /etc/binome/coffre.cle depuis ta sauvegarde. Si elle est perdue, déplace ce coffre, puis relance : les secrets seront à redonner."
  elif [ -n "$ESSAI" ]; then
    dire "  ferait : créer la clé du coffre, /etc/binome/coffre.cle"
  else
    { hasard; echo; } | deposer "$CLE"
    dire "  clé du coffre créée : sauvegarde /etc/binome/coffre.cle, ailleurs que les données"
  fi

  if [ -e "$REGLAGES" ]; then
    dire "  réglages déjà là"
  elif [ -n "$ESSAI" ]; then
    dire "  ferait : créer /etc/binome/moteur.env, avec le port et un jeton neuf"
  else
    deposer "$REGLAGES" << FIN
# Lu par systemd au démarrage de Binome. Après un changement :
#   sudo systemctl restart binome
BINOME_PORT=7070
# Qui a ce jeton commande Binome. Pour en changer, efface ce fichier et relance
# installer.sh.
BINOME_TOKEN=$(hasard)
FIN
  fi
fi

if [ -z "$ESSAI" ]; then
  # La session du compte vient de naître : son bus peut prendre un instant.
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    [ ! -e "$RACINE/run/user/$(id -u "$COMPTE")/bus" ] || break
    sleep 1
  done
  dire "Vérification du compte"
  "$BASH" "$ICI/verifier.sh" ${WORKER:+--worker} || echouer "règle les points bloquants ci-dessus, puis relance. Binome n'a pas été démarré."
fi

# --- Le programme et le service -----------------------------------------------

dire "Programme et service"
if [ -n "$ESSAI" ]; then
  dire "  ferait : installer $BINAIRE dans /usr/local/bin/binome, l'ancien gardé dans /usr/local/lib/binome"
  dire "  ferait : écrire /etc/systemd/system/$SERVICE"
  [ $# = 0 ] || dire "  ferait : inscrire ce worker auprès de son serveur"
  faire systemctl daemon-reload
  faire systemctl enable "$SERVICE"
  faire systemctl restart "$SERVICE"
  dire "Essai seulement : rien n'a changé."
  exit 0
fi

mkdir -p "$RESERVE"
chmod 755 "$RESERVE"
NEUF=$PROGRAMME.nouveau
NEUVE=$UNITE.nouveau
trap 'rm -f "$NEUF" "$NEUVE"' EXIT
install -m 755 "$BINAIRE" "$NEUF"
sed "s/@UID@/$(id -u "$COMPTE")/g" "$ICI/$SERVICE" > "$NEUVE"
chmod 644 "$NEUVE"

# Un programme construit pour une autre machine s'arrête ici, avant de toucher
# à celui qui tourne.
version=$(runuser -u "$COMPTE" -- "$NEUF" --version 2>&1) ||
  echouer "ce programme ne tourne pas ici : $version
Construis-le sur cette machine, ou sur une distribution qui n'est pas plus récente."

# L'inscription d'un worker, avec le programme neuf. Ratée, elle ne change rien :
# celle d'avant sert encore.
if [ -n "$WORKER" ] && [ $# -gt 0 ]; then
  dire "Inscription auprès du serveur"
  tournait=
  ! systemctl is-active --quiet "$SERVICE" || tournait=1
  [ -z "$tournait" ] || systemctl stop "$SERVICE"
  numero=$(id -u "$COMPTE")
  if ! runuser -u "$COMPTE" -- env HOME=/var/lib/binome XDG_RUNTIME_DIR="/run/user/$numero" \
    DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$numero/bus" "$NEUF" connecter "$@" --worker; then
    [ -z "$tournait" ] || systemctl start "$SERVICE"
    echouer "ce worker n'est pas inscrit, pour la raison ci-dessus. Corrige, puis relance avec une commande neuve : Réglages, « Machines », « Ajouter un worker »."
  fi
fi

# Il tourne, répond, et tourne encore un peu après sans avoir redémarré.
repond() {
  local pid
  for _ in {1..60}; do
    sleep 1
    ! systemctl is-failed --quiet "$SERVICE" || return 1
    systemctl is-active --quiet "$SERVICE" || continue
    pid=$(systemctl show -p MainPID --value "$SERVICE")
    [ -n "$WORKER" ] || curl -fsS --noproxy 127.0.0.1 --max-time 5 -o /dev/null "http://127.0.0.1:$(port)/" 2> /dev/null || continue
    sleep 3
    systemctl is-active --quiet "$SERVICE" && [ "$pid" = "$(systemctl show -p MainPID --value "$SERVICE")" ] && return 0
  done
  return 1
}
demarrer() {
  systemctl daemon-reload
  systemctl reset-failed "$SERVICE" 2> /dev/null || true
  systemctl restart "$SERVICE" && repond
}

if cmp -s "$NEUF" "$PROGRAMME" && cmp -s "$NEUVE" "$UNITE"; then
  if systemctl is-active --quiet "$SERVICE"; then
    dire "  déjà à jour, et Binome tourne"
    exit 0
  fi
  RETOUR=
elif [ -e "$PROGRAMME" ] && [ -e "$UNITE" ]; then
  cp -p "$PROGRAMME" "$RESERVE/binome.precedent"
  cp -p "$UNITE" "$RESERVE/binome.service.precedent"
  RETOUR=1
else
  RETOUR=
fi
mv -f "$NEUF" "$PROGRAMME"
mv -f "$NEUVE" "$UNITE"
systemctl enable --quiet "$SERVICE"

if demarrer; then
  if [ -n "$WORKER" ]; then
    dire "Ce worker tourne ($version), et se relance seul. Il se voit dans Binome : Réglages, « Machines »."
    exit 0
  fi
  dire "Binome tourne ($version), sur cette machine seulement. Pour y entrer depuis ton téléphone ou ton ordinateur :"
  dire "  sudo binome serveur --associer"
  dire "Le reste est dans docs/installation-serveur.md."
  exit 0
fi

if [ -n "$RETOUR" ]; then
  cp -p "$RESERVE/binome.precedent" "$NEUF"
  mv -f "$NEUF" "$PROGRAMME"
  cp -p "$RESERVE/binome.service.precedent" "$NEUVE"
  mv -f "$NEUVE" "$UNITE"
  if demarrer; then
    echouer "la nouvelle version ne démarre pas : l'ancien binaire est revenu, et Binome tourne. Pour comprendre : $JOURNAL"
  fi
  echouer "la nouvelle version ne démarre pas, et l'ancien binaire, remis en place, non plus. Pour comprendre : $JOURNAL"
fi
systemctl disable --now "$SERVICE"
[ -z "$WORKER" ] || echouer "ce worker ne démarre pas ; le service est arrêté. Pour comprendre : $JOURNAL"
echouer "Binome ne démarre pas ; le service est arrêté. Pour comprendre : $JOURNAL (un port déjà pris se change dans /etc/binome/moteur.env). Relance ensuite l'installation."
