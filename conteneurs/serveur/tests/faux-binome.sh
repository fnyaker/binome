#!/bin/bash
# Un faux Binome, pour essayer son conteneur sans le compiler.
echo "faux $* ; port=$BINOME_PORT jeton=$(printf %s "$BINOME_TOKEN" | sha256sum | cut -c1-8) compte=$(id -un)"
if [ "${1:-}" = --no-open ]; then
  sha256sum "$CREDENTIALS_DIRECTORY/coffre-cle" > "$BINOME_COFFRE.essai"
  exec python3 -m http.server --bind 127.0.0.1 "$BINOME_PORT" --directory "$BINOME_DATA"
fi
