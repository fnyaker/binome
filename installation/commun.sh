# shellcheck shell=bash
# Ce que partagent installer.sh, retirer.sh et verifier.sh.

# Une autre racine que « / », pour les tests seulement (tests/lancer.sh).
RACINE=${BINOME_RACINE:-}
# Servent aux scripts qui lisent ce fichier.
# shellcheck disable=SC2034
{
  COMPTE=binome
  MAISON=$RACINE/var/lib/binome
  CONFIG=$RACINE/etc/binome
  PROGRAMME=$RACINE/usr/local/bin/binome
  RESERVE=$RACINE/usr/local/lib/binome
  UNITES=$RACINE/etc/systemd/system
  # L'inscription d'un worker auprès de son serveur.
  INSCRIPTION=$MAISON/Binome/connecteur/machine.json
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
  [ "$(id -u)" != 0 ] || return 0
  [ -n "$ESSAI" ] ||
    echouer "il faut les droits d'administration : relance avec sudo (ou ajoute --essai pour seulement regarder)."
  dire "Sans sudo, ce qui est déjà dans /etc/binome ne se voit pas : l'essai peut en annoncer trop."
}

aide() { # le commentaire en tête du script
  awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "$0"
}
