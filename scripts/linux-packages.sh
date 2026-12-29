#!/bin/bash
# Builds Klatch's Linux packages for this machine's architecture: a .deb, an .rpm and an Arch
# package, all holding the same program.
#
#   scripts/linux-packages.sh [out-dir]   (default: build/linux-packages)
#
# The build runs in Docker (packaging/linux/Dockerfile), against the oldest Qt and KDE
# libraries still in use, so that it runs with those and with every later one. The demo server
# lands next to the packages, for scripts/linux-packages-check.sh. Needs docker with buildx.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/build/linux-packages}"
version="$("$root/scripts/version")"
# The toolchain CI lints and tests with.
toolchain="$(sed -n 's/^  RUST_TOOLCHAIN: *//p' "$root/.github/workflows/ci.yml")"
[[ -n "$toolchain" ]] || { echo "No RUST_TOOLCHAIN in .github/workflows/ci.yml" >&2; exit 1; }

mkdir -p "$out"
# Packages from an earlier version would otherwise sit next to this one's.
find "$out" -maxdepth 1 -type f \( -name '*.deb' -o -name '*.rpm' -o -name '*.pkg.tar.zst' \) -delete
docker buildx build "$root" --file "$root/packaging/linux/Dockerfile" \
    --build-arg "RUST_TOOLCHAIN=$toolchain" --build-arg "VERSION=$version" \
    --output "type=local,dest=$out"
ls -1 "$out"
