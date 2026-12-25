#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Numeric macOS build number (CFBundleVersion), separate from human-readable build identity.
BUNDLE_VERSION="8"

package_version=$(awk '
  /^\[package\]/ { in_pkg = 1; next }
  /^\[/ { in_pkg = 0 }
  in_pkg && /^version[[:space:]]*=/ {
    sub(/^[^"]*"/, "")
    sub(/".*$/, "")
    print
    exit
  }
' Cargo.toml)
short_version="${package_version%%[-+]*}"

if [[ ! "$short_version" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]]; then
  echo "Invalid macOS short version derived from Cargo.toml: $short_version" >&2
  exit 1
fi
if [[ ! "$BUNDLE_VERSION" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]]; then
  echo "Invalid macOS bundle version: $BUNDLE_VERSION" >&2
  exit 1
fi

if [[ "${1:-}" == "--print-versions" ]]; then
  printf 'package_version=%s\nshort_version=%s\nbundle_version=%s\n' \
    "$package_version" "$short_version" "$BUNDLE_VERSION"
  exit 0
fi

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo test --locked --manifest-path core/Cargo.toml
cargo build --release --locked

binary="$CARGO_TARGET_DIR/release/campfire"
build_version=$("$binary" --version)
if [[ -z "$build_version" || "${build_version%%+*}" != "$package_version" ]]; then
  echo "Built binary version '$build_version' does not match Cargo.toml '$package_version'" >&2
  exit 1
fi

bundle=dist/Campfire.app/Contents
rm -rf dist/Campfire.app
mkdir -p "$bundle/MacOS" "$bundle/Resources"
cp assets/Campfire.icns "$bundle/Resources/Campfire.icns"
cp "$binary" "$bundle/MacOS/Campfire"
cat > "$bundle/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Campfire</string>
<key>CFBundleName</key><string>Campfire</string>
<key>CFBundleIconFile</key><string>Campfire.icns</string>
<key>CFBundleIdentifier</key><string>local.campfire.checkpoints</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>${BUNDLE_VERSION}</string>
<key>CFBundleShortVersionString</key><string>${short_version}</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$bundle/Info.plist" >/dev/null
codesign --force --sign - dist/Campfire.app
touch dist/Campfire.app
echo "Built dist/Campfire.app ($build_version)"

archive="${CAMPFIRE_ARCHIVE_PATH:-}"
if [[ -z "$archive" && "$build_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+-dev([.+].*)?$ ]]; then
  arch=$(uname -m)
  archive="dist/Campfire-${build_version}-macOS-${arch}.zip"
fi
if [[ -n "$archive" ]]; then
  mkdir -p "$(dirname "$archive")"
  rm -f "$archive"
  ditto -c -k --keepParent dist/Campfire.app "$archive"
  zip -q "$archive" LICENSE THIRD_PARTY_NOTICES.txt
  echo "Packaged $archive"
fi
