#!/usr/bin/env bash
# Publishes what is on main as the version that Cargo.toml names. GitHub builds the packages, tries them, and only then
# puts them on the releases page (.github/workflows/build.yml). Launchers offer the version from that moment on.
#   1. write a section for the version in CHANGELOG.md (each "- " line becomes a note in the update dialog)
#   2. set that version in Cargo.toml ([workspace.package]), run "cargo update --workspace", commit and push main
#   3. packaging/release.sh
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)"
[ -z "$(git status --porcelain)" ] || { echo "commit your changes first" >&2; exit 1; }
git fetch -q origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "push main first" >&2; exit 1; }
grep -q "^## $VERSION\b" CHANGELOG.md || { echo "CHANGELOG.md says nothing about $VERSION" >&2; exit 1; }
if [ "$(curl -s -o /dev/null -w '%{http_code}' "https://github.com/KealXD/smth-idk/releases/download/v$VERSION/latest.json")" != 404 ]; then
    echo "$VERSION has been published before" >&2; exit 1
fi
git push origin +HEAD:release
echo "GitHub is building $VERSION: https://github.com/KealXD/smth-idk/actions"
