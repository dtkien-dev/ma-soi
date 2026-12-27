#!/bin/sh
# Đóng gói bản Linux (.tar.gz) hoặc Windows (.zip, chạy trong Git Bash) cho chính máy đang dùng.
set -eu
cd "$(dirname "$0")/.."
cargo build --release
case "$(uname -s)" in
    Linux) exe=ma-soi out="ma-soi-linux-$(uname -m).tar.gz" ;;
    MINGW* | MSYS*) exe=ma-soi.exe out="ma-soi-windows-$(uname -m).zip" ;;
    *) echo "Máy Mac dùng scripts/bundle-macos.sh" >&2; exit 1 ;;
esac
# Bevy tìm assets/ ngay cạnh file chạy.
folder=dist/ma-soi
if [ -d "$folder" ]; then rm -r "$folder"; fi
mkdir -p "$folder"
cp "target/release/$exe" "$folder/"
cp -R assets "$folder/"
if [ "$exe" = ma-soi ]; then
    cp icons/icon.png icons/ma-soi.desktop "$folder/"
    tar -czf "dist/$out" -C dist ma-soi
else
    # tar có sẵn của Windows ghi được zip, tar của Git Bash thì không.
    "$SYSTEMROOT/System32/tar.exe" -a -cf "dist/$out" -C dist ma-soi
fi
echo "Xong: dist/$out"
