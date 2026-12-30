#!/usr/bin/env bash
# Mémoire des mutants déjà tués, d'un envoi à l'autre d'une même PR (ci.yml).
#
# `cargo mutants --iterate` reconnaît un mutant à son fichier, sa ligne, sa
# colonne et sa description : il sauterait un mutant dont la fonction a changé
# sans bouger, et remuterait tout ce qui se décale. Ici, un mutant tué est
# retenu par une empreinte du texte entier de sa fonction et de sa place
# dedans ; --iterate ne reçoit que la liste de ceux qui valent encore.
#
#   trier <plan> < liste.json   écrit <plan>/cles.tsv et previously_caught.txt
#                               d'après <plan>/tues.txt et, s'il existe,
#                               <plan>/emballage.txt (emballage.py) ; affiche
#                               combien de mutants il reste
#   lots <nombre>               affiche la liste JSON des lots pour ce nombre
#   retenir <plan> <lots>       ajoute à <plan>/tues.txt ce que les lots ont tué
#   nuit <machine> <machines> <jour>
#                               affiche la tranche (« 17/192 ») d'une machine
set -euo pipefail

PAR_LOT=20
LOTS_MAX=${LOTS_MAX:-16}
# 22 000 mutants, 16 machines, deux minutes par mutant et six heures au plus.
NUITS=12

trier() {
  local plan=$1 fichier debut fin place nom texte
  touch "$plan/tues.txt"
  # Hors d'une fonction (une constante), c'est tout le fichier qui compte.
  jq -r '.[] | (.function.span // {start: {line: 1}, end: {line: "$"}}) as $f
    | [.file, $f.start.line, $f.end.line,
       "\(.span.start.line - $f.start.line):\(.span.start.column)", .name] | @tsv' |
    while IFS=$'\t' read -r fichier debut fin place nom; do
      texte=$(sed -n "${debut},${fin}p" -- "$fichier")
      # La description, sans « fichier:ligne:colonne: ».
      printf '%s\t%s\n' "$(printf '%s\n' "$fichier" "$place" "${nom#*:*:*: }" "$texte" | sha256sum | cut -d' ' -f1)" "$nom"
    done > "$plan/cles.tsv"
  # Deux mutants de même empreinte sont indiscernables : jamais sautés.
  awk -F'\t' 'FILENAME == ARGV[1] { tue[$1]; next }
    { vus[$1]++; nom[$1] = $2 }
    END { for (c in vus) if (vus[c] == 1 && c in tue) print nom[c] }' \
    "$plan/tues.txt" "$plan/cles.tsv" > "$plan/sautes.txt"
  # Ceux-là ne sont pas tués : ils ne vont pas dans la mémoire.
  if [ -f "$plan/emballage.txt" ]; then cat "$plan/emballage.txt" >> "$plan/sautes.txt"; fi
  sort -u "$plan/sautes.txt" > "$plan/previously_caught.txt"
  echo $(($(wc -l < "$plan/cles.tsv") - $(wc -l < "$plan/previously_caught.txt")))
}

lots() {
  local n=$((($1 + PAR_LOT - 1) / PAR_LOT))
  jq -nc --argjson n $((n < LOTS_MAX ? n : LOTS_MAX)) '[range($n)]'
}

# Tués, ou qui ne compilent pas. Ni les survivants, ni les délais dépassés.
retenir() {
  local plan=$1 lots=$2
  find "$lots" -type f \( -name caught.txt -o -name unviable.txt \) -exec cat {} + |
    awk -F'\t' 'FILENAME == "-" { tue[$0]; next } $2 in tue { print $1 }' - "$plan/cles.tsv" |
    sort -u - "$plan/tues.txt" -o "$plan/tues.txt"
}

nuit() {
  local machine=$1 machines=$2 jour=$3
  echo "$((jour % NUITS * machines + machine))/$((NUITS * machines))"
}

"$@"
