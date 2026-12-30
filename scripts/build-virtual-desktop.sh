#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 2 || ( "$1" != archive && "$1" != pages && "$1" != sysroot ) ]]; then
    printf 'Usage: bash scripts/build-virtual-desktop.sh {archive|pages|sysroot} OUTPUT_DIRECTORY\n' >&2
    exit 2
fi
mode=$1
mkdir -p "$2"
output="$(cd "$2" && pwd)"
if [[ -n "$(ls -A "$output")" ]]; then
    printf 'Output directory must be empty: %s\n' "$output" >&2
    exit 2
fi
cd "$(dirname "$0")/.."
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

rust_version="$(python3 -c 'import tomllib; print(tomllib.load(open("rust-toolchain.toml", "rb"))["toolchain"]["channel"])')"
rust_source_sha256=3b07a7dead424a5f21ed8a09e5b6547180db934f1236b89ad3cd72a2df677256
rust_source="rust-src-$rust_version"
archive="${RUST_SRC_ARCHIVE:-$scratch/$rust_source.tar.xz}"
if [[ -z "${RUST_SRC_ARCHIVE:-}" ]]; then
    if [[ "${CARGO_NET_OFFLINE:-}" == true ]]; then
        echo "Set RUST_SRC_ARCHIVE to $rust_source.tar.xz for an offline build." >&2
        exit 1
    fi
    curl --fail --silent --show-error --location \
        "https://static.rust-lang.org/dist/$rust_source.tar.xz" -o "$archive"
fi
printf '%s  %s\n' "$rust_source_sha256" "$archive" | shasum -a 256 -c -
tar -xf "$archive" -C "$scratch"

prefix="$scratch/virtual-desktop"
library="$scratch/$rust_source/rust-src/lib/rustlib/src/rust/library"
RUSTC_BOOTSTRAP=1 rustup run "$rust_version" cargo fetch --locked \
    --target wasm32-unknown-unknown --manifest-path "$library/Cargo.toml"
sysroots="$prefix/share/i2app/sysroots"
builder=(rustup run "$rust_version" python3 crates/idea2crate-virtual-desktop/sysroot/build.py "$scratch/$rust_source")
if [[ "$mode" == sysroot ]]; then
    "${builder[@]}" "$output"
    exit 0
fi
"${builder[@]}" "$sysroots"
if [[ "$mode" == archive ]]; then
    "${builder[@]}" "$sysroots" --single-threaded
fi

mkdir -p "$prefix/bin/apps"
cli="$prefix/bin/i2app"
# Preserve the WASM sysroot flags and keep checkout and Cargo paths out of public binaries.
remap=$(python3 -c '
import json, sys
from pathlib import Path
print(json.dumps([f"--remap-path-prefix={Path(path)}/=/{label}/"
                  for path, label in zip(sys.argv[1:], ("virtual-desktop", "cargo-source"))]))
' "$PWD" "${CARGO_HOME:-$HOME/.cargo}")
build=(cargo build --locked --release --config "target.'cfg(all())'.rustflags=$remap")
"${build[@]}" -p idea2crate-virtual-desktop --features cli --bin i2app
cp target/release/i2app "$cli"
version="$("$cli" --version)"
version="${version##* }"
if [[ "$(uname -s)" == Darwin ]]; then
    codesign --force --sign - "$cli"
    codesign --verify --strict "$cli"
fi

"${build[@]}" --target wasm32-unknown-unknown \
    --config "$("$cli" cargo-config)" \
    -p virtual-desktop-notes -p virtual-desktop-system-settings -p virtual-desktop-tools
wasm=target/wasm32-unknown-unknown/release

host="$(rustc -vV | awk '/^host:/ { print $2 }')"
cargo about generate --locked --fail --workspace --features idea2crate-virtual-desktop/cli \
    --target "$host" --target wasm32-unknown-unknown -o "$prefix/THIRD-PARTY-NOTICES.txt" \
    scripts/third-party-notices.hbs
fonts="$(cargo metadata --locked --format-version 1 --filter-platform wasm32-unknown-unknown \
    | python3 -c 'import json, pathlib, sys; print(next(pathlib.Path(p["manifest_path"]).parent / "fonts" for p in json.load(sys.stdin)["packages"] if p["name"] == "epaint_default_fonts"))')"
for notice in "$fonts"/*.txt; do
    printf '\n---- %s ----\n' "$(basename "$notice")" >> "$prefix/THIRD-PARTY-NOTICES.txt"
    cat "$notice" >> "$prefix/THIRD-PARTY-NOTICES.txt"
done
cp "$scratch/$rust_source/LICENSE-APACHE" "$prefix/RUST-LICENSE-APACHE"
cp "$scratch/$rust_source/LICENSE-MIT" "$prefix/RUST-LICENSE-MIT"
cp "$scratch/$rust_source/COPYRIGHT" "$prefix/RUST-COPYRIGHT"

cargo run --release --locked -p virtual-desktop-tools --example icons
pack() {
    local id="$1" name="$2" binary="$3"
    shift 3
    "$cli" pack "$wasm/$binary.wasm" --app-id "org.idea2crate.$id" \
        --name "$name" --app-version 0.1.0 --icon "target/desktop-icons/$id.png" \
        -o "$prefix/bin/apps/$id.i2app" "$@"
}

pack notes Notes virtual-desktop-notes --copy examples/notes/example.txt:example.txt
pack settings "System Settings" virtual_desktop_system_settings --desktop-settings
pack task-manager "Task Manager" task-manager --desktop-settings
pack app-manager "App Manager" app-manager --desktop-settings
pack files Files files --desktop-settings --copy examples/notes/example.txt:example.txt

if [[ "$mode" == pages ]]; then
    for notice in "$prefix"/RUST-*; do
        printf '\n---- %s ----\n' "$(basename "$notice")" >> "$prefix/THIRD-PARTY-NOTICES.txt"
        cat "$notice" >> "$prefix/THIRD-PARTY-NOTICES.txt"
    done
    revision="$(git rev-parse HEAD)"
    "$cli" export-site --open notes --no-system-clipboard \
        --link "Source|源码" "https://github.com/Idea2Crate/Idea2Crate/tree/$revision" \
        --link "Third-party notices|第三方许可" "$prefix/THIRD-PARTY-NOTICES.txt" \
        -o "$output/examples/notes"
    python3 scripts/desktop-docs.py "$version" "$output" --site "$revision"
    touch "$output/.nojekyll"
    exit 0
fi
cp LICENSE "$prefix/"
docs=(python3 scripts/desktop-docs.py "$version" "$prefix")
if [[ "${GITHUB_EVENT_NAME:-}" == workflow_dispatch && "${GITHUB_REF:-}" == refs/heads/main ]]; then
    docs+=(--release)
fi
"${docs[@]}"
bash scripts/virtual-desktop-archive.sh pack "$scratch" "$output" "$host"
