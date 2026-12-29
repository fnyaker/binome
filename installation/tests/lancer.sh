#!/usr/bin/env bash
# Tests de l'installation, sans rien toucher sur la machine :
#   installation/tests/lancer.sh [motif]
# Chaque essai a sa fausse racine (BINOME_RACINE) et un PATH qui ne contient que
# de fausses commandes système et quelques vrais outils sans danger.
# shellcheck disable=SC2016 # les fausses commandes s'écrivent entre apostrophes
set -u
ICI=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
MOTIF=${1:-}
RATES=0
FAITS=0
BANC=$(mktemp -d)
trap 'rm -rf "$BANC"' EXIT

# --- La fausse machine --------------------------------------------------------

fausse() { # fausse <nom> <corps> : une fausse commande, qui note son appel
  # Jamais à travers un lien : en root, il écraserait le vrai outil du PC.
  rm -f "$R/bin/$1"
  printf '#!/bin/bash\necho "%s $*" >> "$R/appels"\n%s\n' "$1" "$2" > "$R/bin/$1"
  chmod +x "$R/bin/$1"
}

machine() { # une machine Debian saine, avec Podman, sans Binome
  export R=$BANC/$1
  mkdir -p "$R"/{bin,etc/apparmor.d,etc/systemd/system,run/systemd/system,run/user/990,sys/fs/cgroup,proc/sys/user,var/lib/systemd/linger,usr/local/bin}
  echo 'ID=debian' > "$R/etc/os-release"
  echo 'cpuset cpu io memory pids' > "$R/sys/fs/cgroup/cgroup.controllers"
  echo 'root:x:0:0:root:/root:/bin/bash' > "$R/etc/passwd"
  echo 'maitre:100000:65536' | tee "$R/etc/subuid" > "$R/etc/subgid"
  echo 12000 > "$R/proc/sys/user/max_user_namespaces"
  : > "$R/appels"
  echo 1000 > "$R/pid"
  local o
  for o in bash sh env cat sed awk grep tr od head tail cut sort cmp cp mv rm rmdir ln mkdir chmod mktemp dirname install wc touch readlink ls date; do
    ln -s "$(PATH=/usr/bin:/bin command -v "$o")" "$R/bin/$o"
  done
  fausse id 'case "$*" in
    -u) echo "${FAUX_UID:-0}" ;;
    -nG*) cat "$R/groupes" 2>/dev/null || echo binome ;;
    "-u "*) awk -F: -v n="$2" "\$1==n{print \$3; t=1} END{exit !t}" "$R/etc/passwd" ;; esac'
  fausse getent 'grep "^$2:" "$R/etc/passwd"'
  fausse useradd 'echo "binome:x:990:990::/var/lib/binome:/usr/sbin/nologin" >> "$R/etc/passwd"'
  fausse userdel 'sed -i "/^binome:/d" "$R/etc/passwd"'
  fausse usermod 'while [ $# -gt 1 ]; do case $1 in
      --add-subuids) echo "binome:${2%-*}:65536" >> "$R/etc/subuid"; shift ;;
      --add-subgids) echo "binome:${2%-*}:65536" >> "$R/etc/subgid"; shift ;; esac; shift; done'
  fausse loginctl 'case $1 in
      enable-linger) touch "$R/var/lib/systemd/linger/$2"; touch "$R/run/user/990/bus"
        d=$R/sys/fs/cgroup/user.slice/user-990.slice/user@990.service; mkdir -p "$d"
        [ -e "$d/cgroup.controllers" ] || echo "${FAUX_DELEGUES:-cpu memory pids}" > "$d/cgroup.controllers" ;;
      disable-linger) rm -f "$R/var/lib/systemd/linger/$2" ;; esac'
  fausse systemctl 'case "$*" in
      --version) echo "systemd ${FAUX_SYSTEMD:-257} (257.1)" ;;
      "start "*) touch "$R/lance" ;;
      "restart "*) echo $(( $(cat "$R/pid") + 1 )) > "$R/pid"; touch "$R/lance" ;;
      "disable --now "*|"stop "*) rm -f "$R/lance" ;;
      "is-active "*) [ -e "$R/lance" ] && ! grep -q PLANTE "$R/usr/local/bin/binome" ;;
      "is-failed "*) grep -q PLANTE "$R/usr/local/bin/binome" ;;
      "show -p MainPID --value "*) cat "$R/pid" ;; esac'
  fausse curl '[ -e "$R/lance" ] && ! grep -q CASSE "$R/usr/local/bin/binome"'
  fausse runuser 'shift 3; exec "$@"'
  fausse chown ':'
  fausse sleep ':'
  fausse nologin ':'
  fausse df 'printf "Avail\n%s\n" "${FAUX_LIBRE:-100000000}"'
  fausse podman '[ "$1" = --version ] && echo "podman version ${FAUX_PODMAN:-5.4.2}"; [ "$1" != compose ]'
  fausse newuidmap ':'
  fausse newgidmap ':'
  fausse pasta ':'
  fausse node 'echo "v${FAUX_NODE:-22.21.0}"'
  fausse npm ':'
  : > "$R/appels"
  binaire neuf v1
}

