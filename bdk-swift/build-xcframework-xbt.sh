#!/bin/bash
# Builds bdkffi.xcframework and the Swift bindings for Firecrest (BLAKE2b fork), from the
# commits pinned in ../bdk-ffi/Cargo.toml and Cargo.lock. Only what an iOS app needs:
# arm64 device and arm64 simulator, iOS 26.0, profile release-smaller.
#
# Output, as in upstream's build-xcframework.sh: ./bdkffi.xcframework and
# ./Sources/BitcoinDevKit/BitcoinDevKit.swift, so this directory is a local Swift package.
set -euo pipefail

HEADER_BASENAME="BitcoinDevKitFFI"
PROFILE="release-smaller"
TARGETS=(aarch64-apple-ios aarch64-apple-ios-sim)
HERE="$(cd "$(dirname "$0")" && pwd)"
FFI="$HERE/../bdk-ffi"
HEADER_DIR="$FFI/target/include"
HEADER_OUT="$HEADER_DIR/$HEADER_BASENAME"
SWIFT_OUT="$HERE/Sources/BitcoinDevKit"

# The C parts (SQLite, ring) must match the app's minimum, or the linker warns.
export IPHONEOS_DEPLOYMENT_TARGET="26.0"
# The forks are fetched with git itself, so the user's git credentials apply.
export CARGO_NET_GIT_FETCH_WITH_CLI=true

cd "$FFI"
# rust-toolchain.toml pins the compiler; rustup installs it on first use.
for t in "${TARGETS[@]}"; do rustup target add "$t"; done
for t in "${TARGETS[@]}"; do
    # --locked: exactly the versions in Cargo.lock, never newer ones. No default features:
    # Kinglet only talks to Electrum, so the Esplora and compact block filter clients stay out.
    cargo build --locked --no-default-features --package bdk-ffi --profile "$PROFILE" --target "$t"
done

LIB="target/aarch64-apple-ios/$PROFILE/libbdkffi.dylib"
mkdir -p "$SWIFT_OUT"
cargo run --locked --no-default-features --features bindgen --bin uniffi-bindgen generate --library "$LIB" --language swift \
    --out-dir "$SWIFT_OUT" --no-format

rm -rf "$HEADER_DIR"
mkdir -p "$HEADER_OUT"
cargo run --locked --no-default-features --features bindgen --bin uniffi-bindgen generate --library "$LIB" --language swift \
    --out-dir "$HEADER_OUT" --no-format
find "$HEADER_OUT" -maxdepth 1 -name '*.swift' -delete
mv "$HEADER_OUT/$HEADER_BASENAME.modulemap" "$HEADER_OUT/module.modulemap"
printf '\n\n' >> "$HEADER_OUT/module.modulemap"
rm -f "$SWIFT_OUT/$HEADER_BASENAME.h" "$SWIFT_OUT/$HEADER_BASENAME.modulemap"

rm -rf "$HERE/bdkffi.xcframework"
xcodebuild -create-xcframework \
    -library "target/aarch64-apple-ios/$PROFILE/libbdkffi.a" -headers "$HEADER_DIR" \
    -library "target/aarch64-apple-ios-sim/$PROFILE/libbdkffi.a" -headers "$HEADER_DIR" \
    -output "$HERE/bdkffi.xcframework"
echo "Built $HERE/bdkffi.xcframework and $SWIFT_OUT/BitcoinDevKit.swift"
