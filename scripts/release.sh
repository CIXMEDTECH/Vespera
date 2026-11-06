#!/usr/bin/env bash
# Tag the current version and push the tag; the Docker workflow then builds the
# images and creates the GitHub release.
#
#   bash scripts/release.sh            # tags v<version from Cargo.toml>
#   bash scripts/release.sh --dry-run  # only run the checks
set -euo pipefail
cd "$(dirname "$0")/.."

die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }

VERSION=$(awk '/^\[workspace.package\]/{f=1;next} /^\[/{f=0} f&&/^version/{gsub(/"/,"",$3);print $3;exit}' Cargo.toml)
[ -n "$VERSION" ] || die "cannot read [workspace.package] version from Cargo.toml"
WEB=$(python3 -c 'import json;print(json.load(open("web/package.json"))["version"])')
[ "$VERSION" = "$WEB" ] || die "Cargo.toml says $VERSION but web/package.json says $WEB"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-(beta|rc)\.[0-9]+(\.[0-9]+)?)?$ ]] || die "unexpected version format: $VERSION"

[ -z "$(git status --porcelain)" ] || die "working tree has uncommitted changes"
git fetch --tags --quiet origin
git rev-parse -q --verify "refs/tags/v$VERSION" >/dev/null && die "tag v$VERSION already exists"
BRANCH=$(git rev-parse --abbrev-ref HEAD)
[ "$BRANCH" = main ] || die "release from main (currently on $BRANCH)"
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || die "local main differs from origin/main; push or pull first"

if [ "${1:-}" = --dry-run ]; then
  echo "ok: would tag v$VERSION at $(git rev-parse --short HEAD)"
  exit 0
fi
git tag -a "v$VERSION" -m "v$VERSION"
git push origin "v$VERSION"
echo "pushed v$VERSION; follow the build under the repository's Actions tab"
