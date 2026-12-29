#!/bin/sh
# Le bureau du conteneur : labwc, puis le programme demandé s'il y en a un, puis
# hublot-ecran. Le conteneur finit avec lui, quand le moteur ferme la socket.
set -eu

export HOME="${HOME:-/tmp}"
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp/hublot-session}"
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
rm -f "$XDG_RUNTIME_DIR"/wayland-0* "$XDG_RUNTIME_DIR/bus"

# Les logiciels à fenêtres s'y retrouvent et y gardent leurs réglages.
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
dbus-daemon --session --nofork --nopidfile --address="$DBUS_SESSION_BUS_ADDRESS" &

export WLR_BACKENDS=headless WLR_RENDERER=pixman
labwc &
labwc=$!
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ]; do
    kill -0 "$labwc" 2>/dev/null || exit 1
    sleep 0.05
done

# Xwayland, que labwc lance à la première application X11.
export WAYLAND_DISPLAY=wayland-0 DISPLAY=:0
if [ $# -gt 0 ]; then
    "$@" &
fi
# Dans une carte, le moteur a ouvert le tunnel « ecran ».
export HUBLOT_SOCKET="${HUBLOT_SOCKET:-${BINOME_CARTE:-/run/carte}/tunnel-ecran.sock}"
hublot-ecran
