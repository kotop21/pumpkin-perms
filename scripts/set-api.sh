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
  die "Usage: $0 <pumpkin_plugin_api_version> (e.g. 0.2.1)"
fi

for cmd in python3 cargo; do
  command -v "$cmd" >/dev/null 2>&1 || die "Required command '$cmd' was not found in PATH."
done

API_VERSION="$1"

python3 - "$API_VERSION" <<'PY'
import re
import sys
from pathlib import Path

api_ver = sys.argv[1].strip()
if not re.fullmatch(r"[0-9]+\.[0-9]+(?:\.[0-9]+)?(?:[+-][0-9A-Za-z.-]+)?", api_ver):
    raise SystemExit(f"Error: invalid pumpkin-plugin-api version requirement '{api_ver}'.")

cargo_path = Path("Cargo.toml")
text = cargo_path.read_text(encoding="utf-8")

updated, count = re.subn(
    r'(?m)^pumpkin-plugin-api\s*=\s*"[^"]*"',
    f'pumpkin-plugin-api = "{api_ver}"',
    text,
    count=1,
)
if count == 0:
    raise SystemExit("Error: failed to locate pumpkin-plugin-api dependency in Cargo.toml")

cargo_path.write_text(updated, encoding="utf-8")
print(f"Updated Cargo.toml: pumpkin-plugin-api = \"{api_ver}\"")
PY

cargo update -p pumpkin-plugin-api