binaire() { # binaire <nom> <marque>
  printf '#!/bin/bash\n# %s\n[ "$1" != associer ] || { echo "associe: $* port=$BINOME_PORT jeton=$BINOME_TOKEN dossier=$PWD"; exit "${FAUX_ASSOCIER:-0}"; }\n[ "$1" != connecter ] || { shift; echo "connecte: $* maison=$HOME session=$XDG_RUNTIME_DIR dossier=$PWD"; exit "${FAUX_CONNECTER:-0}"; }\necho binome 0.1.0\n' "$2" > "$R/$1"
  chmod 755 "$R/$1"
}

lance() { # lance <script> [options] : sortie dans $R/sortie, code rendu
  local script=$1
  shift
  PATH=$R/bin BINOME_RACINE=$R bash "$ICI/$script" "$@" > "$R/sortie" 2>&1
}
installer() { lance installer.sh --binaire "$R/neuf" "$@"; }
worker() { installer --worker "$@"; }
inscrit() { mkdir -p "$R/var/lib/binome/Binome/connecteur"; : > "$R/var/lib/binome/Binome/connecteur/machine.json"; }

# --- Affirmations -------------------------------------------------------------

rate() {
  echo "    raté : $*"
  sed 's/^/      | /' "$R/sortie" | tail -6
  RATE=1
}
vrai() { "$@" || rate "$*"; }
faux() { ! "$@" || rate "non attendu : $*"; }
dit() { grep -qF -- "$1" "$R/sortie" || rate "la sortie devrait dire « $1 »"; }
tait() { ! grep -qF -- "$1" "$R/sortie" || rate "la sortie ne devrait pas dire « $1 »"; }
appelle() { grep -qF -- "$1" "$R/appels" || rate "devrait appeler « $1 »"; }
ignore() { ! grep -qF -- "$1" "$R/appels" || rate "ne devrait pas appeler « $1 »"; }
mode() { [ "$(stat -c %a "$R$2")" = "$1" ] || rate "$2 devrait être en $1"; }
empreinte() { (cd "$R" && find etc var usr run -type f -exec sha256sum {} + -o -printf '%y %m %p %l\n' | sort | sha256sum); }

# --- Vérification -------------------------------------------------------------

