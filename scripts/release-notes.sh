#!/bin/bash
# Prints the GitHub release notes for <version>: its CHANGELOG.md section, install steps and
# the SHA-256 of each asset given. Fails if CHANGELOG.md or the app's metainfo doesn't know the
# version, so the release workflow stops before building anything.
#
#   scripts/release-notes.sh <version> [asset …]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
version="${1:?usage: release-notes.sh <version> [asset …]}"
shift

# The lines after "## [<version>]" up to the next heading of that level.
section="$(awk -v heading="## [$version]" '
    index($0, heading) == 1 { found = 1; next }
    found && /^## / { exit }
    found { print }
' "$root/CHANGELOG.md" | sed -e '/./,$!d')"
[[ -n "$section" ]] || { echo "CHANGELOG.md has no \"## [$version]\" section with notes" >&2; exit 1; }
grep -q "<release version=\"$version\" date=" "$root"/data/*.metainfo.xml \
    || { echo "data/*.metainfo.xml has no <release> for $version" >&2; exit 1; }

# GitHub shows every newline in release notes as a line break, so paragraphs stay on one line.
printf '%s\n' "$section"
cat <<'NOTES'

## Install

Add the [package repository](https://kombuchelada.github.io/packages/) for apt, dnf, pacman or Flatpak once and install `klatch`: it then updates with the rest of your system. Or download a file below, for x86-64 (`amd64`, `x86_64`) or 64-bit ARM (`arm64`, `aarch64`).
NOTES

if (( $# )); then
    printf '\n## SHA-256\n\n'
    for asset in "$@"; do
        # shellcheck disable=SC2016 # the backquotes are Markdown
        printf -- '- `%s`: `%s`\n' "$(basename "$asset")" "$(sha256sum "$asset" | cut -d' ' -f1)"
    done
fi
