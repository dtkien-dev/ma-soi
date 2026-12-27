#!/bin/sh
# Đóng gói "Ma Sói.app" và file zip cho cả máy Apple Silicon và Intel.
set -eu
cd "$(dirname "$0")/.."
arm=aarch64-apple-darwin
intel=x86_64-apple-darwin
rustup target add "$arm" "$intel"
cargo build --release --target "$arm"
cargo build --release --target "$intel"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
app="dist/Ma Sói.app"
# Dựng lại từ đầu để không sót file của bản cũ.
if [ -d "$app" ]; then rm -r "$app"; fi
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create "target/$arm/release/ma-soi" "target/$intel/release/ma-soi" \
    -output "$app/Contents/MacOS/ma-soi"
# Bevy tìm assets/ cạnh file chạy, còn codesign đòi dữ liệu phải nằm trong Resources.
cp -R assets "$app/Contents/Resources/assets"
cp icons/icon.icns "$app/Contents/Resources/icon.icns"
ln -s ../Resources/assets "$app/Contents/MacOS/assets"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Ma Sói</string>
    <key>CFBundleIdentifier</key><string>local.ma-soi</string>
    <key>CFBundleExecutable</key><string>ma-soi</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>LSApplicationCategoryType</key><string>public.app-category.action-games</string>
    <key>NSLocalNetworkUsageDescription</key><string>Để chơi cùng bạn bè trong cùng mạng.</string>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"
ditto -c -k --keepParent "$app" dist/ma-soi-macos.zip
echo "Xong: $app và dist/ma-soi-macos.zip"
