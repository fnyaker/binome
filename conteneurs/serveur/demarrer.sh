#!/bin/bash
# Prépare le conteneur en root, puis lance Binome sous un compte sans droits
# (docs/compose.md). Se relance sans dégât : la clé et le jeton ne sont jamais
# remplacés.
set -euo pipefail

MAISON=/var/lib/binome
CONFIG=/etc/binome
CG=/sys/fs/cgroup

dire() { printf 'binome : %s\n' "$*" >&2; }
echouer() { dire "$*"; exit 78; }

[ "$(id -u)" = 0 ] || echouer "ce conteneur démarre en root, puis descend lui-même au compte binome : retire « user: »."
for d in "$MAISON" "$CONFIG"; do
  grep -q " $d " /proc/self/mountinfo ||
    echouer "$d n'est pas un volume : tout disparaîtrait avec le conteneur. Pars de compose.yaml."
done

# --- Les identifiants de ses conteneurs ---------------------------------------

# Sous un moteur sans administrateur, il n'y en a que 65536 : on prend dedans.
if awk '{ if ($1 + $3 > m) m = $1 + $3 } END { exit !(m > 1000065536) }' /proc/self/uid_map; then
  plages='binome:1000000000:65536'
else
  plages='binome:1:989\nbinome:991:64545'
fi
printf '%b\n' "$plages" | tee /etc/subuid > /etc/subgid

# --- Les limites --------------------------------------------------------------

# Le conteneur règle ses propres groupes de contrôle, et les confie au compte.
confier_limites() {
  [ -w $CG/cgroup.subtree_control ] || return 1
  local c p
  for c in cpu memory pids; do grep -qw $c $CG/cgroup.controllers || return 1; done
  mkdir -p $CG/moteur || return 1
  # Un groupe qui en contient d'autres ne garde aucun processus. Un « docker
  # exec », le contrôle de santé compris, peut en ajouter un entre-temps.
  for _ in {1..50}; do
    # shellcheck disable=SC2013 # lue d'un coup : la vider en la lisant en saute
    for p in $(cat $CG/cgroup.procs); do echo "$p" > $CG/moteur/cgroup.procs; done
    ! echo '+cpu +memory +pids' > $CG/cgroup.subtree_control || break
    sleep 0.1
  done
  for c in cpu memory pids; do grep -qw $c $CG/cgroup.subtree_control || return 1; done
  chown binome $CG $CG/cgroup.procs $CG/cgroup.subtree_control $CG/cgroup.threads \
    $CG/moteur $CG/moteur/cgroup.procs $CG/moteur/cgroup.threads
}
SANS_LIMITES=/etc/containers/containers.conf.d/sans-limites.conf
rm -f $SANS_LIMITES
if ! confier_limites 2> /dev/null; then
  [ "${BINOME_SANS_LIMITES:-}" = oui ] ||
    echouer "les conteneurs des agents n'auraient aucune limite de mémoire ni de processeur. Il faut Docker 29.7 ou plus récent et les cgroups v2 (docs/compose.md). Pour t'en passer : BINOME_SANS_LIMITES=oui."
  dire "ATTENTION : aucune limite de mémoire ni de processeur pour les conteneurs des agents (BINOME_SANS_LIMITES=oui)."
  mkdir -p "$(dirname $SANS_LIMITES)"
  printf '[containers]\ncgroups = "disabled"\n' > $SANS_LIMITES
fi

# --- Les dossiers, la clé, le jeton -------------------------------------------

[ "$(stat -c %U "$MAISON")" = binome ] || chown binome:binome "$MAISON"
chmod 700 "$MAISON" "$CONFIG"

hasard() { head -c 32 /dev/urandom | od -An -v -tx1 | tr -d ' \n'; echo; }
# Écrit un fichier neuf d'un seul coup, sans jamais remplacer.
deposer() {
  local neuf
  neuf=$(mktemp "$1.XXXXXX")
  hasard > "$neuf"
  sync "$neuf"
  ln "$neuf" "$1"
  rm -f "$neuf"
}
CLE=$CONFIG/coffre.cle
if [ -e "$CLE" ]; then
  grep -qxE '[0-9a-f]{64}' "$CLE" ||
    echouer "coffre.cle n'est pas une clé (64 caractères hexadécimaux). Remets-la depuis ta sauvegarde ; rien ne l'a remplacée."
elif [ -e "$MAISON/coffre/secrets.json" ]; then
  echouer "il y a un coffre mais plus sa clé. Remets coffre.cle dans le volume « cle » depuis ta sauvegarde. Si elle est perdue, déplace coffre/secrets.json : les secrets seront à redonner."
else
  deposer "$CLE"
  dire "clé du coffre créée : sauvegarde-la, ailleurs que les données (docs/compose.md)."
fi
[ -s "$CONFIG/jeton" ] || { rm -f "$CONFIG/jeton"; deposer "$CONFIG/jeton"; }

# Le compte n'entre pas dans /etc/binome : il reçoit une copie, en mémoire.
install -d -o binome -g binome -m 700 /run/user/990 /run/binome-secrets
install -o binome -g binome -m 400 "$CLE" /run/binome-secrets/coffre-cle

export CREDENTIALS_DIRECTORY=/run/binome-secrets BINOME_TROUSSEAU=fichier \
  BINOME_COFFRE=$MAISON/coffre/secrets.json BINOME_DATA=$MAISON/projets
umask 077
/usr/local/bin/binome --compte mkdir -p -m 700 $MAISON/projets $MAISON/coffre
dire "démarre sur 127.0.0.1:$BINOME_PORT. Pour y entrer depuis ton téléphone ou ton ordinateur : docker compose exec binome binome associer"
# Ses traces, jeton compris, ne vont pas dans le journal de Docker : elles sont
# dans projets/.journal, secrets masqués. Les pannes y vont.
exec /usr/local/bin/binome --no-open > /dev/null
