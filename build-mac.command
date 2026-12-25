#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="$PWD/target"
cargo test --locked --manifest-path core/Cargo.toml
cargo build --release --locked
bundle=dist/Campfire.app/Contents
mkdir -p "$bundle/MacOS" "$bundle/Resources"
cp assets/Campfire.icns "$bundle/Resources/Campfire.icns"
cp target/release/campfire "$bundle/MacOS/Campfire"
cat > "$bundle/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Campfire</string>
<key>CFBundleName</key><string>Campfire</string>
<key>CFBundleIconFile</key><string>Campfire.icns</string>
<key>CFBundleIdentifier</key><string>local.campfire.checkpoints</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>5</string>
<key>CFBundleShortVersionString</key><string>0.2.1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - dist/Campfire.app
touch dist/Campfire.app
echo "Built dist/Campfire.app"
