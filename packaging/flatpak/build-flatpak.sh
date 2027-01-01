#!/usr/bin/env bash
# Packs a built launcher into a single-file Flatpak.
#   usage: build-flatpak.sh <brthrhd-reincarnated program> <version> [output.flatpak]
# needs: flatpak with org.freedesktop.Platform//25.08 from Flathub, and the xrandr program
set -euo pipefail
PROGRAM="$(readlink -f "$1")"; VERSION="$2"; OUT="$(readlink -f "${3:-Brthrhd-Reincarnated.flatpak}")"
HERE="$(dirname "$(readlink -f "$0")")"; ROOT="$(readlink -f "$HERE/../..")"
ID=io.github.KealXD.BrthrhdReincarnated; RUNTIME=25.08
WORK="$(mktemp -d)"; trap 'rm -rf "$WORK"' EXIT; cd "$WORK"

flatpak build-init build "$ID" org.freedesktop.Platform org.freedesktop.Platform "$RUNTIME"
F=build/files
install -Dm755 "$PROGRAM" $F/bin/brthrhd-reincarnated
# Minecraft before 1.13 asks this program for the size of the screen
install -Dm755 "$(command -v xrandr)" $F/bin/xrandr
# the runtime has this library only under its other name
if objdump -p "$PROGRAM" | grep -q 'libbz2.so.1.0$'; then
    install -Dm644 "$(ldconfig -p | awk '/libbz2.so.1.0 .*x86-64/{print $NF; exit}')" $F/lib/libbz2.so.1.0
fi
install -Dm644 "$HERE/$ID.desktop" -t $F/share/applications
mkdir -p $F/share/metainfo $F/share/licenses/$ID
sed -e "s/@VERSION@/$VERSION/" -e "s/@DATE@/$(date -u +%F)/" "$HERE/$ID.metainfo.xml" > $F/share/metainfo/$ID.metainfo.xml
cp "$ROOT/LICENSE" "$ROOT/ATTRIBUTION.md" $F/share/licenses/$ID/
for size in 32 64 128 512; do
    install -Dm644 "$ROOT/packages/oneclient_app/icons/${size}x${size}.png" $F/share/icons/hicolor/${size}x${size}/apps/$ID.png
done

# org.freedesktop.Flatpak: to install its own updates, and to open the alternate version
flatpak build-finish build --command=brthrhd-reincarnated \
    --share=ipc --share=network --socket=x11 --socket=wayland --socket=pulseaudio --device=all \
    --filesystem=xdg-download:ro \
    --filesystem=xdg-run/discord-ipc-0 --filesystem=xdg-run/app/com.discordapp.Discord:create \
    --talk-name=org.freedesktop.Notifications --talk-name=org.kde.StatusNotifierWatcher \
    --talk-name=com.feralinteractive.GameMode --talk-name=org.freedesktop.Flatpak
flatpak build-export repo build stable
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo repo "$OUT" "$ID" stable
echo "Wrote $OUT"
