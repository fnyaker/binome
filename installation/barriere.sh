#!/usr/bin/env bash
# Installe gVisor, que demande le réglage « Barrière renforcée »
# (docs/barriere.md). La même commande le met à jour.
#
#   sudo ./barriere.sh [--essai] [--retirer]
#
#   --essai    montre ce qui serait fait, sans rien changer
#   --retirer  l'enlève ; un projet qui a le réglage ne lance alors plus rien
set -euo pipefail
# shellcheck source=commun.sh
. "$(dirname "${BASH_SOURCE[0]}")/commun.sh"

# Une version précise, dont l'empreinte est écrite ici : ce qui arrive du réseau
# n'est lancé que s'il est exactement celui qui a été essayé.
VERSION=20261228.0
DEPOT=https://storage.googleapis.com/gvisor/releases/release
ICI=$RACINE/usr/local/bin

RETIRER=
while [ $# -gt 0 ]; do
  case $1 in
    --essai) ESSAI=1 ;;
    --retirer) RETIRER=1 ;;
    -h | --aide | --help) aide; exit 0 ;;
    *) echouer "option inconnue : $1 (voir --aide)." ;;
  esac
  shift
done
exiger_root

if [ -n "$RETIRER" ]; then
  faire rm -rf "$ICI/runsc" "$ICI/gvisor-bin"
  dire "gVisor est retiré. Coupe « Barrière renforcée » dans Binome : un projet qui l'a ne lance plus rien."
  exit 0
fi

processeur=$(uname -m)
case $processeur in
  x86_64) empreinte=4f1d599f3e72167a983111f6754be2915d649c90efba0dcd647b9096a8ba11132ea4a7f0ff956415e1a3315f41ac2e81fe231a8ac588da30cb5089c3a1c0b4a8 ;;
  aarch64) empreinte=818a8015053e66d347823453d8cf0bd6b0346c7573c6d4ec829caf0cf35bb7f03ed179767520d8675377e5ee9bdccffbf0d109ab0b95558ce3b15483b8ec6b86 ;;
  *) echouer "gVisor n'existe pas pour ce processeur ($processeur)." ;;
esac
for outil in curl tar zstd sha512sum; do
  command -v "$outil" > /dev/null || echouer "il manque « $outil » : installe-le (« apt install $outil », « dnf install $outil » ou « pacman -S $outil »), puis relance."
done
if [ -n "$ESSAI" ]; then
  dire "  ferait : télécharger gVisor $VERSION (environ 65 Mo) et le poser dans $ICI"
  dire "Essai seulement : rien n'a changé."
  exit 0
fi

# À côté de sa place : le dernier pas n'est qu'un changement de nom.
mkdir -p "$ICI"
neuf=$(mktemp -d "$ICI/.gvisor.XXXXXX")
trap 'rm -rf "$neuf"' EXIT
dire "Téléchargement de gVisor $VERSION…"
curl --fail --silent --show-error --location --retry 3 --proto '=https' \
  --output "$neuf/gvisor.tar.zstd" "$DEPOT/$VERSION/$processeur/gvisor.tar.zstd" ||
  echouer "gVisor n'a pas pu être téléchargé."
printf '%s  %s\n' "$empreinte" "$neuf/gvisor.tar.zstd" | sha512sum --check --status ||
  echouer "le fichier reçu n'est pas celui attendu : rien n'a été installé."
tar --zstd -xf "$neuf/gvisor.tar.zstd" --no-same-owner -C "$neuf" runsc gvisor-bin
# Des conteneurs peuvent tourner : ils gardent les fichiers qu'ils ont ouverts.
rm -rf "$ICI/gvisor-bin"
mv "$neuf/gvisor-bin" "$ICI/gvisor-bin"
mv -f "$neuf/runsc" "$ICI/runsc"
chmod -R go=rX "$ICI/runsc" "$ICI/gvisor-bin"
dire "gVisor est installé. Coche « Barrière renforcée » dans les réglages d'un projet."
