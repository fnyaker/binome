#!/usr/bin/env bash
# Publie les paquets construits, puis le catalogue qui les annonce (LISEZ-MOI.md).
# Usage : publier.sh <plan.json> <dossier des builds>
#   plan.json : ce que rend « suivre.mjs plan » ; builds : <builds>/build-<appli>/,
#   avec essaye.sha256, la somme du paquet qui a passé l'essai dans Binome.
# GITHUB_REPOSITORY et GH_TOKEN disent où, et avec quel droit. N'exécute rien de ce
# qui vient des builds : le paquet est refait ici, d'après la recette du dépôt.
set -euo pipefail

ici=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
non() { echo "publier.sh : $*" >&2; exit 1; }
[ $# -eq 2 ] || non "usage : publier.sh <plan.json> <dossier des builds>"
etiquette=plugins
base=${GITHUB_SERVER_URL:-https://github.com}/$GITHUB_REPOSITORY/releases/download/$etiquette
gerer() { gh release "$1" "$etiquette" --repo "$GITHUB_REPOSITORY" "${@:2}"; }

travail=$(mktemp -d)
trap 'rm -rf "$travail"' EXIT
plan=$travail/plan.txt
node -e 'for (const p of JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))) console.log(p.appli, p.version, p.commit, p.paquet)' "$1" >"$plan"

paquets=()
while read -r appli version commit paquet; do
  build=$2/build-$appli
  # Sa construction ou son essai a échoué : les autres sortent quand même.
  [ -d "$build" ] || { echo "$appli : pas de build, rien à publier." >&2; continue; }
  node "$ici/suivre.mjs" poser "$appli" "$version" "$commit"
  "$ici/emballer.sh" "$appli" "$build" "$travail/$paquet"
  (cd "$travail" && echo "$(cut -d' ' -f1 "$build/essaye.sha256")  $paquet" | sha256sum --check --quiet) ||
    non "$paquet n'est pas celui qui a été essayé."
  paquets+=("$travail/$paquet")
done <"$plan"
[ ${#paquets[@]} -gt 0 ] || non "Aucun paquet à publier."

# Prerelease, jamais « latest » : Binome lit la dernière release pour sa propre version.
gerer view >/dev/null 2>&1 || gerer create --prerelease --latest=false --title "Plugins proposés par Binome" \
  --notes "Les paquets que Binome télécharge, et leur catalogue. Écrit par .github/workflows/plugins.yml ; ce n'est pas une version de Binome."

la=$(gerer view --json assets --jq '.assets[].name')
for f in "${paquets[@]}"; do
  if grep -qxF "$(basename "$f")" <<<"$la"; then
    # Un paquet publié ne change jamais : un passage coupé avant le catalogue l'a laissé là.
    gerer download --pattern "$(basename "$f")" --output "$f" --clobber
  else
    gerer upload "$f"
  fi
done

# En dernier : tant que le catalogue n'est pas là, personne ne voit les paquets.
node "$ici/cataloguer.mjs" "$base" "${paquets[@]}" >"$travail/neuf.json"
node "$ici/suivre.mjs" fusionner "$base" "$travail/neuf.json" >"$travail/catalogue.json"
gerer upload "$travail/catalogue.json" --clobber
echo "Publié : $(printf '%s ' "${paquets[@]##*/}")"
