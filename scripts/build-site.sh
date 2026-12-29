#!/bin/bash
# Assembles the project site (https://kombuchelada.github.io/klatch/) into build/site:
# everything under site/, plus the pictures it uses. The Pages workflow deploys the result. To
# look at it locally: python3 -m http.server --bind 127.0.0.1 8000 --directory build/site
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/build/site"
rm -rf "$out"
mkdir -p "$out/images"
cp -R "$root/site/." "$out/"
cp "$root"/docs/images/*.png "$out/images/"
cp "$root/data/io.github.kombuchelada.klatch.svg" "$out/images/icon.svg"
# A page that names a picture which isn't there would only show once it is live.
status=0
while read -r file; do
    [[ -e "$out/$file" ]] || { echo "The site names $file, which doesn't exist" >&2; status=1; }
done < <(grep -hoE '(src|srcset|href)="(images|kit)/[^"]+"' "$out/index.html" | sed 's/.*="//; s/"$//' | sort -u)
exit "$status"
