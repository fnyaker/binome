#!/usr/bin/env bash
# Vérifie que cette machine peut faire tourner Binome. Ne change rien.
#
#   sudo ./verifier.sh [--machine] [--worker]
#
#   --machine  ne regarde pas le compte binome (avant l'installation)
#   --worker   pour un worker : ni harness, ni services (docs/workers.md)
#
# Chaque ligne est « bon », « à savoir » (Binome marche, avec une limite) ou
# « bloquant », avec le remède. Rend 1 s'il reste un point bloquant.
# Explications : docs/installation-serveur.md.
set -u
# shellcheck source=commun.sh
. "$(dirname "${BASH_SOURCE[0]}")/commun.sh"

SANS_COMPTE=
WORKER=
for option in "$@"; do
  case $option in
    --machine) SANS_COMPTE=1 ;;
    --worker) WORKER=1 ;;
    -h | --aide | --help) aide; exit 0 ;;
    *) echouer "option inconnue : $option (voir --aide)." ;;
  esac
done

BLOQUANTS=0
bon() { printf '[bon]      %s\n' "$1"; }
savoir() { printf '[à savoir] %s\n' "$1"; remede "${2:-}"; }
bloquant() { printf '[bloquant] %s\n' "$1"; remede "${2:-}"; BLOQUANTS=$((BLOQUANTS + 1)); }
remede() { [ -z "$1" ] || printf '%s\n' "$1" | sed 's/^/             → /'; }

a() { command -v "$1" > /dev/null 2>&1; }

# Les nombres d'une version, et leur comparaison : « au_moins 5.4.2 5 4 ».
nombres() { grep -oE '[0-9]+(\.[0-9]+)+|[0-9]+' <<< "$1" | head -n 1; }
au_moins() {
  local majeur mineur
  IFS=. read -r majeur mineur _ <<< "$1"
  [ "${majeur:-0}" -gt "$2" ] || { [ "${majeur:-0}" -eq "$2" ] && [ "${mineur:-0}" -ge "$3" ]; }
}

# --- La distribution, pour donner la bonne commande ---------------------------

FAMILLE=
for mot in $(sed -n 's/^ID\(_LIKE\)\{0,1\}=//p' "$RACINE/etc/os-release" 2> /dev/null | tr -d '"'); do
  case $mot in
    debian | ubuntu) FAMILLE=debian ;;
    fedora | rhel) FAMILLE=fedora ;;
    arch) FAMILLE=arch ;;
    *) continue ;;
  esac
  break
done

installe() { # installe <paquets Debian> <paquets Fedora> <paquets Arch>
  case $FAMILLE in
    debian) dire "sudo apt install $1" ;;
    fedora) dire "sudo dnf install $2" ;;
    arch) dire "sudo pacman -S $3" ;;
    *) printf 'Debian, Ubuntu : apt install %s\nFedora : dnf install %s\nArch : pacman -S %s\n' "$1" "$2" "$3" ;;
  esac
}

# --- systemd ------------------------------------------------------------------

if [ ! -d "$RACINE/run/systemd/system" ]; then
  bloquant "systemd ne dirige pas cette machine" \
    "Prends une machine démarrée par systemd (un conteneur ou WSL sans systemd ne convient pas)."
else
  version=$(nombres "$(systemctl --version)")
  # 247 : la première version qui sait remettre un secret (LoadCredential=).
  if au_moins "$version" 247 0; then
    bon "systemd $version"
  else
    bloquant "systemd $version : il faut 247 ou plus récent" \
      "Mets la distribution à jour (Debian 11, Ubuntu 22.04 ou plus récent)."
  fi
fi

# --- Noyau --------------------------------------------------------------------

if [ -f "$RACINE/sys/fs/cgroup/cgroup.controllers" ]; then
  bon "cgroups v2"
else
  bloquant "cgroups v2 absents : sans eux, pas de limite de mémoire ni de processeur sans root, et Podman 6 refuse de démarrer" \
    "Ajoute systemd.unified_cgroup_hierarchy=1 aux options du noyau (GRUB_CMDLINE_LINUX dans /etc/default/grub),
puis « sudo update-grub » (Debian, Ubuntu) ou « sudo grub2-mkconfig -o /boot/grub2/grub.cfg » (Fedora)
ou « sudo grub-mkconfig -o /boot/grub/grub.cfg » (Arch), et redémarre."
fi

lire() { cat "$RACINE/proc/sys/$1" 2> /dev/null; }
if [ "$(lire user/max_user_namespaces)" = 0 ] || [ "$(lire kernel/unprivileged_userns_clone)" = 0 ]; then
  bloquant "espaces de noms utilisateur coupés : pas de conteneur sans root" \
    "Dans /etc/sysctl.d/90-binome.conf, mets user.max_user_namespaces=15000 (et kernel.unprivileged_userns_clone=1
