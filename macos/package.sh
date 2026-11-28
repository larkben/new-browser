#!/bin/sh
set -eu

# Creates an unsigned local app bundle. Apple must approve the entitlement.
project_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
bundle="$project_dir/target/Current.app"
contents="$bundle/Contents"

if [ -e "$bundle" ]; then
  printf '%s\n' "Refusing to replace $bundle. Move or remove it before packaging again." >&2
  exit 1
fi
cargo build --release --manifest-path "$project_dir/Cargo.toml"
mkdir -p "$contents/MacOS"
cp "$project_dir/target/release/current-browser" "$contents/MacOS/current-browser"
cp "$project_dir/macos/Info.plist" "$contents/Info.plist"
printf '%s\n' "Created $bundle (unsigned; browser-wide passkeys require Apple approval and signing)."
