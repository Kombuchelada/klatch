#!/bin/bash
# Builds Klatch as a Flatpak for this machine's architecture, and writes it as a single-file
# bundle: klatch-<version>-<arch>.flatpak.
#
#   scripts/flatpak.sh [out-dir]   (default: build/flatpak)
#
# It runs in the container that Flathub's own builds use, so nothing is installed here. That
# container has to be privileged, because Flatpak builds in a sandbox of its own. Needs docker.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "${1:-$root/build/flatpak}"
out="$(realpath "${1:-$root/build/flatpak}")"
app=io.github.kombuchelada.klatch
manifest="packaging/flatpak/$app.yml"
runtime="$(sed -n 's/^runtime-version: "\(.*\)"$/\1/p' "$root/$manifest")"
bundle="klatch-$("$root/scripts/version")-$(uname -m).flatpak"

find "$out" -maxdepth 1 -type f -name '*.flatpak' -delete
docker run --rm --privileged --volume "$root:/src:ro" --volume "$out:/out" \
    "ghcr.io/flathub-infra/flatpak-github-actions:kde-$runtime" bash -euc "
        cd /tmp
        flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
        flatpak-builder --disable-rofiles-fuse --install-deps-from=flathub --default-branch=stable \
            --repo=repo build '/src/$manifest'
        flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
            repo '/out/$bundle' $app stable
        chown $(id -u):$(id -g) '/out/$bundle'"
ls -l "$out"
