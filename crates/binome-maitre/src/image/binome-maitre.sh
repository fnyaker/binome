#!/bin/sh
# Le programme du conteneur de projet (voir docs/conteneur-de-projet.md).
#
#   binome-maitre demarrer        premier processus du conteneur
#   binome-maitre dedans <prog>…  lance <prog> là où tournent les sous-conteneurs
#   binome-maitre geler           fige les programmes des sous-conteneurs
#   binome-maitre degeler         les fait repartir
#   binome-maitre exporter        le contenu du volume, en tar, sur la sortie
#   binome-maitre importer        le volume vide se remplit de ce tar
#
# Au signal TERM (« stop » du moteur), tout s'arrête et ce qui tournait est noté :
# le prochain démarrage le relance.
#
# Podman ne tourne pas avec les droits du conteneur, mais dans un second espace
# d'utilisateurs, qui a son réseau, ses processus et ses montages. Il y crée des
# réseaux privés sans que le moteur de la machine ait à donner un droit de plus,
# et sans carte réseau vers l'extérieur.
set -eu

ETAT=/run/binome-maitre
VOLUME=/var/lib/containers
MARCHE=$VOLUME/binome-en-marche
CG=/sys/fs/cgroup
# Secondes laissées à un sous-conteneur pour s'arrêter.
DELAI=5

# Les limites d'un sous-conteneur demandent des groupes de contrôle confiés au
# conteneur de projet. Sans eux, seule la limite du projet entier s'applique.
preparer_limites() {
    [ -w "$CG/cgroup.procs" ] && [ -w "$CG/cgroup.subtree_control" ] || return 1
    grep -qw memory "$CG/cgroup.controllers" || return 1
    mkdir -p "$CG/binome" || return 1
    # Un groupe qui en contient d'autres ne garde aucun processus.
    for p in $(cat "$CG/cgroup.procs"); do
        echo "$p" > "$CG/binome/cgroup.procs" || true
    done
    for c in cpu memory pids; do
        echo "+$c" > "$CG/cgroup.subtree_control" || return 1
    done
}

# Un volume ne sert qu'à un conteneur à la fois : deux Podman, ou une copie
# pendant que tout tourne, l'abîmeraient.
prendre_volume() {
    exec 9> "$VOLUME/binome-verrou"
    if ! flock -n 9; then
        echo "Le conteneur de ce projet tourne déjà." >&2
        exit 75
    fi
}

demarrer() {
    prendre_volume
    mkdir -p "$ETAT"
    rm -f "$ETAT/pid" "$ETAT/pret"
    if preparer_limites 2>/dev/null; then
        BINOME_LIMITES=oui
    else
        BINOME_LIMITES=non
    fi
    export BINOME_LIMITES
    unshare --user --map-users 0:0:1 --map-users 1:1:65535 \
        --map-groups 0:0:1 --map-groups 1:1:65535 \
        --mount --net --ipc --uts --pid --fork --kill-child --mount-proc \
        binome-maitre interieur 9>&- &
    enfant=$!
    trap 'arreter || true; kill -9 "$enfant" 2>/dev/null || true' TERM INT
    # `wait` rend la main à chaque signal : on attend la vraie fin.
    while kill -0 "$enfant" 2>/dev/null; do
        wait "$enfant" || true
    done
}

# Le premier processus du second espace : son numéro vu du conteneur.
noter_pid() {
    for etat in /proc/[0-9]*/status; do
        # Deux numéros exactement : trois, c'est un sous-conteneur.
        if grep -qsE "^NSpid:[[:space:]]+[0-9]+[[:space:]]+1$" "$etat"; then
            p=${etat#/proc/}
            echo "${p%/status}" > "$ETAT/pid"
            return
        fi
    done
    return 1
}

interieur() {
    ip link set lo up
    # Aucun serveur de noms dehors : les réseaux privés ont le leur.
    [ -e /etc/resolv.conf ] || : > /etc/resolv.conf
    mount --bind /etc/binome/resolv.conf /etc/resolv.conf
    if [ "$BINOME_LIMITES" = oui ]; then
        mount --bind /etc/binome/limites.conf /etc/containers/containers.conf.d/binome.conf
    fi
    # `port=socket,…` : le filtre réseau de Binome, resté dehors.
    IFS=,
    for relais in ${BINOME_RELAIS:-}; do
        socat "TCP-LISTEN:${relais%%=*},bind=127.0.0.1,reuseaddr,fork" \
            "UNIX-CONNECT:${relais#*=}" &
    done
    unset IFS
    if [ -s "$MARCHE" ]; then
        # Ce qui ne repart pas se voit dans la liste des conteneurs.
        xargs podman start < "$MARCHE" > /dev/null || true
    fi
    rm -f "$MARCHE"
    touch "$ETAT/pret"
    exec /usr/libexec/podman/catatonit -P
}

dedans() {
    essais=0
    until [ -e "$ETAT/pret" ]; do
        essais=$((essais + 1))
        if [ "$essais" -gt 600 ]; then
            echo "Le conteneur de projet n'a pas démarré." >&2
            exit 125
        fi
        sleep 0.1
    done
    [ -s "$ETAT/pid" ] || noter_pid
    exec nsenter --target "$(cat "$ETAT/pid")" \
        --user --mount --net --ipc --uts --pid -- "$@"
}

arreter() {
    (dedans podman ps -q --no-trunc) > "$MARCHE.neuf"
    mv "$MARCHE.neuf" "$MARCHE"
    (dedans podman stop --all --time "$DELAI") > /dev/null
}

# Les sous-conteneurs seulement : Podman continue, et sait encore les retirer.
# `$1` : ce que montre `/proc` d'un programme à laisser tranquille.
sous_programmes() {
    for etat in /proc/[0-9]*/status; do
        # Trois numéros ou plus : le deuxième espace n'en donne que deux.
        if grep -qsE "^NSpid:([[:space:]]+[0-9]+){3,}$" "$etat" &&
            ! grep -qsE "^State:[[:space:]]+[$1Z]" "$etat"; then
            p=${etat#/proc/}
            echo "${p%/status}"
        fi
    done
}

geler() {
    # Un programme a pu en lancer un autre entre-temps : jusqu'à n'en plus voir.
    for _ in $(seq 50); do
        restent=$(sous_programmes T)
        [ -n "$restent" ] || return 0
        # shellcheck disable=SC2086
        kill -s STOP $restent 2>/dev/null || true
        sleep 0.1
    done
    echo "Certains programmes ne se figent pas." >&2
    return 1
}

degeler() {
    tous=$(sous_programmes _)
    # shellcheck disable=SC2086
    [ -z "$tous" ] || kill -s CONT $tous 2>/dev/null || true
}

exporter() {
    prendre_volume
    tar --create --directory "$VOLUME" --numeric-owner --xattrs --xattrs-include='*' \
        --sparse --exclude=./binome-verrou .
}

importer() {
    prendre_volume
    if [ -e "$VOLUME/storage" ]; then
        echo "Le volume de ce projet n'est pas vide." >&2
        exit 73
    fi
    tar --extract --directory "$VOLUME" --numeric-owner --same-owner --same-permissions \
        --xattrs --xattrs-include='*'
}

ordre=${1:-}
[ "$#" -eq 0 ] || shift
case "$ordre" in
demarrer | interieur | geler | degeler | exporter | importer) "$ordre" ;;
dedans) dedans "$@" ;;
*)
    echo "Ordre inconnu : $ordre" >&2
    exit 2
    ;;
esac