t_verifier_machine_saine() {
  vrai lance verifier.sh
  dit '[bon]      systemd 257'
  dit '[bon]      cgroups v2'
  dit '[bon]      Podman 5.4.2'
  dit '[à savoir] compte binome'
  tait '[bloquant]'
}
t_verifier_sans_systemd() {
  rmdir "$R/run/systemd/system"
  faux lance verifier.sh
  dit '[bloquant] systemd'
}
t_verifier_systemd_trop_vieux() {
  FAUX_SYSTEMD=246 faux lance verifier.sh
  dit '[bloquant] systemd 246'
  dit '247'
}
t_verifier_cgroups_v1() {
  rm "$R/sys/fs/cgroup/cgroup.controllers"
  faux lance verifier.sh
  dit '[bloquant] cgroups v2'
  dit 'systemd.unified_cgroup_hierarchy=1'
}
t_verifier_sans_moteur_donne_le_remede_de_chaque_famille() {
  rm "$R/bin/podman"
  faux lance verifier.sh
  dit '[bloquant] aucun moteur'
  dit 'apt install podman'
  echo 'ID=fedora' > "$R/etc/os-release"
  faux lance verifier.sh
  dit 'dnf install podman'
  printf 'ID=omarchy\nID_LIKE="arch"\n' > "$R/etc/os-release"
  faux lance verifier.sh
  dit 'pacman -S podman'
  echo 'ID=nixos' > "$R/etc/os-release"
  faux lance verifier.sh
  dit 'Fedora : dnf install podman'
}
t_verifier_versions_des_services() {
  vrai lance verifier.sh
  dit '[à savoir] services Compose'
  dit 'Podman 6'
  fausse podman-compose 'echo "podman-compose version 1.6.0"'
  vrai lance verifier.sh
  dit '[bon]      services Compose'
  FAUX_PODMAN=5.3.9 vrai lance verifier.sh
  dit '[à savoir] services Compose'
  fausse podman-compose 'echo "podman-compose version 1.5.0"'
  vrai lance verifier.sh
  dit '[à savoir] services Compose'
  rm "$R/bin/podman-compose"
  fausse podman 'case $1 in --version) echo "podman version 6.0.1" ;; compose) echo "Docker Compose version v5.1" ;; esac'
  vrai lance verifier.sh
  dit '[bon]      services Compose'
}
t_verifier_docker_avec_root_refuse() {
  rm "$R/bin/podman"
  fausse docker 'case "$*" in *SecurityOptions*) echo "[name=seccomp]" ;; *) echo 29.1.0 ;; esac'
  installer_compte
  faux lance verifier.sh
  dit '[bloquant] Docker'
  dit 'sans root'
}
t_verifier_docker_sans_root() {
  rm "$R/bin/podman"
  fausse docker 'case "$*" in *SecurityOptions*) echo "[name=seccomp name=rootless]" ;; compose*) : ;; *) echo ${FAUX_DOCKER:-29.1.0} ;; esac'
  installer_compte
  vrai lance verifier.sh
  dit '[bon]      Docker 29.1.0 sans root'
  dit '[bon]      services Compose'
  FAUX_DOCKER=25.0.1 vrai lance verifier.sh
  dit '[à savoir] services Compose'
}
installer_compte() { # l'état que laisse l'installation, pour le compte
  PATH=$R/bin useradd
  PATH=$R/bin usermod --add-subuids 200000-265535 --add-subgids 200000-265535 binome
  PATH=$R/bin loginctl enable-linger binome
}
t_verifier_sans_uidmap() {
  rm "$R/bin/newuidmap"
  faux lance verifier.sh
  dit '[bloquant] newuidmap'
  dit 'apt install uidmap'
}
t_verifier_espaces_de_noms_coupes() {
  echo 0 > "$R/proc/sys/user/max_user_namespaces"
  faux lance verifier.sh
  dit '[bloquant] espaces de noms'
}
t_verifier_sans_reseau_des_conteneurs() {
  rm "$R/bin/pasta"
  faux lance verifier.sh
  dit '[bloquant] réseau des conteneurs'
  dit 'apt install passt'
}
t_verifier_compte_pret() {
  installer_compte
  vrai lance verifier.sh
  dit '[bon]      compte binome'
  dit '[bon]      plages subuid et subgid'
  dit '[bon]      session permanente'
  dit '[bon]      limites'
}
t_verifier_plages_absentes_ou_trop_courtes() {
  installer_compte
  sed -i '/^binome/d' "$R/etc/subgid"
  faux lance verifier.sh
  dit '[bloquant] plages subuid et subgid'
  echo '990:300000:1000' >> "$R/etc/subgid"
  faux lance verifier.sh
  sed -i '/^990/d' "$R/etc/subgid"
  echo '990:300000:65536' >> "$R/etc/subgid"
  vrai lance verifier.sh
}
t_verifier_compte_trop_puissant() {
  installer_compte
  echo 'binome docker' > "$R/groupes"
  faux lance verifier.sh
  dit '[bloquant] compte binome'
  dit 'docker'
}
t_verifier_controleur_cpu_pas_delegue() {
  FAUX_DELEGUES='memory pids' installer_compte
  faux lance verifier.sh
  dit '[bloquant] limites'
  dit 'cpu'
  dit 'Delegate=cpu memory pids'
}
t_verifier_sans_session() {
  installer_compte
  rm "$R/var/lib/systemd/linger/binome" "$R/run/user/990/bus"
  faux lance verifier.sh
  dit '[bloquant] session permanente'
  dit 'loginctl enable-linger binome'
}
t_verifier_node() {
  FAUX_NODE=18.20.0 vrai lance verifier.sh
  dit '[à savoir] Node.js 18.20.0'
  FAUX_NODE=20.19.1 vrai lance verifier.sh
  dit '[bon]      Node.js 20.19.1'
  FAUX_NODE=22.11.0 vrai lance verifier.sh
  dit '[à savoir] Node.js 22.11.0'
  rm "$R/bin/npm"
  vrai lance verifier.sh
  dit '[à savoir] Node.js et npm'
}
t_verifier_place() {
  FAUX_LIBRE=9000000 vrai lance verifier.sh
  dit '[à savoir] place'
  FAUX_LIBRE=2000000 faux lance verifier.sh
  dit '[bloquant] place'
}
t_verifier_ne_change_rien() {
  local avant
  avant=$(empreinte)
  vrai lance verifier.sh
  vrai [ "$avant" = "$(empreinte)" ]
}

# --- Installation -------------------------------------------------------------

