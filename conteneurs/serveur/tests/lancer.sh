#!/usr/bin/env bash
# Essaie le conteneur du serveur avec un vrai Docker et un faux Binome :
#
#   conteneurs/serveur/tests/lancer.sh [image]
#
# Sans image, fabrique l'étape « socle ». Avec une image complète, tout passe par
# le vrai programme. BASE choisit l'image des sous-conteneurs ; PLUS, un fichier
# Compose de plus (un proxy, par exemple). Ne touche qu'au
# projet Compose « binome-essai », effacé à la fin. Sur une machine qui ne sait pas
# limiter, vérifie le refus, puis continue sans limites.
set -euo pipefail
ICI=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
RACINE=$(cd "$ICI/../.." && pwd)
IMAGE=${1:-}
PORT=${PORT:-7170}
BASE=${BASE:-docker.io/library/alpine:3}
T=$(mktemp -d)

dire() { printf '%s\n' "- $*"; }
rate() { echo "RATÉ : $*" >&2; c logs --tail 20 >&2 || true; exit 1; }
c() { docker compose -p binome-essai -f "$ICI/compose.yaml" -f "$T/essai.yaml" ${PLUS:+-f "$PLUS"} "$@"; }
x() { c exec -T binome "$@"; }
trap 'c down -v > /dev/null 2>&1; rm -rf "$T"' EXIT

# --- Sans Docker --------------------------------------------------------------

# Le filtre d'appels système est celui du conteneur de projet, à deux noms près.
if command -v node > /dev/null; then
  node -e '
    const lire = (f) => JSON.parse(require("fs").readFileSync(f, "utf8"));
    const [a, b] = process.argv.slice(1).map(lire);
    const noms = ["setdomainname", "sethostname"];
    for (const s of a.syscalls)
      if (s.action === "SCMP_ACT_ERRNO" && s.excludes?.caps) s.names = s.names.filter((n) => !noms.includes(n));
    const { names, action, args, includes } = b.syscalls.pop();
    require("assert").deepStrictEqual({ names, action, args, includes }, { names: noms, action: "SCMP_ACT_ALLOW", args: [], includes: {} });
    require("assert").deepStrictEqual(b, a);
  ' "$RACINE/crates/binome-maitre/src/image/seccomp.json" "$ICI/seccomp.json" ||
    { echo "RATÉ : seccomp.json n'est plus celui de binome-maitre" >&2; exit 1; }
  dire "filtre d'appels système : celui du conteneur de projet"
fi

# --- Démarrer -----------------------------------------------------------------

faux=
if [ -z "$IMAGE" ]; then
  IMAGE=binome-essai-socle
  docker build -q -f "$ICI/Containerfile" --target socle -t $IMAGE "$RACINE" > /dev/null
  faux="\"$ICI/tests/faux-binome.sh:/usr/local/lib/binome/binome:ro\""
fi
reglages() { # reglages <BINOME_SANS_LIMITES>
  cat > "$T/essai.yaml" << FIN
services:
  binome:
    image: $IMAGE
    pull_policy: never
    restart: "no"
    environment: { BINOME_PORT: "$PORT", BINOME_SANS_LIMITES: "$1" }
    volumes: [$faux]
FIN
}
reglages ""
LIMITES=oui
if ! c up -d --wait > /dev/null 2>&1; then
  c logs 2>&1 | grep -q "aucune limite de mémoire" || rate "ne démarre pas, et ne dit pas pourquoi"
  dire "machine sans limites : refus expliqué"
  LIMITES=
  reglages oui
  c up -d --wait > /dev/null 2>&1 || rate "ne démarre pas, même sans limites"
  c logs 2>&1 | grep -q "ATTENTION" || rate "ne prévient pas que rien n'est limité"
fi
dire "démarre et répond"

# --- Qui peut quoi ------------------------------------------------------------

