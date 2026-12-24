#!/bin/sh
# Cài Raftmates cho riêng tài khoản này. Không cần sudo, không đụng gì ngoài ~/.local.
#   ./install.sh            cài hoặc cập nhật
#   ./install.sh --remove   gỡ app (dữ liệu của nhóm vẫn ở trên máy chủ)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data="${XDG_DATA_HOME:-$HOME/.local/share}"
home="$HOME/.local/lib/raftmates"
icons="$data/icons/hicolor"

if [ "${1:-}" = "--remove" ]; then
    rm -f "$home/raftmates" "$HOME/.local/bin/raftmates" "$data/applications/raftmates.desktop" "$icons/scalable/apps/raftmates.svg" "$icons/256x256/apps/raftmates.png"
    rmdir "$home" 2>/dev/null || true
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" 2>/dev/null || true
    echo "Đã gỡ Raftmates. Muốn xóa cả dữ liệu lưu trên máy: ${data}/raftmates"
    exit 0
fi

mkdir -p "$home" "$HOME/.local/bin" "$data/applications" "$icons/256x256/apps"
# Bản mới thay bản cũ trong một bước, kể cả khi app đang mở.
install -m 755 "$here/raftmates" "$home/raftmates.new"
mv -f "$home/raftmates.new" "$home/raftmates"
ln -sf "$home/raftmates" "$HOME/.local/bin/raftmates"
# Đến bản 1.1.0 icon là file svg.
rm -f "$icons/scalable/apps/raftmates.svg"
install -m 644 "$here/raftmates.png" "$icons/256x256/apps/raftmates.png"
sed "s|^Exec=.*|Exec=\"$home/raftmates\" %u|" "$here/raftmates.desktop" > "$data/applications/raftmates.desktop"
# Đến bản 1.0.0 app tên là Bè. Dữ liệu và đăng nhập của nó được Raftmates nhận lại khi mở lần đầu.
old="$HOME/.local/lib/be"
if [ -f "$old/be" ]; then
    rm -f "$old/be" "$HOME/.local/bin/be" "$data/applications/be.desktop" "$icons/scalable/apps/be.svg" "$icons/256x256/apps/be.png"
    rmdir "$old" 2>/dev/null || true
fi
# Chỉ làm mới danh sách icon nếu máy đang dùng một danh sách.
if [ -f "$icons/icon-theme.cache" ] && command -v gtk-update-icon-cache >/dev/null 2>&1; then gtk-update-icon-cache -qtf "$icons" 2>/dev/null || true; fi
if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database "$data/applications" 2>/dev/null || true; fi
if command -v xdg-mime >/dev/null 2>&1; then xdg-mime default raftmates.desktop x-scheme-handler/raftmates 2>/dev/null || true; fi
missing=$(ldd "$home/raftmates" 2>/dev/null | awk '/not found/{print $1}' || true)
if [ -n "$missing" ]; then
    echo "Máy còn thiếu: $missing"
    echo "Trên Ubuntu, Zorin hoặc Mint: sudo apt install libxkbcommon0 libxkbcommon-x11-0 libvulkan1"
fi
echo "Đã cài Raftmates. Mở từ menu ứng dụng, hoặc chạy: $home/raftmates"