t_installer_tout() {
  vrai installer
  appelle 'useradd --system'
  appelle '--shell'
  ignore 'sudo'
  vrai grep -q '^binome:165536:65536$' "$R/etc/subuid"
  vrai grep -q '^binome:165536:65536$' "$R/etc/subgid"
  appelle 'loginctl enable-linger binome'
  vrai cmp -s "$R/neuf" "$R/usr/local/bin/binome"
  mode 755 /usr/local/bin/binome
  mode 700 /var/lib/binome
  mode 700 /var/lib/binome/projets
  mode 700 /var/lib/binome/coffre
  mode 700 /etc/binome
  mode 600 /etc/binome/coffre.cle
  mode 600 /etc/binome/moteur.env
  vrai grep -q 'XDG_RUNTIME_DIR=/run/user/990$' "$R/etc/systemd/system/binome.service"
  faux grep -q '@UID@' "$R/etc/systemd/system/binome.service"
  appelle 'systemctl daemon-reload'
  appelle 'systemctl enable --quiet binome.service'
  appelle 'systemctl restart binome.service'
}
t_installer_cle_du_coffre() {
  vrai installer
  vrai [ "$(wc -c < "$R/etc/binome/coffre.cle")" = 65 ]
  vrai grep -qxE '[0-9a-f]{64}' "$R/etc/binome/coffre.cle"
  tait "$(cat "$R/etc/binome/coffre.cle")"
  ignore "$(cat "$R/etc/binome/coffre.cle")"
  tait "$(sed -n 's/^BINOME_TOKEN=//p' "$R/etc/binome/moteur.env")"
}
t_installer_deux_fois_ne_change_rien() {
  vrai installer
  local avant
  avant=$(empreinte)
  : > "$R/appels"
  vrai installer
  vrai [ "$avant" = "$(empreinte)" ]
  ignore useradd
  ignore usermod
  ignore 'systemctl restart'
  dit 'déjà'
}
t_installer_garde_une_cle_abimee_mais_le_dit() {
  mkdir -p "$R/etc/binome"
  echo courte > "$R/etc/binome/coffre.cle"
  faux installer
  vrai grep -qx courte "$R/etc/binome/coffre.cle"
  dit 'coffre.cle'
  ignore 'systemctl restart'
}
t_installer_refuse_une_nouvelle_cle_pour_un_ancien_coffre() {
  mkdir -p "$R/var/lib/binome/coffre"
  echo '{}' > "$R/var/lib/binome/coffre/secrets.json"
  faux installer
  faux test -e "$R/etc/binome/coffre.cle"
  dit 'sauvegarde'
}
t_installer_essai_ne_fait_rien() {
  local avant
  avant=$(empreinte)
  vrai installer --essai
  vrai [ "$avant" = "$(empreinte)" ]
  dit 'useradd'
  dit 'systemctl restart binome.service'
  for c in useradd usermod 'loginctl enable' 'systemctl restart' 'systemctl enable' runuser chown; do ignore "$c"; done
}
t_installer_sans_root() {
  FAUX_UID=1000 faux installer
  dit 'relance avec sudo'
  FAUX_UID=1000 vrai installer --essai
  dit 'Sans sudo'
}
t_installer_sans_binaire() {
  faux lance installer.sh
  dit '--binaire'
  faux lance installer.sh --binaire "$R/absent"
  dit 'absent'
  faux lance installer.sh --inconnue
  dit '--inconnue'
}
t_installer_binaire_qui_ne_tourne_pas_ici() {
  vrai installer
  printf '#!/bin/bash\necho "GLIBC_2.99 not found" >&2; exit 1\n' > "$R/neuf"
  : > "$R/appels"
  faux installer
  dit 'GLIBC_2.99'
  vrai grep -q v1 "$R/usr/local/bin/binome"
  ignore 'systemctl restart'
}
t_installer_machine_bloquee() {
  rm "$R/bin/newuidmap"
  faux installer
  ignore useradd
  dit '[bloquant]'
}
t_installer_compte_existant_trop_puissant() {
  installer_compte
  echo 'binome sudo' > "$R/groupes"
  faux installer
  faux test -e "$R/usr/local/bin/binome"
}
t_installer_mise_a_jour() {
  vrai installer
  binaire neuf v2
  vrai installer
  vrai grep -q v2 "$R/usr/local/bin/binome"
  vrai grep -q v1 "$R/usr/local/lib/binome/binome.precedent"
}
t_installer_mise_a_jour_ratee_revient() {
  local marque
  for marque in CASSE PLANTE; do
    vrai installer
    binaire neuf $marque
    faux installer
    vrai grep -q v1 "$R/usr/local/bin/binome"
    vrai test -e "$R/lance"
    dit 'ancien binaire'
    dit 'journalctl -u binome'
    # systemd a renoncé : inutile d'attendre une réponse de la nouvelle version.
    [ $marque = CASSE ] || vrai [ "$(grep -c '^curl' "$R/appels")" = 1 ]
    : > "$R/appels"
    binaire neuf v1
    vrai installer
    : > "$R/appels"
  done
}
t_installer_unite_changee_revient_aussi() {
  vrai installer
  echo '# ancienne' >> "$R/etc/systemd/system/binome.service"
  binaire neuf CASSE
  faux installer
  vrai grep -q '# ancienne' "$R/etc/systemd/system/binome.service"
}
t_installer_premiere_fois_ratee_ne_laisse_pas_tourner() {
  binaire neuf CASSE
  faux installer
  faux test -e "$R/lance"
  dit 'journalctl -u binome'
}
t_installer_garde_les_reglages() {
  vrai installer
  echo 'BINOME_PORT=8080' > "$R/etc/binome/moteur.env"
  binaire neuf v2
  vrai installer
  vrai grep -qx 'BINOME_PORT=8080' "$R/etc/binome/moteur.env"
  appelle 'http://127.0.0.1:8080/'
}
t_installer_adresse() {
  faux lance installer.sh --adresse
  vrai installer
  vrai lance installer.sh --adresse
  dit "http://127.0.0.1:7070/#token=$(sed -n 's/^BINOME_TOKEN=//p' "$R/etc/binome/moteur.env")"
}
t_installer_associer() {
  faux lance installer.sh --associer
  dit "n'est pas installé"
  vrai installer
  dit 'binome serveur --associer'
  tait 'installer.sh --adresse'
  local jeton
  jeton=$(sed -n 's/^BINOME_TOKEN=//p' "$R/etc/binome/moteur.env")
  sed -i 's/^BINOME_PORT=.*/BINOME_PORT=8080/' "$R/etc/binome/moteur.env"
  : > "$R/appels"
  vrai lance installer.sh --associer
  dit "associe: associer port=8080 jeton=$jeton dossier=/"
  # Avec les droits du compte, et sans que le jeton se lise dans la liste des processus.
  appelle 'runuser -u binome --'
  ignore "$jeton"
  vrai lance installer.sh --associer --mode certificat --nom 10.0.0.2
  dit 'associe: associer --mode certificat --nom 10.0.0.2 port=8080'
  FAUX_ASSOCIER=3 faux lance installer.sh --associer
  FAUX_UID=1000 faux lance installer.sh --associer
  dit 'relance avec sudo'
}
# Le compte de service écrit dans son dossier : root n'y suit jamais ses liens.
t_installer_ne_change_pas_les_droits_a_travers_un_lien() {
  vrai installer
  binaire neuf v2
  vrai installer
  faux grep -E '^chown .*(projets|coffre)' "$R/appels"
  appelle 'runuser -u binome -- mkdir -p'
}