[ "$(x binome --compte id -u)" = 990 ] || rate "le programme n'est pas sous le compte binome"
droits=$(x binome --compte grep -E '^Cap(Prm|Eff|Amb)' /proc/self/status | grep -cv '0000000000000000$' || true)
# Ceux du conteneur ne servent qu'à préparer.
[ "$droits" = 0 ] || rate "le compte garde des droits d'administration"
! x binome --compte cat /etc/binome/coffre.cle > /dev/null 2>&1 || rate "le compte lit le volume de la clé"
[ -z "$(docker port "$(c ps -q binome)")" ] || rate "un port est publié"
ailleurs=$(x cat /proc/net/tcp | awk -v p="$(printf ':%04X' "$PORT")" '$4 == "0A" && substr($2, 9) == p && substr($2, 1, 8) != "0100007F"')
[ -z "$ailleurs" ] || rate "le moteur écoute ailleurs que sur 127.0.0.1"
jeton=$(x binome adresse | sed 's/.*#token=//')
[ ${#jeton} = 64 ] || rate "pas de jeton"
! c logs 2>&1 | grep -q "$jeton" || rate "le jeton est dans le journal de Docker"
if [ -n "$faux" ]; then
  x binome associer --mode certificat | grep -q "faux associer --mode certificat ; port=$PORT jeton=$(printf %s "$jeton" | sha256sum | cut -c1-8) compte=binome" ||
    rate "« binome associer » n'a pas le port et le jeton"
fi
dire "compte sans droits, jeton caché, 127.0.0.1 seulement"

# --- Un conteneur d'agent, avec les options de crates/binome-agents/src/container.rs

p() { x binome --compte podman "$@" 2>> "$T/podman"; }
x binome --compte bash -c "mkdir -p ~/essai/{projet,maison} && printf 'FROM $BASE\nRUN echo fait > /fait\n' | podman build -q -t essai -f - ~/essai" > /dev/null 2> "$T/podman" ||
  { cat "$T/podman" >&2; rate "une image ne se fabrique pas"; }
v=/var/lib/binome/essai
lancer() {
  p run --rm -i --init --label fr.binome.projet=essai --network none --security-opt label=disable \
    --cpus 1 --memory 128m -v $v/projet:/projet -v $v/maison:/root -w /projet essai "$@" < /dev/null
}
vu=$(lancer sh -c 'id -u; cat /fait; touch la; ls /proc | grep -c "^[0-9]"; cat /sys/fs/cgroup/memory.max /sys/fs/cgroup/cpu.max 2> /dev/null || true') ||
  { cat "$T/podman" >&2; rate "un conteneur ne se lance pas"; }
[[ $vu == 0$'\n'fait$'\n'* ]] || rate "conteneur inattendu : $vu"
[ "$(sed -n 3p <<< "$vu")" -lt 10 ] || rate "le conteneur voit les processus des autres"
[ "$(x stat -c %U $v/projet/la)" = binome ] || rate "ses fichiers ne sont pas au compte"
dire "fabrique une image, lance un conteneur"
if [ -n "$LIMITES" ]; then
  [[ $vu == *$'\n'134217728$'\n''100000 100000' ]] || rate "les limites ne sont pas posées : $vu"
  # 256 Mo gardés en mémoire, pour 128 permis.
  ! lancer sh -c 'head -c 256m /dev/zero | tail > /dev/null' || rate "la limite de mémoire n'est pas tenue"
  dire "limites de mémoire et de processeur tenues"
fi

# --- Garder -------------------------------------------------------------------

empreinte() { x sha256sum /etc/binome/coffre.cle /etc/binome/jeton /var/lib/binome/essai/projet/la; }
avant=$(empreinte)
{ c restart && c up -d --wait; } > /dev/null 2>&1 || rate "ne redémarre pas"
lancer true || { cat "$T/podman" >&2; rate "plus de conteneur après un redémarrage"; }
! c logs 2>&1 | grep -q "forwarding signal" || rate "l'arrêt n'atteint pas le programme"
c up -d --wait --force-recreate > /dev/null 2>&1 || rate "ne se recrée pas"
lancer true || rate "plus de conteneur une fois recréé"
[ "$avant" = "$(empreinte)" ] || rate "la clé, le jeton ou les données ont changé"
dire "redémarré puis recréé : clé, jeton, données et images gardés"

x bash -c 'mkdir -p /var/lib/binome/coffre; echo {} > /var/lib/binome/coffre/secrets.json; rm /etc/binome/coffre.cle'
! c up -d --wait --force-recreate > /dev/null 2>&1 || rate "démarre sans la clé de son coffre"
c logs 2>&1 | grep -q "il y a un coffre mais plus sa clé" || rate "ne dit pas que la clé manque"
dire "clé perdue : refus expliqué"
echo "Tout passe."
