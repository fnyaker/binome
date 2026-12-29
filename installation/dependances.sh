#!/usr/bin/env bash
# PROVISOIRE : remplacé par la version complète du serveur (même appel).
# Installe ce qu'il manque pour des conteneurs sans administrateur.
#
#   sudo ./dependances.sh --pc
#   ./dependances.sh --essai --pc    montre la commande, sans rien changer
set -euo pipefail
ESSAI=
for option in "$@"; do
  case $option in
    --essai) ESSAI=1 ;;
    --pc) ;;
    *) echo "Erreur : option inconnue : $option" >&2; exit 1 ;;
  esac
done
if command -v apt-get > /dev/null; then set -- apt-get install -y podman uidmap passt dbus-user-session
elif command -v dnf > /dev/null; then set -- dnf install -y podman shadow-utils passt
elif command -v pacman > /dev/null; then set -- pacman -S --needed --noconfirm podman shadow passt
elif command -v zypper > /dev/null; then set -- zypper --non-interactive install podman shadow passt
else
  echo "Erreur : distribution inconnue. Installe Podman 5, newuidmap et pasta (passt)." >&2
  exit 1
fi
if [ -n "$ESSAI" ]; then echo "sudo $*"; else "$@"; fi