# --- Worker -------------------------------------------------------------------

t_worker_s_installe() {
  vrai worker 'https://a.b#code' --coeurs 4
  # Avec les droits du compte et sa session, que Podman demande.
  dit "connecte: https://a.b#code --coeurs 4 --worker maison=/var/lib/binome session=/run/user/990 dossier=/"
  appelle 'runuser -u binome --'
  vrai grep -q '^binome:165536:65536$' "$R/etc/subuid"
  appelle 'loginctl enable-linger binome'
  mode 700 /var/lib/binome
  vrai cmp -s "$R/neuf" "$R/usr/local/bin/binome"
  vrai grep -q 'XDG_RUNTIME_DIR=/run/user/990$' "$R/etc/systemd/system/binome-worker.service"
  appelle 'systemctl enable --quiet binome-worker.service'
  appelle 'systemctl restart binome-worker.service'
  ignore curl
  dit 'Ce worker tourne'
  # Rien de ce qui fait un serveur.
  for f in etc/binome etc/systemd/system/binome.service var/lib/binome/projets var/lib/binome/coffre; do
    faux test -e "$R/$f"
  done
}
t_worker_se_passe_de_ce_qui_sert_au_serveur() {
  rm "$R/bin/curl" "$R/bin/npm"
  vrai worker 'https://a.b#code'
  tait 'Node.js'
  tait 'Compose'
}
t_worker_demande_un_podman_recent() {
  FAUX_PODMAN=4.9.3 faux worker 'https://a.b#code'
  dit '[bloquant] Podman 4.9.3'
  dit 'Debian 13'
  ignore useradd
  # Un serveur s'en contente.
  FAUX_PODMAN=4.9.3 vrai lance verifier.sh --machine
}
t_worker_avec_docker() {
  rm "$R/bin/podman"
  fausse docker 'case "$*" in *SecurityOptions*) echo "[name=rootless]" ;; compose*) : ;; *) echo ${FAUX_DOCKER:-29.1.0} ;; esac'
  FAUX_DOCKER=25.0.1 faux worker 'https://a.b#code'
  dit '[bloquant] Docker 25.0.1'
  vrai worker 'https://a.b#code'
}
t_worker_se_met_a_jour_sans_invitation() {
  faux worker
  dit 'Ajouter un worker'
  vrai worker 'https://a.b#code'
  inscrit
  local avant
  avant=$(empreinte)
  : > "$R/appels"
  vrai worker
  vrai [ "$avant" = "$(empreinte)" ]
  ignore 'systemctl restart'
  binaire neuf v2
  vrai worker
  tait 'connecte:'
  vrai grep -q v2 "$R/usr/local/bin/binome"
  binaire neuf PLANTE
  faux worker
  vrai grep -q v2 "$R/usr/local/bin/binome"
  dit 'journalctl -u binome-worker'
}
t_worker_non_inscrit_ne_change_rien() {
  FAUX_CONNECTER=78 faux worker 'https://a.b#code'
  faux test -e "$R/usr/local/bin/binome"
  faux test -e "$R/etc/systemd/system/binome-worker.service"
  ignore 'systemctl enable'
  dit "n'est pas inscrit"
  vrai worker 'https://a.b#code'
  binaire neuf v2
  : > "$R/appels"
  FAUX_CONNECTER=1 faux worker 'https://c.d#code'
  vrai grep -q v1 "$R/usr/local/bin/binome"
  # Arrêté le temps de l'essai, il reprend avec son ancien serveur.
  vrai test -e "$R/lance"
  vrai worker 'https://c.d#code'
  appelle 'systemctl stop binome-worker.service'
  vrai test -e "$R/lance"
}
t_worker_ou_serveur_mais_pas_les_deux() {
  vrai installer
  faux worker 'https://a.b#code'
  dit 'déjà un serveur'
  vrai lance retirer.sh
  vrai worker 'https://a.b#code'
  faux installer
  dit 'déjà un worker'
}
t_worker_essai_ne_fait_rien() {
  local avant
  avant=$(empreinte)
  vrai installer --essai --worker 'https://a.b#code'
  vrai [ "$avant" = "$(empreinte)" ]
  dit 'inscrire ce worker'
  dit 'systemctl restart binome-worker.service'
  tait 'coffre'
  ignore runuser
}
t_worker_se_retire() {
  vrai worker 'https://a.b#code'
  inscrit
  vrai lance retirer.sh --essai
  vrai test -e "$R/etc/systemd/system/binome-worker.service"
  dit 'Essai seulement'
  vrai lance retirer.sh
  faux test -e "$R/etc/systemd/system/binome-worker.service"
  faux test -e "$R/usr/local/bin/binome"
  vrai test -e "$R/var/lib/binome/Binome/connecteur/machine.json"
  dit 'Machines'
  tait 'coffre'
  vrai lance retirer.sh --effacer-donnees-et-cle
  faux test -e "$R/var/lib/binome"
}

