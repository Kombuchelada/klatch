#!/bin/bash
# Installs each package scripts/linux-packages.sh built in a clean container of a distribution
# that uses it, the way that distribution's users would, and checks what ends up there: the
# version, the files, that the window opens and signs in to the demo server, and that removing
# the package takes it away again.
#
#   scripts/linux-packages-check.sh [packages-dir]   (default: build/linux-packages)
#
# The window is what matters most: a QML module the package forgot to ask for shows only then.
# The distributions are checked at the same time. Needs docker.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
packages="$(realpath "${1:-$root/build/linux-packages}")"
version="$("$root/scripts/version")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cat > "$work/inside.sh" <<'INSIDE'
set -euo pipefail
kind="$1" version="$2"
fail() { echo "FAIL: $1" >&2; exit 1; }
# What a package manager prints matters only when it fails.
quietly() { "$@" > /tmp/out 2>&1 || { tail -n 20 /tmp/out >&2; fail "$*"; }; }

case "$kind" in
    deb)
        export DEBIAN_FRONTEND=noninteractive
        quietly apt-get update
        # Without the recommended packages, so what is checked is what the package requires.
        quietly apt-get install -y --no-install-recommends /packages/klatch_"$version"-*.deb
        installed="$(dpkg-query -W -f '${Version}' klatch)"
        license=/usr/share/doc/klatch/copyright
        remove=(apt-get remove -y klatch)
        ;;
    rpm)
        quietly dnf install -y --setopt=install_weak_deps=False /packages/klatch-"$version"-*.rpm
        installed="$(rpm -q --qf '%{VERSION}-%{RELEASE}' klatch)"
        license=/usr/share/licenses/klatch/LICENSE
        remove=(dnf remove -y klatch)
        ;;
    arch)
        package="$(echo /packages/klatch-"$version"-*.pkg.tar.zst)"
        quietly pacman -Syu --noconfirm
        quietly pacman -U --noconfirm "$package"
        # pacman installs no optional dependencies. Asking about each shows that it exists.
        bsdtar -xOf "$package" .PKGINFO | sed -n 's/^optdepend = \([^:]*\):.*/\1/p' | quietly xargs pacman -Si
        installed="$(pacman -Q klatch | cut -d' ' -f2)"
        license=/usr/share/licenses/klatch/LICENSE
        remove=(pacman -R --noconfirm klatch)
        ;;
esac
[ "$installed" = "$version-1" ] || fail "installed version is $installed, not $version-1"
[ "$(klatch --version)" = "klatch $version" ] || fail "it says it is $(klatch --version)"

id=io.github.kombuchelada.klatch
files=(
    /usr/bin/klatch
    /usr/share/applications/$id.desktop
    /usr/share/metainfo/$id.metainfo.xml
    /usr/share/knotifications6/klatch.notifyrc
    /usr/share/icons/hicolor/scalable/apps/$id.svg
    /usr/share/icons/hicolor/scalable/apps/$id-unread.svg
    "$license"
)
for file in "${files[@]}"; do
    case "$file" in /usr/bin/*) expected="root:root 755" ;; *) expected="root:root 644" ;; esac
    [ "$(stat -c '%U:%G %a' "$file" 2>&1)" = "$expected" ] || fail "$file: $(stat -c '%U:%G %a' "$file" 2>&1)"
done

# Signs in to the demo server, on no screen (Qt's offscreen platform). The window starts the
# download, so messages in the database mean that it opened.
export QT_QPA_PLATFORM=offscreen HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/run KLATCH_DEMO=1 KLATCH_PASSWORD_FILE=/tmp/password
mkdir -p -m 700 "$HOME/.config/klatch" "$XDG_RUNTIME_DIR"
echo 'server = "http://127.0.0.1:4321"' > "$HOME/.config/klatch/config.toml"
printf '%s' 'p@ss word+100%' > /tmp/password
/packages/demo 4321 600 &
sleep 1
klatch > /tmp/window.log 2>&1 &
for _ in $(seq 60); do
    grep -qs 'Lake weekend' "$HOME"/.local/share/klatch/messages.db* && opened=yes && break
    sleep 0.5
done
[ "${opened:-}" = yes ] || fail "the window didn't sign in: $(tail -n 20 /tmp/window.log)"
kill -0 %2 || fail "the window closed by itself: $(tail -n 20 /tmp/window.log)"
! grep -E 'qrc:.*(rror|not installed|not a type|undefined|Unable)' /tmp/window.log >&2 || fail "the interface has errors"
kill %2 %1

# It is only loaded once a voice message is played, so the window above opens without it.
[ -n "$(find /usr/lib* -path '*/qml/QtMultimedia/qmldir' -print -quit)" ] || fail "there is no QtMultimedia"

quietly "${remove[@]}"
for file in "${files[@]}"; do [ ! -e "$file" ] || fail "$file is still there after removing the package"; done
INSIDE

# <kind> <image>
check() {
    docker run --rm -v "$packages:/packages:ro" -v "$work/inside.sh:/inside.sh:ro" "$2" \
        bash /inside.sh "$1" "$version" > "$work/${2//[:\/]/-}.log" 2>&1
}
# The oldest of each family that has KDE's Qt 6 libraries, and the newest.
checks=("deb debian:13" "deb ubuntu:26.04" "rpm fedora:latest")
# Arch's container image is x86_64 only.
[[ "$(uname -m)" != x86_64 ]] || checks+=("arch archlinux:latest")
pids=()
for each in "${checks[@]}"; do
    # shellcheck disable=SC2086 # the kind and the image, one word each
    check $each &
    pids+=($!)
done
failed=0
for i in "${!checks[@]}"; do
    if wait "${pids[$i]}"; then
        echo "ok    ${checks[$i]}"
    else
        failed=1
        image="${checks[$i]#* }"
        echo "FAIL  ${checks[$i]}"
        sed 's/^/      /' "$work/${image//[:\/]/-}.log"
    fi
done
exit "$failed"
