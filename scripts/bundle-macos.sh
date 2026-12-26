#!/bin/sh
# Đóng gói "Ma Sói.app" và file zip để gửi cho bạn bè dùng Mac.
set -eu
cd "$(dirname "$0")/.."
cargo build --release
app="dist/Ma Sói.app"
mkdir -p "$app/Contents/MacOS"
cp target/release/ma-soi "$app/Contents/MacOS/ma-soi"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Ma Sói</string>
    <key>CFBundleIdentifier</key><string>local.ma-soi</string>
    <key>CFBundleExecutable</key><string>ma-soi</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.1.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>LSApplicationCategoryType</key><string>public.app-category.action-games</string>
    <key>NSLocalNetworkUsageDescription</key><string>Để chơi cùng bạn bè trong cùng mạng.</string>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
ditto -c -k --keepParent "$app" dist/ma-soi-macos.zip
echo "Xong: $app và dist/ma-soi-macos.zip"