# --- Retrait ------------------------------------------------------------------

t_retirer_garde_les_donnees() {
  vrai installer
  echo travail > "$R/var/lib/binome/projets/x"
  vrai lance retirer.sh
  faux test -e "$R/usr/local/bin/binome"
  faux test -e "$R/usr/local/lib/binome"
  faux test -e "$R/etc/systemd/system/binome.service"
  vrai test -e "$R/var/lib/binome/projets/x"
  vrai test -e "$R/etc/binome/coffre.cle"
  ignore userdel
  appelle 'loginctl disable-linger binome'
  dit '/etc/binome/coffre.cle'
  vrai lance retirer.sh
  local cle
  cle=$(cat "$R/etc/binome/coffre.cle")
  vrai installer
  vrai [ "$cle" = "$(cat "$R/etc/binome/coffre.cle")" ]
}
t_retirer_tout() {
  vrai installer
  vrai lance retirer.sh --effacer-donnees-et-cle
  faux test -e "$R/var/lib/binome"
  faux test -e "$R/etc/binome"
  appelle 'userdel binome'
  vrai lance retirer.sh --effacer-donnees-et-cle
}
t_retirer_essai() {
  vrai installer
  : > "$R/appels"
  local avant
  avant=$(empreinte)
  vrai lance retirer.sh --essai --effacer-donnees-et-cle
  vrai [ "$avant" = "$(empreinte)" ]
  ignore 'systemctl disable'
  dit '/var/lib/binome'
}
t_retirer_sans_root() {
  FAUX_UID=1000 faux lance retirer.sh
  faux lance retirer.sh --inconnue
}

# --- Paquets ------------------------------------------------------------------

