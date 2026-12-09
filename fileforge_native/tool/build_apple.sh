#!/bin/sh
# Xcode script phase (iOS/macOS): builds the Rust engine as a static library
# for the architectures Xcode asks for and lipo-merges it into
# $BUILT_PRODUCTS_DIR/libfileforge_engine.a, which the podspec force-loads.
set -e
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ENGINE_DIR="$(cd -P "$(dirname "$0")/../../engine" && pwd)"
TARGET_DIR="${DERIVED_FILE_DIR:-$ENGINE_DIR/target}/fileforge-cargo"
LIBS=""
for ARCH in $ARCHS; do
  case "$PLATFORM_NAME:$ARCH" in
    macosx:arm64) T=aarch64-apple-darwin ;;
    macosx:x86_64) T=x86_64-apple-darwin ;;
    iphoneos:arm64) T=aarch64-apple-ios ;;
    iphonesimulator:arm64) T=aarch64-apple-ios-sim ;;
    iphonesimulator:x86_64) T=x86_64-apple-ios ;;
    *) echo "Arquitectura no soportada: $PLATFORM_NAME $ARCH"; exit 1 ;;
  esac
  rustup target add "$T" >/dev/null 2>&1 || true
  # Xcode exports SDK-specific flags that break cargo's own host builds.
  env -u SDKROOT -u IPHONEOS_DEPLOYMENT_TARGET -u MACOSX_DEPLOYMENT_TARGET \
    cargo build --release --lib --target "$T" --manifest-path "$ENGINE_DIR/Cargo.toml" --target-dir "$TARGET_DIR"
  LIBS="$LIBS $TARGET_DIR/$T/release/libfileforge_engine.a"
done
mkdir -p "$BUILT_PRODUCTS_DIR"
lipo -create $LIBS -output "$BUILT_PRODUCTS_DIR/libfileforge_engine.a"