si ce réglage existe), puis « sudo sysctl --system »."
else
  bon "espaces de noms utilisateur"
fi

# --- Le compte ----------------------------------------------------------------

ID=
[ -n "$SANS_COMPTE" ] || ID=$(id -u "$COMPTE" 2> /dev/null)
SESSION=$RACINE/run/user/$ID
en_compte() {
  runuser -u "$COMPTE" -- env HOME=/var/lib/binome XDG_RUNTIME_DIR="/run/user/$ID" \
    DOCKER_HOST="${DOCKER_HOST:-unix:///run/user/$ID/docker.sock}" "$@" 2> /dev/null
}

# Assez d'identifiants à lui dans /etc/subuid ou /etc/subgid, par nom ou par numéro.
plage() {
  awk -F: -v n="$COMPTE" -v u="$ID" '$1 == n || $1 == u { t += $3 } END { exit !(t >= 65536) }' "$RACINE/etc/$1" 2> /dev/null
}

if [ -n "$SANS_COMPTE" ]; then
  :
elif [ -z "$ID" ]; then
  savoir "compte $COMPTE pas encore créé : l'installation le crée, avec ses plages subuid et subgid et sa session permanente"
else
  trop=
  for groupe in $(id -nG "$COMPTE"); do
    case $groupe in
      root | sudo | wheel | admin | docker | lxd | incus-admin | libvirt | disk) trop="$trop $groupe" ;;
    esac
  done
  if [ "$ID" = 0 ] || [ -n "$trop" ]; then
    bloquant "compte $COMPTE : il peut devenir root (groupe${trop:- root})" \
      "Retire-le de chacun de ces groupes : sudo gpasswd -d $COMPTE <groupe>"
  else
    bon "compte $COMPTE (numéro $ID), sans droit d'administration"
  fi

  if plage subuid && plage subgid; then
    bon "plages subuid et subgid"
  else
    bloquant "plages subuid et subgid : il faut 65536 identifiants au compte $COMPTE" \
      "Relance installer.sh, ou choisis une plage libre dans /etc/subuid et /etc/subgid :
sudo usermod --add-subuids 200000-265535 --add-subgids 200000-265535 $COMPTE"
  fi

  if [ "$(id -u)" != 0 ]; then
    savoir "session permanente et limites : pas regardées" "Relance avec sudo."
  elif [ ! -e "$RACINE/var/lib/systemd/linger/$COMPTE" ] || [ ! -e "$SESSION/bus" ]; then
    bloquant "session permanente du compte $COMPTE : sans elle, Podman n'a ni /run/user/$ID ni de quoi limiter ses conteneurs" \
      "sudo loginctl enable-linger $COMPTE
Si /run/user/$ID/bus manque encore : $(installe dbus-user-session dbus-broker dbus | head -n 1), puis sudo systemctl restart user@$ID.service"
  else
    bon "session permanente"
    delegues=$(cat "$RACINE/sys/fs/cgroup/user.slice/user-$ID.slice/user@$ID.service/cgroup.controllers" 2> /dev/null)
    manque=
    for c in cpu memory pids; do
      [[ " $delegues " == *" $c "* ]] || manque="$manque $c"
    done
    if [ -z "$manque" ]; then
      bon "limites de processeur, de mémoire et de processus"
    else
      bloquant "limites : le compte ne peut pas régler :$manque" \
        "Dans /etc/systemd/system/user@$ID.service.d/binome.conf, écris [Service] puis, sur la ligne d'après,
Delegate=cpu memory pids ; ensuite : sudo systemctl daemon-reload && sudo systemctl restart user@$ID.service"
    fi
  fi
fi

# --- Le moteur de conteneurs --------------------------------------------------

