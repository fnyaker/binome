#!/usr/bin/env bash
# Installe Binome sur une machine Linux neuve, sans rien compiler, ou le met à
# jour (docs/installation-serveur.md) :
#
#   curl -fsSL https://github.com/fnyaker/binome/releases/latest/download/setup.sh | sudo bash
#
# Télécharge le programme de la dernière version, vérifie son empreinte, installe
# les paquets qui manquent (Podman…), puis pose Binome en service. Il n'est
# joignable que de la machine elle-même, jusqu'à « sudo binome serveur --associer ».
#
#   … | sudo bash -s -- --version v0.1.0   une version précise
#   … | sudo bash -s -- --essai            montre ce qui serait fait
set -euo pipefail

echouer() {
  printf 'Erreur : %s\n' "$*" >&2
  exit 1
}

# Tout est lu avant d'être lancé : un téléchargement coupé n'exécute rien.
principal() {
  local depot=${BINOME_DEPOT:-https://github.com/fnyaker/binome/releases} ou=latest/download essai='' nom
  while [ $# -gt 0 ]; do
    case $1 in
      --version)
        [ $# -gt 1 ] || echouer "--version attend un numéro, comme v0.1.0."
        ou=download/v${2#v}
        shift
        ;;
      --essai) essai=1 ;;
      *) echouer "option inconnue : $1 (--version <numéro>, --essai)." ;;
    esac
    shift
  done
  [ "$(uname -s)" = Linux ] || echouer "il faut une machine Linux."
  case $(uname -m) in
    x86_64) nom=binome-linux-x86_64 ;;
    aarch64 | arm64) nom=binome-linux-aarch64 ;;
    *) echouer "aucun programme prêt pour ce processeur ($(uname -m)). Pour le construire : docs/installation-serveur.md." ;;
  esac
  [ -n "$essai" ] || [ "$(id -u)" = 0 ] ||
    echouer "il faut les droits d'administration : « | sudo bash », ou « | bash -s -- --essai » pour seulement regarder."

  DOSSIER=$(mktemp -d)
  trap 'rm -rf "$DOSSIER"' EXIT
  cd "$DOSSIER"
  echo "Téléchargement de Binome"
  prendre "$depot/$ou/SHA256SUMS" SHA256SUMS
  prendre "$depot/$ou/$nom" "$nom"
  grep -E "^[0-9a-f]{64}  $nom\$" SHA256SUMS > attendue || echouer "cette version ne donne pas l'empreinte de $nom. Rien n'a été changé."
  sha256sum -c --quiet attendue || echouer "le programme reçu n'est pas celui qui est publié. Rien n'a été changé ; relance."
  chmod 755 "$DOSSIER" "$nom"
  # L'entrée est ce script, quand il vient d'un tube : rien d'autre ne la lit.
  "./$nom" serveur --paquets ${essai:+--essai} < /dev/null
}

prendre() { # prendre <adresse> <fichier>
  local dit="impossible de prendre $1. Vérifie le réseau, et que cette version est publiée. Rien n'a été changé."
  if command -v curl > /dev/null; then
    curl -fsSL --retry 3 -o "$2" "$1" || echouer "$dit"
  elif command -v wget > /dev/null; then
    wget -q -O "$2" "$1" || echouer "$dit"
  else
    echouer "il faut curl ou wget."
  fi
}

principal "$@"
