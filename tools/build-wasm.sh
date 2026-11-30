#!/usr/bin/env bash
# Builds the scan in the browser (T8.13): clarity-core with definitions v2,
# compiled to WebAssembly by the wasm/ crate, and its JS glue, into
# site/public/wasm/. The output is committed so the docs site builds with no
# Rust; run this again after a change to core/, wasm/ or definitions/v2.json.
#
# Tooling, pinned:
#   Rust                1.99.1 (rust-toolchain.toml), target wasm32-unknown-unknown
#                       (listed there; `rustup target add wasm32-unknown-unknown`)
#   wasm-bindgen        0.2.130 (the crate, pinned "=0.2.130" in wasm/Cargo.toml)
#   wasm-bindgen-cli    0.2.130, which must match the crate exactly:
#                       `cargo install wasm-bindgen-cli --version 0.2.130 --locked`
# No wasm-opt pass: the binary is used as wasm-bindgen writes it.
#
# Reproducible: --locked, one codegen unit, LTO, and every local path remapped
# so no absolute path of this machine lands in the binary. The same tree gives
# the same bytes; the script prints the SHA-256 and size of each file.
#
# Runs from any worktree or clone, from any directory; needs no network once the
# toolchain and the crates are present.

set -euo pipefail

want_bindgen=0.2.130

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
repo_root=$(CDPATH= cd -- "$script_dir/.." && pwd -P)
cd "$repo_root"

out=site/public/wasm
target_dir=target/wasm-build

# SHA-256 of a file: GNU/Linux ships sha256sum, macOS ships shasum. A host with
# neither is a plain failure, not a blank column.
sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d' ' -f1
    else
        printf 'build-wasm: neither sha256sum nor shasum is available\n' >&2
        return 1
    fi
}

have=$(wasm-bindgen --version 2>/dev/null | awk '{print $2}') || true
if [ "$have" != "$want_bindgen" ]; then
    printf 'build-wasm: wasm-bindgen-cli %s is needed (found: %s).\n' "$want_bindgen" "${have:-none}" >&2
    printf '  cargo install wasm-bindgen-cli --version %s --locked\n' "$want_bindgen" >&2
    exit 1
fi
if ! grep -q "wasm-bindgen = \"=$want_bindgen\"" wasm/Cargo.toml; then
    printf 'build-wasm: wasm/Cargo.toml does not pin wasm-bindgen =%s; update this script with it.\n' "$want_bindgen" >&2
    exit 1
fi

cargo_home=${CARGO_HOME:-$HOME/.cargo}
export RUSTFLAGS="--remap-path-prefix=$repo_root=clarity --remap-path-prefix=$cargo_home=cargo"
export CARGO_PROFILE_RELEASE_OPT_LEVEL=s
export CARGO_PROFILE_RELEASE_LTO=true
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
export CARGO_PROFILE_RELEASE_PANIC=abort
export CARGO_PROFILE_RELEASE_DEBUG=false

cargo build --locked --release -p clarity-wasm \
    --target wasm32-unknown-unknown --target-dir "$target_dir"

mkdir -p "$out"
rm -f "$out"/clarity_wasm*
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
    --out-dir "$out" --out-name clarity_wasm \
    "$target_dir/wasm32-unknown-unknown/release/clarity_wasm.wasm"

for f in "$out"/clarity_wasm.js "$out"/clarity_wasm_bg.wasm; do
    [ -f "$f" ] || {
        printf 'build-wasm: wasm-bindgen did not write %s\n' "$f" >&2
        exit 1
    }
    hash=$(sha256_of "$f") || exit 1
    # wc -c on stdin is the portable size: BSD stat has no GNU-style flag.
    size=$(wc -c <"$f") || exit 1
    size=$(printf '%s' "$size" | tr -d '[:space:]') || exit 1
    if [ -z "$hash" ] || [ -z "$size" ]; then
        printf 'build-wasm: cannot read the hash and size of %s\n' "$f" >&2
        exit 1
    fi
    printf '%s  %s bytes  %s\n' "$hash" "$size" "$f"
done