compose=
if a podman; then
  version=$(nombres "$(podman --version)")
  if [ -n "$WORKER" ] && ! au_moins "$version" 5 0; then
    bloquant "Podman $version : un worker demande Podman 5 ou plus récent" \
      "Mets la distribution à jour (Debian 13, Ubuntu 25.04, Fedora 41, Arch, ou plus récent)."
  else
    bon "Podman $version (sans root)"
  fi
  if ! a newuidmap || ! a newgidmap; then
    bloquant "newuidmap et newgidmap absents : Podman sans root en a besoin" "$(installe uidmap shadow-utils shadow)"
  else
    bon "newuidmap et newgidmap"
  fi
  # Depuis Podman 5, pasta donne le réseau ; avant, slirp4netns par défaut.
  if a pasta || { ! au_moins "$version" 5 0 && a slirp4netns; }; then
    bon "réseau des conteneurs"
  elif au_moins "$version" 5 0; then
    bloquant "réseau des conteneurs : pasta manque, les images ne pourraient pas se fabriquer" "$(installe passt passt passt)"
  else
    bloquant "réseau des conteneurs : slirp4netns manque, les images ne pourraient pas se fabriquer" \
      "$(installe slirp4netns slirp4netns slirp4netns)"
  fi
  if [ "$(lire kernel/apparmor_restrict_unprivileged_userns)" = 1 ] && [ ! -e "$RACINE/etc/apparmor.d/podman" ]; then
    savoir "AppArmor limite les espaces de noms, sans exception pour Podman" \
      "Si un conteneur échoue avec « permission denied », prends le Podman de la distribution : $(installe podman podman podman | head -n 1)"
  fi
  # Les mêmes versions que crates/binome-server/src/recettes/montage.rs et docs/services.md.
  if suite=$(podman compose version 2> /dev/null); then
    if [[ $suite != *podman-compose* ]] && au_moins "$version" 6 0; then compose=oui; fi
  elif a podman-compose; then
    suite=$(podman-compose version 2> /dev/null)
  fi
  if [[ ${suite:-} == *podman-compose* ]]; then
    suite=$(nombres "${suite#*podman-compose}")
    if au_moins "$suite" 1 6 && au_moins "$version" 5 4; then compose=oui; fi
  fi
elif a docker; then
  if [ -z "$ID" ]; then
    savoir "Docker est là, Podman non : Docker doit tourner sans root, sous le compte $COMPTE" \
      "Le plus simple est Podman : $(installe "podman uidmap passt" podman podman)"
  elif [[ $(en_compte docker info --format '{{.SecurityOptions}}') == *rootless* ]]; then
    version=$(nombres "$(en_compte docker version --format '{{.Server.Version}}')")
    bon "Docker $version sans root"
    if au_moins "$version" 26 0; then
      ! docker compose version > /dev/null 2>&1 || compose=oui
    elif [ -n "$WORKER" ]; then
      bloquant "Docker $version : un worker demande Docker 26 ou plus récent" "Mets Docker à jour."
    fi
  else
    bloquant "Docker : le compte $COMPTE ne joint aucun Docker sans root (le groupe docker vaut root, il est refusé)" \
      "Le plus simple est Podman : $(installe "podman uidmap passt" podman podman)
Sinon, un Docker sans root : voir docs/installation-serveur.md."
  fi
else
  bloquant "aucun moteur de conteneurs" "$(installe "podman uidmap passt" podman podman)"
fi

if [ -n "$WORKER" ]; then
  :
elif [ -n "$compose" ]; then
  bon "services Compose, même quand ils partagent une partie du projet"
else
  savoir "services Compose qui partagent une partie du projet : refusés ici" \
    "Il faut Podman 6 avec docker-compose, podman-compose 1.6 avec Podman 5.4, ou Docker 26 avec Compose.
Le reste marche sans : voir docs/services.md."
fi

# --- Les harness --------------------------------------------------------------

if [ -n "$WORKER" ]; then
  :
elif a node && a npm; then
  version=$(nombres "$(node --version)")
  # Les versions du README : 20.19, ou 22.12 et plus récent.
  if { au_moins "$version" 20 19 && ! au_moins "$version" 21 0; } || au_moins "$version" 22 12; then
    bon "Node.js $version et npm"
  else
    savoir "Node.js $version : Binome demande 20.19, ou 22.12 et plus récent, pour installer les harness" \
      "Prends une version suivie : https://nodejs.org/fr/download"
  fi
else
  savoir "Node.js et npm absents : il les faut pour installer les harness sur le serveur" "$(installe "nodejs npm" nodejs-npm "nodejs npm")"
fi

if [ -n "$WORKER" ]; then
  :
elif a curl; then
  bon "curl"
else
  bloquant "curl absent : l'installation s'en sert pour voir si Binome répond" "$(installe curl curl curl)"
fi

# --- La place -----------------------------------------------------------------

dossier=$MAISON
while [ ! -d "$dossier" ]; do dossier=$(dirname "$dossier"); done
libre=$(($(df --output=avail -k "$dossier" | tail -n 1) / 1000000))
if [ "$libre" -lt 5 ]; then
  bloquant "place : $libre Go libres pour /var/lib/binome, il en faut 5 au moins (images de conteneurs)" "Libère de la place, ou monte un disque sur /var/lib/binome."
elif [ "$libre" -lt 20 ]; then
  savoir "place : $libre Go libres pour /var/lib/binome, 20 sont conseillés (images, projets, sauvegardes)"
else
  bon "place : $libre Go libres pour /var/lib/binome"
fi

if [ $BLOQUANTS = 0 ]; then
  dire "Rien ne bloque."
else
  dire "Points bloquants : $BLOQUANTS."
  exit 1
fi
