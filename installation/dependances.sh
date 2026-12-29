#!/usr/bin/env bash
# Installe ce dont Binome a besoin, avec les paquets de la distribution. Ce qui
# est déjà là n'est pas touché.
#
#   sudo ./dependances.sh [--pc]
#   ./dependances.sh --essai [--pc]    montre les commandes, sans rien changer
#
#   --pc  pour un PC relié ou un worker : seulement de quoi lancer des conteneurs
#
# Debian, Ubuntu, Fedora, Arch, openSUSE et ce qui en descend.
set -euo pipefail

ESSAI=
SERVEUR=1
for option in "$@"; do
  case $option in
    --essai) ESSAI=1 ;;
    --pc) SERVEUR= ;;
    -h | --aide | --help) awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "$0"; exit 0 ;;
    *) echo "Erreur : option inconnue : $option (voir --aide)." >&2; exit 1 ;;
  esac
done
RACINE=${BINOME_RACINE:-}

a() { command -v "$1" > /dev/null 2>&1; }
echouer() { printf 'Erreur : %s\n' "$*" >&2; exit 1; }
faire() {
  if [ -n "$ESSAI" ]; then
    echo "  sudo $*"
  else
    "$@" || echouer "« $* » a échoué, pour la raison ci-dessus.${AIDE:+ $AIDE}"
  fi
}

complet() {
  a podman && a newuidmap && a newgidmap || return 1
  a pasta || a slirp4netns || return 1
  # Le bus de la session, sans lequel Podman ne limite pas ses conteneurs.
  [ -e "$RACINE/usr/lib/systemd/user/dbus.socket" ] || return 1
  [ -z "$SERVEUR" ] || { a curl && a node && a npm; }
}
if complet; then
  echo "  rien à installer"
  exit 0
fi
[ -n "$ESSAI" ] || [ "$(id -u)" = 0 ] || echouer "il faut les droits d'administration : relance avec sudo."

AIDE=
if [ -e "$RACINE/run/ostree-booted" ]; then
  # Un système en lecture seule ne prend un paquet qu'au redémarrage.
  echouer "ce système s'installe en couches. Lance « sudo rpm-ostree install podman shadow-utils passt${SERVEUR:+ curl nodejs-npm} », redémarre, puis relance."
elif a dnf; then
  npm=nodejs-npm
  ! grep -qE '^ID(_LIKE)?=.*rhel' "$RACINE/etc/os-release" || npm=npm
  faire dnf install -y podman shadow-utils passt ${SERVEUR:+curl "$npm"}
elif a zypper; then
  faire zypper --non-interactive install podman shadow passt ${SERVEUR:+curl nodejs-default npm-default}
elif a pacman; then
  paquets=(--needed --noconfirm podman shadow passt ${SERVEUR:+curl nodejs npm})
  # La liste d'un système pas à jour cite des paquets qui n'existent plus.
  if [ -n "$ESSAI" ]; then
    faire pacman -S "${paquets[@]}"
  elif ! pacman -S "${paquets[@]}"; then
    AIDE="Ce système n'est sans doute pas à jour : « sudo pacman -Syu », redémarre, puis relance."
    # Arch ne se met à jour qu'en entier : sur un PC, c'est à son humain de le dire.
    [ -n "$SERVEUR" ] || echouer "les paquets ne s'installent pas, pour la raison ci-dessus. $AIDE"
    faire pacman -Syu "${paquets[@]}"
    # Un noyau remplacé n'a plus ses modules, dont Podman a besoin.
    [ -d "$RACINE/usr/lib/modules/$(uname -r)" ] ||
      echouer "le système vient d'être mis à jour, noyau compris : redémarre-le, puis relance la même commande."
  fi
elif a apt-get; then
  export DEBIAN_FRONTEND=noninteractive
  # Une machine neuve fait souvent ses mises à jour en même temps.
  apt=(apt-get -o DPkg::Lock::Timeout=300)
  faire "${apt[@]}" update -q
  reseau=passt
  # Podman 4 ne se sert pas de pasta d'office.
  ! apt-cache policy podman 2> /dev/null | grep -qE '(Candidate|Candidat) ?: ([0-9]+:)?4\.' || reseau="passt slirp4netns"
  # shellcheck disable=SC2086 # un ou deux paquets
  faire "${apt[@]}" install -y -q podman uidmap $reseau dbus-user-session
  # Ce que recommande npm (de quoi compiler) ne sert pas ici.
  [ -z "$SERVEUR" ] || faire "${apt[@]}" install -y -q --no-install-recommends curl nodejs npm
else
  echouer "distribution inconnue. Installe Podman 5 ou plus récent, newuidmap et newgidmap (uidmap ou shadow), pasta (passt)${SERVEUR:+, curl, Node.js 22 et npm}, puis relance."
fi
