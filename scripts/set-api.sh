#!/usr/bin/env sh
set -eu

if [ "$#" -ne 1 ]; then
  echo "Usage: $0 <pumpkin_plugin_api_version>" >&2
  exit 1
fi

API_VERSION="$1"

python3 - "$API_VERSION" <<'PY'
import re
import sys
from pathlib import Path

api_ver = sys.argv[1]
cargo_path = Path("Cargo.toml")
text = cargo_path.read_text(encoding="utf-8")

updated, count = re.subn(
    r'(?m)^pumpkin-plugin-api\s*=\s*"[^"]*"',
    f'pumpkin-plugin-api = "{api_ver}"',
    text,
    count=1,
)
if count == 0:
    raise SystemExit("Failed to locate pumpkin-plugin-api dependency in Cargo.toml")

cargo_path.write_text(updated, encoding="utf-8")
print(f"Updated Cargo.toml: pumpkin-plugin-api={api_ver}")
PY

cargo update -p pumpkin-plugin-api
