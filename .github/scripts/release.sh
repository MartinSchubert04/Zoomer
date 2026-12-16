#!/usr/bin/env bash
# Sube archivos al Release del tag actual, creandolo si todavia no existe, y lo marca como el
# ultimo: las Zoomer instaladas buscan releases/latest/download/latest.json.
#
#   bash .github/scripts/release.sh 0.2.0 zoomer.exe latest.json
set -euo pipefail

V="$1"
shift
TAG="$GITHUB_REF_NAME"

cat > notas.md <<NOTAS
**Windows:** bajá \`zoomer.exe\` y abrilo. Se copia solo a \`%LOCALAPPDATA%\Programs\Zoomer\`, queda en la bandeja y arranca con Windows. No pide permisos de administrador.

Si ya tenés Zoomer, no hace falta: se actualiza sola apenas sale una versión nueva (o con **Check for updates now** en el menú de la bandeja).
NOTAS

if ! gh release view "$TAG" >/dev/null 2>&1; then
  gh release create "$TAG" --title "Zoomer $V" --notes-file notas.md --latest || gh release view "$TAG" >/dev/null
fi
gh release upload "$TAG" "$@" --clobber
