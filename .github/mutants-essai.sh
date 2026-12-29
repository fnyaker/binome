#!/usr/bin/env bash
# Essai de mutants.sh : une petite source, une liste de mutants écrite à la
# main (le format de `cargo mutants --list --json`), aucun outil Rust.
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/mutants.sh
dossier=$(mktemp -d)
trap 'rm -rf "$dossier"' EXIT
cd "$dossier"

egal() { # <ce qui est vérifié> <attendu> <obtenu>
  [ "$2" = "$3" ] || { printf 'ÉCHEC : %s\n  attendu : %s\n  obtenu  : %s\n' "$1" "$2" "$3"; exit 1; }
  echo "ok : $1"
}
# mutant <ligne du mutant> <description> <début de la fonction> <fin>
mutant() {
  jq -n --argjson l "$1" --arg d "$2" --argjson a "$3" --argjson b "$4" '{
    file: "a.rs", name: "a.rs:\($l):5: \($d)", span: {start: {line: $l, column: 5}},
    function: {span: {start: {line: $a}, end: {line: $b}}}}'
}
liste() { { mutant "$1" "replace f -> bool with true" "$(($1 - 1))" "$(($1 + 1))"
            mutant "$2" "replace g -> bool with true" "$(($2 - 1))" "$(($2 + 1))"; } | jq -s . > liste.json; }

# Premier envoi : rien n'est connu, tout est à muter.
printf 'fn f() -> bool {\n    x()\n}\nfn g() -> bool {\n    y()\n}\n' > a.rs
liste 2 5
mkdir plan
egal "premier envoi : tout est à muter" 2 "$("$script" trier plan < liste.json)"

# f est tué, g survit, et un lot annulé n'a rien rendu.
mkdir -p lots/mutants-0 lots/mutants-1
echo "a.rs:2:5: replace f -> bool with true" > lots/mutants-0/caught.txt
echo "a.rs:5:5: replace g -> bool with true" > lots/mutants-0/missed.txt
"$script" retenir plan lots
egal "un seul mutant retenu comme tué" 1 "$(wc -l < plan/tues.txt)"

# Du texte ajouté plus haut décale les lignes : f reste tué.
{ echo "// un commentaire"; cat a.rs; } > b.rs && mv b.rs a.rs
liste 3 6
egal "lignes décalées : seul le survivant reste" 1 "$("$script" trier plan < liste.json)"
egal "le tué est nommé à sa nouvelle place" "a.rs:3:5: replace f -> bool with true" "$(cat plan/previously_caught.txt)"

# Le corps de f change sans que rien ne bouge : --iterate seul le sauterait.
sed -i 's/x()/z()/' a.rs
egal "fonction modifiée : remutée" 2 "$("$script" trier plan < liste.json)"

# Un envoi où rien de neuf n'est tué garde ce qui était déjà su.
rm -r lots && mkdir lots
"$script" retenir plan lots
sed -i 's/z()/x()/' a.rs
egal "fonction remise comme avant : toujours tuée" 1 "$("$script" trier plan < liste.json)"

# Deux mutants que rien ne distingue ne sont jamais sautés.
jq '[.[0], .[0]]' liste.json > double.json
egal "jumeaux : remutés tous les deux" 2 "$("$script" trier plan < double.json)"

# Un mutant dont seul l'emballage du texte a changé se saute, sans passer pour tué.
cp plan/tues.txt avant.txt
echo "a.rs:6:5: replace g -> bool with true" > plan/emballage.txt
egal "emballage : le survivant de g se saute aussi" 0 "$("$script" trier plan < liste.json)"
"$script" retenir plan lots
egal "emballage : rien de plus n'est retenu comme tué" "$(cat avant.txt)" "$(cat plan/tues.txt)"

egal "aucun mutant : aucune machine" "[]" "$("$script" lots 0)"
egal "20 mutants : une machine" "[0]" "$("$script" lots 20)"
egal "21 mutants : deux machines" "[0,1]" "$("$script" lots 21)"
egal "beaucoup de mutants : 16 machines" 16 "$("$script" lots 4404 | jq length)"
egal "limite donnée : 20 machines" 20 "$(LOTS_MAX=20 "$script" lots 4404 | jq length)"

# La nuit : tout Binome en douze nuits, une tranche par machine.
egal "première nuit, première machine" 0/192 "$("$script" nuit 0 16 0)"
egal "la nuit suivante prend la suite" 17/192 "$("$script" nuit 1 16 1)"
egal "douze nuits plus tard, on recommence" 5/192 "$("$script" nuit 5 16 24)"
egal "douze nuits passent chaque tranche une fois" 192 "$(for j in $(seq 100 111); do for m in $(seq 0 15); do "$script" nuit "$m" 16 "$j"; done; done | sort -u | wc -l)"
