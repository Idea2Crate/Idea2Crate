#!/usr/bin/env bash
# Pack or inspect artifacts from the current build without executing their contents.
set -euo pipefail

if [[ $# -ne 4 || ( "$1" != pack && "$1" != unpack ) ]]; then
    echo "Usage: $0 {pack|unpack} INPUT_DIR EMPTY_OUTPUT_DIR TARGET" >&2
    exit 2
fi
input="$(cd "$2" && pwd)"
mkdir -p "$3"
output="$(cd "$3" && pwd)"
[[ -z "$(ls -A "$output")" ]] || { echo "Output directory must be empty" >&2; exit 2; }

repo="$(cd "$(dirname "$0")/.." && pwd)"
version="$(python3 -c 'import sys, tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["package"]["version"])' \
    "$repo/crates/idea2crate-virtual-desktop/Cargo.toml")"
host=$4
[[ "$host" =~ ^[a-zA-Z0-9_][a-zA-Z0-9._-]*$ ]] || { echo "Invalid target" >&2; exit 2; }
archive="i2app-v$version-$host.tar.gz"
if [[ "$1" == pack ]]; then
    tar -czf "$output/$archive" -C "$input" virtual-desktop
    (cd "$output" && shasum -a 256 "$archive" > "$archive.sha256")
    exit 0
fi

# Only unpack build artifacts from this run. Never follow paths from a checksum.
cd "$input"
[[ "$(shasum -a 256 "$archive")" == "$(cat "$archive.sha256")" ]] || {
    echo "Archive checksum or file name mismatch" >&2
    exit 1
}
tar -xzf "$archive" -C "$output"
[[ -z "$(find "$output" -type l -print -quit)" ]] || { echo "Unexpected symlink" >&2; exit 1; }
cd "$output/virtual-desktop"
[[ -x bin/i2app && -f bin/i2app ]]
cmp "$repo/docs/releases/$version.md" README.md
cmp "$repo/docs/releases/$version-security.md" SECURITY.md
for file in LICENSE COMPATIBILITY.md THIRD-PARTY-NOTICES.txt RUST-{LICENSE-APACHE,LICENSE-MIT,COPYRIGHT} \
    bin/apps/{app-manager,files,notes,settings,task-manager}.i2app \
    share/i2app/sysroots/{*-threads,*[0-9a-f]}/i2app-sysroot.json; do
    [[ -f "$file" && -s "$file" ]] || { echo "Missing $file" >&2; exit 1; }
done
