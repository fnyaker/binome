# shellcheck shell=bash
# Ce que partagent installer.sh, retirer.sh et verifier.sh.

# Une autre racine que « / », pour les tests seulement (tests/lancer.sh).
RACINE=${BINOME_RACINE:-}
# Servent aux scripts qui lisent ce fichier.
# shellcheck disable=SC2034
{
  COMPTE=binome
  SERVICE=binome.service
  MAISON=$RACINE/var/lib/binome
  CONFIG=$RACINE/etc/binome
  PROGRAMME=$RACINE/usr/local/bin/binome
  RESERVE=$RACINE/usr/local/lib/binome
  UNITE=$RACINE/etc/systemd/system/$SERVICE
}
ESSAI=

dire() { printf '%s\n' "$*"; }

echouer() {
  printf 'Erreur : %s\n' "$*" >&2
  exit 1
}

# Lance une commande qui change la machine ; avec --essai, la montre seulement.
faire() {
  if [ -n "$ESSAI" ]; then
    dire "  ferait : $*"
  else
    "$@"
  fi
}

exiger_root() {
  [ -n "$ESSAI" ] || [ "$(id -u)" = 0 ] ||
    echouer "il faut les droits d'administration : relance avec sudo (ou ajoute --essai pour seulement regarder)."
}

aide() { # le commentaire en tête du script
  awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "$0"
}
