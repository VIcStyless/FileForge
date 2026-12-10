#!/bin/sh
# Xcode script phase (iOS/macOS): builds the Rust engine as a static library
# for the architectures Xcode asks for and lipo-merges it into
# $BUILT_PRODUCTS_DIR/libfileforge_engine.a, which the podspec force-loads.
set -e
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ENGINE_DIR="$(cd -P "$(dirname "$0")/../../engine" && pwd)"
# Shared per platform: release builds and the integration-test build reuse it.
TARGET_DIR="$ENGINE_DIR/target/apple-${PLATFORM_NAME:-unknown}"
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
  if [ "$PLATFORM_NAME" = "macosx" ]; then
    # macOS: keep Xcode's SDKROOT and MACOSX_DEPLOYMENT_TARGET. C dependencies
    # (libwebp, liblzma, zstd…) need the SDK headers, and host build scripts
    # are macOS too, so the same SDK serves both.
    cargo build --release --lib --target "$T" --manifest-path "$ENGINE_DIR/Cargo.toml" --target-dir "$TARGET_DIR"
  else
    # iOS: Xcode's iPhoneOS SDKROOT would break cargo's host (macOS) build
    # scripts; cc-rs finds the iOS SDK itself. Keep IPHONEOS_DEPLOYMENT_TARGET.
    env -u SDKROOT -u MACOSX_DEPLOYMENT_TARGET \
      cargo build --release --lib --target "$T" --manifest-path "$ENGINE_DIR/Cargo.toml" --target-dir "$TARGET_DIR"
  fi
  LIBS="$LIBS $TARGET_DIR/$T/release/libfileforge_engine.a"
done
mkdir -p "$BUILT_PRODUCTS_DIR"
lipo -create $LIBS -output "$BUILT_PRODUCTS_DIR/libfileforge_engine.a"
