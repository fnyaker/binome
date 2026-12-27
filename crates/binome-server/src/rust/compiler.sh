# Compile le projet Cargo du dossier courant (monté en lecture seule) vers WASM.
#   compiler.sh <prendre|compiler> [vider]
# « prendre » télécharge ses dépendances ; « compiler » se passe de réseau, écrit
# sur sa sortie ce que dit Cargo puis le module, en base64. Tout ce qui se garde
# d'une fois à l'autre est dans $HOME.
set -eu
export CARGO_TARGET_DIR="$HOME/cible" CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
if [ "${2:-}" = vider ]; then
  rm -rf "$HOME/cible" "$HOME/.cargo/registry"
fi
rm -rf "$HOME/source"
cp -R . "$HOME/source"
cd "$HOME/source"
if [ "$1" = prendre ]; then
  exec cargo fetch --target wasm32-unknown-unknown
fi
cargo build --release --offline --target wasm32-unknown-unknown --message-format=json
printf '\n{"module":"'
base64 < "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/module.wasm" | tr -d '\n'
printf '"}\n'
