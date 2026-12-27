# Compile le projet Cargo du dossier courant (monté en lecture seule).
#   compiler.sh <prendre|compiler> <carte|programme> [vider]
# Une « carte » donne un module WASM, un « programme » s'exécute dans cette image.
# « prendre » télécharge ses dépendances ; « compiler » se passe de réseau, écrit
# sur sa sortie ce que dit Cargo puis le module, en base64. Tout ce qui se garde
# d'une fois à l'autre est dans $HOME.
set -eu
export CARGO_TARGET_DIR="$HOME/cible" CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
if [ "${3:-}" = vider ]; then
  rm -rf "$HOME/cible" "$HOME/.cargo/registry"
fi
case "$2" in
  carte) cible=wasm32-unknown-unknown fait=module.wasm ;;
  *) cible=$(rustc -vV | sed -n 's/^host: //p') fait=module ;;
esac
rm -rf "$HOME/source"
cp -R . "$HOME/source"
cd "$HOME/source"
if [ "$1" = prendre ]; then
  exec cargo fetch --target "$cible"
fi
cargo build --release --offline --target "$cible" --message-format=json
printf '\n{"module":"'
base64 < "$CARGO_TARGET_DIR/$cible/release/$fait" | tr -d '\n'
printf '"}\n'
