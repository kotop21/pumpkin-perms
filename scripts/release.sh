#!/usr/bin/env sh
set -eu

if [ "$#" -ne 1 ]; then
  echo "Usage: $0 <version|vversion> (e.g. 1.0.0 or v1.0.0)" >&2
  exit 1
fi

RAW_INPUT="$1"
VERSION="${RAW_INPUT#v}"
TAG="v${VERSION}"

case "$VERSION" in
  [0-9]*.[0-9]*.[0-9]*) ;;
  *)
    echo "Error: invalid version '${RAW_INPUT}'. Expected semantic version like 1.0.0 or v1.0.0." >&2
    exit 1
    ;;
esac

if [ -n "$(git status --porcelain)" ]; then
  echo "Error: working tree is not clean. Commit or stash changes before releasing." >&2
  exit 1
fi

if git rev-parse -q --verify "refs/tags/${TAG}" >/dev/null 2>&1; then
  echo "Error: tag '${TAG}' already exists." >&2
  exit 1
fi

python3 - "$VERSION" <<'PY'
import re
import sys
from pathlib import Path

version = sys.argv[1]
cargo_path = Path("Cargo.toml")
text = cargo_path.read_text(encoding="utf-8")

updated, count = re.subn(
    r'(?ms)(^\[package\][^\[]*?^version\s*=\s*")[^"]*(")',
    rf'\g<1>{version}\g<2>',
    text,
    count=1,
)
if count == 0:
    raise SystemExit("Failed to locate [package] version in Cargo.toml")

cargo_path.write_text(updated, encoding="utf-8")
PY

HOST_TARGET="$(rustc -vV | awk '/^host:/ {print $2}')"
cargo update --offline -p pumpkin-perms || cargo check --target "$HOST_TARGET"
cargo test --target "$HOST_TARGET"

git add Cargo.toml Cargo.lock
git commit -m "chore(release): ${TAG}"
git tag -a "${TAG}" -m "Release ${TAG}"

echo ""
echo "Prepared release ${TAG} (Cargo.toml version = ${VERSION})."
echo "Run: git push origin main --tags"
