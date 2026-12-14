#!/usr/bin/env bash
# Writes ui/js/flat-icons.js from the interface's own icons in assets/icons/flat: each has the
# shape in the text's colour and, where there is one, the part in the accent colour.
#
#     bash launcher/tools/flat-icons.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
{
  echo "// ClassicOMSI's own icons, [shape, accent], on a 24 x 24 grid. Made by"
  echo "// launcher/tools/flat-icons.sh from assets/icons/flat."
  echo "export const ICONS = {"
  for file in assets/icons/flat/*.svg; do
    sed -E "s|.*<path d=\"([^\"]*)\"/>(<path class=\"accent\" d=\"([^\"]*)\"/>)?</svg>|  $(basename "$file" .svg): ['\1', '\3'],|" "$file"
  done
  echo "};"
} > launcher/ui/js/flat-icons.js
