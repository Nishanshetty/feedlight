#!/usr/bin/env bash
# Builds feedlight-mcp (src-tauri/crates/feedlight-mcp) where Tauri's
# bundle.externalBin expects it: src-tauri/binaries/feedlight-mcp-<target-triple>.
#
# Tauri runs this from beforeDevCommand / beforeBuildCommand and sets
# TAURI_ENV_TARGET_TRIPLE (e.g. universal-apple-darwin for release builds) and
# TAURI_ENV_DEBUG. Run by hand, it builds a debug binary for this machine.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
tauri_dir="$root/src-tauri"
out_dir="$tauri_dir/binaries"
host="$(rustc -vV | sed -n 's/^host: //p')"
triple="${TAURI_ENV_TARGET_TRIPLE:-$host}"

# Debug unless Tauri says this is a release build.
profile_flag=""
profile_dir="debug"
if [ "${TAURI_ENV_DEBUG:-true}" = "false" ]; then
  profile_flag="--release"
  profile_dir="release"
fi

build() { # $1 = target triple
  cargo build --manifest-path "$tauri_dir/Cargo.toml" -p feedlight-mcp \
    --target "$1" ${profile_flag:+"$profile_flag"}
}

mkdir -p "$out_dir"
dest="$out_dir/feedlight-mcp-$triple"

if [ "$triple" = "universal-apple-darwin" ]; then
  build aarch64-apple-darwin
  build x86_64-apple-darwin
  lipo -create -output "$dest" \
    "$tauri_dir/target/aarch64-apple-darwin/$profile_dir/feedlight-mcp" \
    "$tauri_dir/target/x86_64-apple-darwin/$profile_dir/feedlight-mcp"
else
  build "$triple"
  cp "$tauri_dir/target/$triple/$profile_dir/feedlight-mcp" "$dest"
fi

echo "feedlight-mcp → ${dest#"$root"/}"
