#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export IPHONEOS_DEPLOYMENT_TARGET=17.0
crate=../../crates/ritmiq-playback
sim=aarch64-apple-ios-sim
if [[ $(uname -m) == x86_64 ]]; then sim=x86_64-apple-ios; fi
rustup target add aarch64-apple-ios "$sim"
for platform in iphoneos iphonesimulator; do
  target=aarch64-apple-ios
  if [[ $platform == iphonesimulator ]]; then target="$sim"; fi
  SDKROOT=$(xcrun --sdk "$platform" --show-sdk-path) cargo build \
    --manifest-path "$crate/Cargo.toml" --target-dir "$crate/target" --release --locked --target "$target"
  mkdir -p "Generated/$platform"
  cp "$crate/target/$target/release/libritmiq_playback.a" "Generated/$platform/"
done
python3 resources.py
sips -z 1024 1024 ../pwa/public/icon-512-maskable.png --out Generated/Assets.xcassets/AppIcon.appiconset/Icon.png
RITMIQ_TEAM="${RITMIQ_TEAM:-}" xcodegen generate
