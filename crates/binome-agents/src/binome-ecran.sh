#!/bin/sh
# L'écran d'une application à fenêtre (voir docs/apercu.md § 4) : un serveur X
# sans écran réel, qui parle aussi VNC (TigerVNC), et un gestionnaire de
# fenêtres qui donne toute la place à l'application.
#
#   binome-ecran <socket> <programme> <arguments…>
#
# Le moteur de Binome joint l'écran par <socket>, une socket Unix de son dossier
# privé : aucun port n'est ouvert, et aucun mot de passe n'est nécessaire.
# <socket>.prete est là tant qu'une fenêtre est ouverte. Le script finit avec le
# programme, et rend son code.
set -u
socket="$1"
shift

serveur=$(command -v Xvnc || command -v Xtigervnc) || serveur=
manque=
[ -n "$serveur" ] || manque="$manque tigervnc-standalone-server"
command -v openbox >/dev/null || manque="$manque openbox"
command -v xprop >/dev/null || manque="$manque x11-utils"
if [ -n "$manque" ]; then
  echo "Il manque de quoi donner un écran à l'application. Paquets Debian :$manque." >&2
  exit 69
fi

d=$(mktemp -d)
x=
fenetres=
fin() {
  # shellcheck disable=SC2086
  kill $fenetres $x 2>/dev/null
  rm -rf "$d"
}
trap fin EXIT
trap 'exit 143' TERM INT HUP

# Une fenêtre ordinaire prend tout l'écran, sans bord ; un dialogue garde sa
# barre, pour se déplacer et se fermer.
cat >"$d/openbox.xml" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<openbox_config xmlns="http://openbox.org/3.4/rc">
  <focus><focusNew>yes</focusNew></focus>
  <placement><policy>Smart</policy><center>yes</center></placement>
  <theme><titleLayout>LC</titleLayout><keepBorder>no</keepBorder></theme>
  <desktops><number>1</number></desktops>
  <mouse>
    <context name="Titlebar"><mousebind button="Left" action="Drag"><action name="Move"/></mousebind></context>
    <context name="Close"><mousebind button="Left" action="Click"><action name="Close"/></mousebind></context>
    <context name="Client"><mousebind button="Left" action="Press"><action name="Focus"/><action name="Raise"/></mousebind></context>
  </mouse>
  <applications>
    <application type="normal"><decor>no</decor><maximized>yes</maximized></application>
  </applications>
</openbox_config>
XML

# -rfbport -1 : pas de port ; « local » est la socket abstraite, que le réseau
# du PC partagerait.
mkfifo "$d/numero"
"$serveur" -displayfd 3 -geometry 1280x800 -depth 24 -SecurityTypes None -AlwaysShared \
  -rfbport -1 -rfbunixpath "$socket" -rfbunixmode 0666 \
  -nolisten tcp -nolisten local -noreset -desktop Binome \
  3>"$d/numero" >"$d/journal" 2>&1 &
x=$!
read -r numero <"$d/numero" || {
  cat "$d/journal" >&2
  echo "L'écran de l'application n'a pas démarré." >&2
  exit 70
}
export DISPLAY=":$numero" XDG_RUNTIME_DIR="$d" NO_AT_BRIDGE=1 LIBGL_ALWAYS_SOFTWARE=1
unset WAYLAND_DISPLAY WAYLAND_SOCKET
# Sans langue, bien des applications perdent les accents tapés au clavier ; sans
# méthode de saisie, certaines en attendent une avant d'ouvrir leur fenêtre.
export LANG="${LANG:-C.UTF-8}" XMODIFIERS="${XMODIFIERS:-@im=none}"
openbox --sm-disable --config-file "$d/openbox.xml" >"$d/fenetres" 2>&1 &
fenetres=$!

"$@" &
programme=$!
while kill -0 "$programme" 2>/dev/null; do
  # Sans lui, aucune fenêtre n'est jamais dite ouverte.
  kill -0 "$fenetres" 2>/dev/null || {
    cat "$d/fenetres" >&2
    echo "Le gestionnaire de fenêtres de l'écran s'est arrêté." >&2
    kill "$programme"
    exit 70
  }
  case "$(xprop -root _NET_CLIENT_LIST 2>/dev/null)" in
    *0x*) : >"$socket.prete" ;;
    *) rm -f "$socket.prete" ;;
  esac
  sleep 0.3
done
wait "$programme"
