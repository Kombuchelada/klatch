#!/bin/bash
# Installs the bundle scripts/flatpak.sh built in the container it was built in, and signs in
# to the demo server from inside Flatpak's sandbox, on no screen.
#
#   scripts/flatpak-check.sh [bundle-dir] [demo-server]
#
# The defaults are build/flatpak, and the demo server scripts/linux-packages.sh leaves in
# build/linux-packages. Needs docker.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
bundles="$(realpath "${1:-$root/build/flatpak}")"
demo="$(realpath "${2:-$root/build/linux-packages/demo}")"
runtime="$(sed -n 's/^runtime-version: "\(.*\)"$/\1/p' "$root"/packaging/flatpak/*.yml)"

docker run --rm --interactive --privileged --volume "$bundles:/bundles:ro" --volume "$demo:/demo:ro" \
    "ghcr.io/flathub-infra/flatpak-github-actions:kde-$runtime" bash -s "$("$root/scripts/version")" <<'INSIDE'
set -euo pipefail
app=io.github.kombuchelada.klatch
fail() { echo "FAIL: $1" >&2; cat /tmp/log >&2; exit 1; }
flatpak install -y --noninteractive /bundles/klatch-"$1"-*.flatpak > /tmp/log 2>&1 || fail "it doesn't install"

home="$HOME/.var/app/$app"
mkdir -p -m 700 "$home/config/klatch" /tmp/run
printf 'server = "http://127.0.0.1:4321"\napplets = true\n' > "$home/config/klatch/config.toml"
printf '%s' 'p@ss word+100%' > "$home/config/password"
/demo 4321 600 &
sleep 1
cat > /tmp/session.sh <<SESSION
timeout 40 flatpak run --env=QT_QPA_PLATFORM=offscreen \
    --env=KLATCH_PASSWORD_FILE="$home/config/password" $app > /tmp/log 2>&1 &
# What an applet does, from outside the sandbox.
while kill -0 \$! 2> /dev/null; do
    gdbus call --session --dest $app --object-path /${app//.//} --method $app.Chats1.List 10 > /tmp/chats 2>&1
    sleep 0.5
done
SESSION
XDG_RUNTIME_DIR=/tmp/run dbus-run-session -- bash /tmp/session.sh &
for _ in $(seq 60); do
    grep -qs 'Lake weekend' "$home"/data/klatch/messages.db* && opened=yes && break
    sleep 0.5
done
[ "${opened:-}" = yes ] || fail "the window didn't sign in"
for _ in $(seq 20); do grep -qs 'Lake weekend' /tmp/chats && listed=yes && break; sleep 0.5; done
[ "${listed:-}" = yes ] || fail "applets get no chats: $(cat /tmp/chats)"
! grep -E 'qrc:.*(rror|not installed|not a type|undefined|Unable)' /tmp/log || fail "the interface has errors"
for file in applications/$app.desktop metainfo/$app.metainfo.xml icons/hicolor/scalable/apps/$app{,-unread}.svg; do
    [ -e "/var/lib/flatpak/exports/share/$file" ] || fail "the desktop doesn't get $file"
done
echo "ok    the Flatpak installs, signs in from its sandbox and talks to applets"
kill $(jobs -p) 2> /dev/null || true
INSIDE
