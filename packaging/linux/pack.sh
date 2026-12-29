#!/bin/bash
# Packs a built Klatch as a .deb, an .rpm and an Arch package. The Dockerfile next to it runs
# this in its `pack` stage, from the repository root:
#
#   packaging/linux/pack.sh <klatch> <version> <out-dir>
#
# Needs nfpm, objdump, desktop-file-validate and appstreamcli.
set -euo pipefail

program="$1" version="$2" out="$3"
mkdir -p "$out"

# Debian's name for the architecture, which is nfpm's too.
case "$(uname -m)" in
    x86_64) package_arch=amd64 ;;
    aarch64) package_arch=arm64 ;;
    *) echo "No packages are built for $(uname -m)" >&2; exit 1 ;;
esac

# nfpm.yaml promises that Klatch runs with this C library.
wants="$(objdump -T "$program" | grep -oE '\bGLIBC_[0-9.]+' | sed 's/GLIBC_//' | sort -uV | tail -n 1)"
if [[ -z "$wants" || "$(printf '%s\n' "$wants" 2.38 | sort -V | tail -n 1)" != 2.38 ]]; then
    echo "Klatch needs glibc ${wants:-(unknown)}, but packaging/linux/nfpm.yaml asks for 2.38" >&2
    exit 1
fi
# Qt's private parts change between its releases, so a program that used them would run with
# one Qt and not the next.
if objdump -T "$program" | grep -q 'Qt_6_PRIVATE_API'; then
    echo "Klatch uses Qt's private API" >&2
    exit 1
fi
desktop-file-validate data/*.desktop
appstreamcli validate --no-net data/*.metainfo.xml

# nfpm.yaml names the file prepared here.
install -Dm755 "$program" build/klatch
for packager in deb rpm archlinux; do
    PACKAGE_ARCH="$package_arch" PACKAGE_VERSION="$version" \
        nfpm package --config packaging/linux/nfpm.yaml --packager "$packager" --target "$out/"
done
ls -l "$out"
