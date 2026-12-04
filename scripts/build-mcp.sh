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
  # Tauri builds the app once per architecture, and each of those builds looks
  # for its own feedlight-mcp-<arch>; only the final bundle uses the universal one.
  for arch in aarch64-apple-darwin x86_64-apple-darwin; do
    build "$arch"
    cp "$tauri_dir/target/$arch/$profile_dir/feedlight-mcp" "$out_dir/feedlight-mcp-$arch"
  done
  lipo -create -output "$dest" \
    "$out_dir/feedlight-mcp-aarch64-apple-darwin" \
    "$out_dir/feedlight-mcp-x86_64-apple-darwin"
else
  build "$triple"
  cp "$tauri_dir/target/$triple/$profile_dir/feedlight-mcp" "$dest"
fi

echo "feedlight-mcp → ${dest#"$root"/}"
