#!/bin/sh
# Cài Bè cho riêng tài khoản này. Không cần sudo, không đụng gì ngoài ~/.local.
#   ./install.sh            cài hoặc cập nhật
#   ./install.sh --remove   gỡ app (dữ liệu của nhóm vẫn ở trên máy chủ)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data="${XDG_DATA_HOME:-$HOME/.local/share}"
home="$HOME/.local/lib/be"
icons="$data/icons/hicolor"

if [ "${1:-}" = "--remove" ]; then
    rm -f "$home/be" "$HOME/.local/bin/be" "$data/applications/be.desktop" "$icons/scalable/apps/be.svg" "$icons/256x256/apps/be.png"
    rmdir "$home" 2>/dev/null || true
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" 2>/dev/null || true
    echo "Đã gỡ Bè. Muốn xóa cả dữ liệu lưu trên máy: ${data}/be"
    exit 0
fi

mkdir -p "$home" "$HOME/.local/bin" "$data/applications" "$icons/scalable/apps" "$icons/256x256/apps"
# Bản mới thay bản cũ trong một bước, kể cả khi app đang mở.
install -m 755 "$here/be" "$home/be.new"
mv -f "$home/be.new" "$home/be"
ln -sf "$home/be" "$HOME/.local/bin/be"
install -m 644 "$here/be.svg" "$icons/scalable/apps/be.svg"
install -m 644 "$here/be.png" "$icons/256x256/apps/be.png"
sed "s|^Exec=.*|Exec=\"$home/be\" %u|" "$here/be.desktop" > "$data/applications/be.desktop"
if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database "$data/applications" 2>/dev/null || true; fi
if command -v xdg-mime >/dev/null 2>&1; then xdg-mime default be.desktop x-scheme-handler/be 2>/dev/null || true; fi
missing=$(ldd "$home/be" 2>/dev/null | awk '/not found/{print $1}' || true)
if [ -n "$missing" ]; then
    echo "Máy còn thiếu: $missing"
    echo "Trên Ubuntu, Zorin hoặc Mint: sudo apt install libxkbcommon0 libxkbcommon-x11-0 libvulkan1"
fi
echo "Đã cài Bè. Mở từ menu ứng dụng, hoặc chạy: $home/be"
