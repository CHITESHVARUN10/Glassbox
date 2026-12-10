#!/usr/bin/env bash
#
# Build the Rust core and package it for the SwiftUI app:
#
#   core/ (cargo)  ──►  frontend/Packages/GlassboxCore/
#                         ├── GlassboxCoreFFI.xcframework   (static lib + C header + modulemap)
#                         └── Sources/GlassboxCore/GlassboxCore.swift   (UniFFI-generated)
#
# Environment:
#   PROFILE=release|debug                     (default: release)
#   TARGETS="aarch64-apple-darwin x86_64-apple-darwin"   (default: host arch only;
#                                              pass both for a universal build)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CORE="$ROOT/core"
PKG="$ROOT/frontend/Packages/GlassboxCore"
CRATE="glassbox-ffi"
LIB="libglassbox_ffi"
MODULE_FFI="GlassboxCoreFFI"
MODULE_SWIFT="GlassboxCore"

PROFILE="${PROFILE:-release}"
HOST_TARGET="$(rustc -vV | sed -n 's/^host: //p')"
TARGETS="${TARGETS:-$HOST_TARGET}"
DEPLOYMENT_TARGET="26.0"
# Don't export MACOSX_DEPLOYMENT_TARGET: it also applies to host proc-macro dylibs, which then
# fail to load ("mis-aligned LINKEDIT string pool"). Instead, pin only the C code (tree-sitter
# grammars, SQLite) built by the `cc` crate via per-target CFLAGS; otherwise it defaults to the
# *build machine's* macOS version and the app may not run on older systems. Rust objects
# default to macOS 11, which links fine into the macOS 26 app.

case "$PROFILE" in
  release) CARGO_PROFILE_FLAG="--release"; PROFILE_DIR="release" ;;
  debug)   CARGO_PROFILE_FLAG="";          PROFILE_DIR="debug" ;;
  *) echo "error: PROFILE must be 'release' or 'debug'" >&2; exit 1 ;;
esac

log() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }

command -v cargo >/dev/null || { echo "error: cargo not found (install Rust via rustup)" >&2; exit 1; }

cd "$CORE"

# 1. Compile for each target.
STATIC_LIBS=()
for target in $TARGETS; do
  rustup target list --installed | grep -qx "$target" || {
    echo "error: Rust target '$target' is not installed. Run: rustup target add $target" >&2
    exit 1
  }
  log "cargo build -p $CRATE ($PROFILE, $target)"
  cflags_var="CFLAGS_${target//-/_}"
  # shellcheck disable=SC2086
  env "$cflags_var=-mmacosx-version-min=$DEPLOYMENT_TARGET" cargo build -p "$CRATE" $CARGO_PROFILE_FLAG --target "$target"
  STATIC_LIBS+=("$CORE/target/$target/$PROFILE_DIR/$LIB.a")
done

STAGING="$CORE/target/glassbox-swift"
rm -rf "$STAGING"
mkdir -p "$STAGING/headers" "$STAGING/swift" "$STAGING/lib"

# 2. Merge architectures if needed.
if [ "${#STATIC_LIBS[@]}" -gt 1 ]; then
  log "lipo → universal static library"
  lipo -create "${STATIC_LIBS[@]}" -output "$STAGING/lib/$LIB.a"
else
  cp "${STATIC_LIBS[0]}" "$STAGING/lib/$LIB.a"
fi

# 3. Generate Swift bindings from the compiled library (UniFFI "library mode").
FIRST_TARGET="$(echo "$TARGETS" | awk '{print $1}')"
log "uniffi-bindgen → Swift"
cargo run -q -p uniffi-bindgen -- generate \
  --library "$CORE/target/$FIRST_TARGET/$PROFILE_DIR/$LIB.dylib" \
  --language swift \
  --out-dir "$STAGING/swift"

mv "$STAGING/swift/$MODULE_FFI.h" "$STAGING/headers/"
# An xcframework's headers dir must contain a file literally named module.modulemap.
mv "$STAGING/swift/$MODULE_FFI.modulemap" "$STAGING/headers/module.modulemap"

# 4. Package as an xcframework inside the local Swift package.
log "xcodebuild -create-xcframework"
rm -rf "$PKG/$MODULE_FFI.xcframework"
xcodebuild -create-xcframework \
  -library "$STAGING/lib/$LIB.a" \
  -headers "$STAGING/headers" \
  -output "$PKG/$MODULE_FFI.xcframework" >/dev/null

mkdir -p "$PKG/Sources/$MODULE_SWIFT"
cp "$STAGING/swift/$MODULE_SWIFT.swift" "$PKG/Sources/$MODULE_SWIFT/$MODULE_SWIFT.swift"

log "done → ${PKG#"$ROOT"/}"