# Une machine sans Podman, dont le seul gestionnaire de paquets est celui-là.
sans_rien() { # sans_rien <gestionnaire>
  rm -f "$R"/bin/{podman,newuidmap,newgidmap,pasta,node,npm,curl}
  fausse "$1" ':'
}
t_paquets_deja_la() {
  mkdir -p "$R/usr/lib/systemd/user"
  : > "$R/usr/lib/systemd/user/dbus.socket"
  fausse apt-get ':'
  vrai lance dependances.sh
  dit 'rien à installer'
  ignore apt-get
  # Un PC relié n'a pas besoin de Node.js, un serveur oui.
  rm "$R/bin/npm"
  vrai lance dependances.sh --pc
  ignore apt-get
  vrai lance dependances.sh
  appelle 'install -y -q --no-install-recommends curl nodejs npm'
}
t_paquets_debian() {
  sans_rien apt-get
  fausse apt-cache 'printf "podman:\n  Candidate: %s\n" "${FAUX_CANDIDAT:-5.4.2+ds1-2}"'
  vrai lance dependances.sh
  appelle 'Lock::Timeout=300 update'
  appelle 'install -y -q podman uidmap passt dbus-user-session'
  : > "$R/appels"
  FAUX_CANDIDAT=4.9.3+ds1-1ubuntu0.2 vrai lance dependances.sh --pc
  appelle 'podman uidmap passt slirp4netns dbus-user-session'
  ignore nodejs
}
t_paquets_autres_distributions() {
  sans_rien dnf
  vrai lance dependances.sh
  appelle 'dnf install -y podman shadow-utils passt curl nodejs-npm'
  printf 'ID="almalinux"\nID_LIKE="rhel centos fedora"\n' > "$R/etc/os-release"
  vrai lance dependances.sh
  appelle 'passt curl npm'
  rm "$R/bin/dnf"
  fausse pacman ':'
  vrai lance dependances.sh --pc
  grep -qxF 'pacman -S --needed --noconfirm podman shadow passt' "$R/appels" || rate 'pacman'
  rm "$R/bin/pacman"
  fausse zypper ':'
  vrai lance dependances.sh
  appelle 'install podman shadow passt curl nodejs-default npm-default'
  rm "$R/bin/zypper"
  faux lance dependances.sh
  dit 'distribution inconnue'
}
t_paquets_essai_et_refus() {
  sans_rien pacman
  FAUX_UID=1000 vrai lance dependances.sh --essai --pc
  dit 'sudo pacman -S'
  ignore pacman
  FAUX_UID=1000 faux lance dependances.sh --pc
  dit 'sudo'
  ignore pacman
  # Un Arch pas à jour : un serveur se met à jour, un PC attend son humain.
  fausse pacman '[ "$1" = -Syu ]'
  fausse uname 'echo 7.3.8-arch1'
  faux lance dependances.sh --pc
  dit 'sudo pacman -Syu'
  ignore 'pacman -Syu'
  faux lance dependances.sh
  appelle 'pacman -Syu --needed --noconfirm podman shadow passt curl nodejs npm'
  dit 'redémarre-le'
  mkdir -p "$R/usr/lib/modules/7.3.8-arch1"
  vrai lance dependances.sh
  : > "$R/run/ostree-booted"
  faux lance dependances.sh
  dit 'rpm-ostree install'
}
t_installer_avec_les_paquets() {
  sans_rien apt-get
  faux installer
  # Les paquets d'abord : la machine ne convient qu'ensuite.
  fausse apt-get 'case "$*" in *podman*) for o in newuidmap newgidmap pasta; do ln -sf nologin "$R/bin/$o"; done
      printf "#!/bin/bash\\necho podman version 5.4.2\\n" > "$R/bin/podman"; chmod +x "$R/bin/podman" ;;
      *curl*) ln -sf nologin "$R/bin/curl" ;; esac'
  vrai installer --paquets --essai
  dit 'sudo apt-get'
  faux test -e "$R/usr/local/bin/binome"
  vrai installer --paquets
  vrai test -e "$R/usr/local/bin/binome"
  dit 'sudo binome serveur --associer'
}

# --- La machine neuve ---------------------------------------------------------

publie() { # une version publiée, où « serveur » dit ce qu'il reçoit
  D=$R/depot/${1:-latest/download}
  mkdir -p "$D"
  printf '#!/bin/bash\necho "lance : $*"\n[ -z "$(cat)" ] || echo "a lu le script"\n' > "$D/binome-linux-x86_64"
  (cd "$D" && sha256sum binome-linux-x86_64 > SHA256SUMS)
  ln -sf "$(PATH=/usr/bin:/bin command -v sha256sum)" "$R/bin/sha256sum"
  fausse uname 'case $1 in -s) echo Linux ;; *) echo "${FAUX_CPU:-x86_64}" ;; esac'
  fausse curl 'while [ $# -gt 1 ]; do [ "$1" != -o ] || o=$2; shift; done; cp "$1" "$o"'
}
neuve() { # comme « curl … | sudo bash -s -- … »
  PATH=$R/bin BINOME_DEPOT=$R/depot bash -s -- "$@" < "$ICI/setup.sh" > "$R/sortie" 2>&1
}
t_setup() {
  publie
  vrai neuve
  dit 'lance : serveur --paquets'
  tait 'a lu le script'
  FAUX_UID=1000 vrai neuve --essai
  dit 'lance : serveur --paquets --essai'
  faux neuve --version v0.2.0
  dit 'impossible de prendre'
  publie download/v0.2.0
  vrai neuve --version 0.2.0
  rm "$R/bin/curl"
  faux neuve
  dit 'curl ou wget'
  fausse wget 'cp "$4" "$3"'
  vrai neuve
}
t_setup_refuse() {
  publie
  FAUX_UID=1000 faux neuve
  dit 'sudo bash'
  FAUX_CPU=riscv64 faux neuve
  dit 'riscv64'
  FAUX_CPU=aarch64 faux neuve
  faux neuve --inconnue
  echo '# autre' >> "$D/binome-linux-x86_64"
  faux neuve
  dit 'est pas celui qui est publié'
  tait 'lance :'
  : > "$D/SHA256SUMS"
  faux neuve
  dit "l'empreinte"
  tait 'lance :'
}

# --- Le service ---------------------------------------------------------------

