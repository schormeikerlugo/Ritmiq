#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
crate=../../crates/ritmiq-playback
cargo build --manifest-path "$crate/Cargo.toml" --locked --release --target-dir "$crate/target"
mkdir -p build
swiftc -frontend -parse -target arm64-apple-ios17.0 Sources/*.swift Tests/*.swift
swiftc -import-objc-header Bridge/Playback.h Sources/Library.swift Sources/Player.swift Checks/main.swift \
  -L "$crate/target/release" -lritmiq_playback -o build/check-bridge
build/check-bridge
