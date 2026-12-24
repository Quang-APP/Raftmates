#!/bin/sh
# Đưa mã nguồn lên GitHub (nếu muốn) và máy chủ lên Cloudflare. Chạy lại lúc nào cũng được.
cd "$(dirname "$0")" || exit 1
if ! command -v node >/dev/null 2>&1; then
  echo "Máy chưa có Node.js. Cài bản LTS ở https://nodejs.org rồi chạy lại."
  exit 1
fi
exec node server/scripts/up.mjs "$@"