t_service_contrat() {
  local u=$ICI/binome.service w=$ICI/binome-worker.service l
  for l in User=binome 'ExecStart=/usr/local/bin/binome connecter' 'ExecStop=-/usr/local/bin/binome connecter --eteindre' \
    RestartPreventExitStatus=78 Restart=on-failure WantedBy=multi-user.target; do
    grep -qxF -- "$l" "$w" || rate "l'unité du worker devrait avoir « $l »"
  done
  # Le même durcissement, sauf ce qui casse Podman.
  vrai [ "$(grep -E '^(Protect|Inaccessible|Private|NoNew|Restrict|Capab)' "$u")" = "$(grep -E '^(Protect|Inaccessible|Private|NoNew|Restrict|Capab)' "$w")" ]
  for l in User=binome 'LoadCredential=coffre-cle:/etc/binome/coffre.cle' Environment=BINOME_TROUSSEAU=fichier \
    Environment=BINOME_COFFRE=/var/lib/binome/coffre/secrets.json Environment=BINOME_DATA=/var/lib/binome/projets \
    "ExecStopPost=-/bin/sh -c 'podman ps -aq --filter label=fr.binome.projet | xargs -r podman rm -f'" \
    Restart=on-failure StandardOutput=null WantedBy=multi-user.target; do
    grep -qxF -- "$l" "$u" || rate "l'unité devrait avoir « $l »"
  done
  vrai grep -q '^StartLimitBurst=' "$u"
  # Ces options cassent Podman sans root (docs/installation-serveur.md).
  faux grep -E '^(NoNewPrivileges|RestrictNamespaces|RestrictSUIDSGID|PrivateTmp|PrivateUsers|DynamicUser|ProtectKernelTunables|ProtectHome)=' "$u"
}
gvisor() { # lance barriere.sh ; FAUX_EMPREINTE=non : un autre fichier que le bon
  fausse uname 'echo "${FAUX_PROCESSEUR:-x86_64}"'
  fausse curl 'while [ "$1" != --output ]; do shift; done; [ -z "${FAUX_COUPE:-}" ] && echo archive > "$2"'
  fausse zstd :
  fausse sha512sum 'cat > "$R/attendu"; [ "${FAUX_EMPREINTE:-oui}" = oui ]'
  fausse tar 'while [ "$1" != -C ]; do shift; done; mkdir "$2/gvisor-bin"; echo neuf > "$2/runsc"; echo neuf > "$2/gvisor-bin/x"'
  PATH=$R/bin BINOME_RACINE=$R bash "$ICI/barriere.sh" "$@" > "$R/sortie" 2>&1
}
t_barriere_installe_et_met_a_jour() {
  local b=$R/usr/local/bin
  mkdir -p "$b/gvisor-bin"; echo vieux > "$b/gvisor-bin/y"; echo vieux > "$b/runsc"
  vrai gvisor
  vrai [ "$(cat "$b/runsc")$(cat "$b/gvisor-bin/x")" = neufneuf ]
  faux [ -e "$b/gvisor-bin/y" ]
  vrai grep -q '^curl .*https://.*/20[0-9.]*/x86_64/gvisor.tar.zstd$' "$R/appels"
  vrai grep -q '^4f1d' "$R/attendu"
  vrai [ -z "$(find "$b" -name '.gvisor*')" ]
  FAUX_PROCESSEUR=aarch64 gvisor || rate "gVisor existe pour aarch64"
  vrai grep -q '^818a' "$R/attendu"
}
t_barriere_ne_pose_rien_de_douteux() {
  local b=$R/usr/local/bin cas
  echo vieux > "$b/runsc"
  for cas in FAUX_EMPREINTE=non FAUX_COUPE=1 FAUX_PROCESSEUR=riscv64 FAUX_UID=1000; do
    (export "${cas?}"; gvisor) && rate "$cas aurait dû être refusé"
    vrai [ "$(cat "$b/runsc")" = vieux ]
    vrai [ -z "$(find "$b" -name '.gvisor*')" ]
  done
}
t_barriere_essai_et_retrait() {
  local b=$R/usr/local/bin
  FAUX_UID=1000 gvisor --essai || rate "l'essai se fait sans sudo"
  faux [ -e "$b/runsc" ]
  faux grep -q '^curl' "$R/appels"
  gvisor || rate "installation"
  : > "$b/binome"
  vrai gvisor --retirer
  faux [ -e "$b/runsc" ]
  faux [ -e "$b/gvisor-bin" ]
  vrai [ -e "$b/binome" ]
}
t_shellcheck() {
  command -v shellcheck > /dev/null || { echo '    (shellcheck absent : passé)'; return; }
  vrai shellcheck -x -P "$ICI" "$ICI"/*.sh "$ICI"/tests/*.sh
}

for t in $(declare -F | awk '$3 ~ /^t_/ { print $3 }'); do
  [[ $t == *$MOTIF* ]] || continue
  RATE=0
  machine "$t"
  : > "$R/sortie"
  "$t"
  FAITS=$((FAITS + 1))
  if [ $RATE = 0 ]; then echo "bon  ${t#t_}"; else echo "RATÉ ${t#t_}"; RATES=$((RATES + 1)); fi
done
echo "$FAITS essais, $RATES ratés"
[ $RATES = 0 ] && [ $FAITS -gt 0 ]
