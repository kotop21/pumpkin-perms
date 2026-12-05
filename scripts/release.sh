#!/usr/bin/env sh
set -eu

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
PROJECT_ROOT="$(CDPATH= cd -- "${SCRIPT_DIR}/.." && pwd)"
cd "$PROJECT_ROOT"

die() {
  echo "Error: $*" >&2
  exit 1
}

if [ "$#" -ne 1 ]; then
  die "Usage: $0 <version|vversion> (e.g. 1.0.0 or v1.0.0)"
fi

for cmd in git python3 cargo rustc; do
  command -v "$cmd" >/dev/null 2>&1 || die "Required command '$cmd' was not found in PATH."
done

RAW_INPUT="$1"
VERSION="${RAW_INPUT#v}"
TAG="v${VERSION}"

if ! git symbolic-ref -q HEAD >/dev/null 2>&1; then
  die "Detached HEAD detected. Switch to a branch (e.g. main) before creating a release."
fi

if [ -n "$(git status --porcelain)" ]; then
  die "Working tree is not clean. Commit or stash changes before releasing."
fi

if git rev-parse -q --verify "refs/tags/${TAG}" >/dev/null 2>&1; then
  die "Tag '${TAG}' already exists."
fi

python3 - "$VERSION" <<'PY'
import re
import sys
from pathlib import Path

version = sys.argv[1]
if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?", version):
    raise SystemExit(f"Error: invalid semantic version '{version}' (expected X.Y.Z or X.Y.Z-pre).")

cargo_path = Path("Cargo.toml")
text = cargo_path.read_text(encoding="utf-8")

updated, count = re.subn(
    r'(?ms)(^\[package\][^\[]*?^version\s*=\s*")[^"]*(")',
    rf'\g<1>{version}\g<2>',
    text,
    count=1,
)
if count == 0:
    raise SystemExit("Error: failed to locate [package] version in Cargo.toml")

cargo_path.write_text(updated, encoding="utf-8")
PY

HOST_TARGET="$(rustc --print host-tuple)"
[ -n "$HOST_TARGET" ] || die "Failed to determine Rust host target via 'rustc --print host-tuple'."
cargo update --offline -p pumpkin-perms >/dev/null 2>&1 || cargo check --target "$HOST_TARGET" --all-targets
cargo test --target "$HOST_TARGET"

git add Cargo.toml Cargo.lock
git commit -m "chore(release): ${TAG}"
git tag -a "${TAG}" -m "Release ${TAG}"

echo ""
echo "Prepared release ${TAG} (Cargo.toml version = ${VERSION})."
echo "Run: git push origin HEAD --tags"
