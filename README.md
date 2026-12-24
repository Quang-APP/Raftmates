# Raftmates

App quản lý công việc cho nhóm nhỏ: issue, board, cycle, project, bình luận, reaction, emoji riêng của nhóm. App native cho Windows và Linux, viết bằng Rust và GPUI. Dữ liệu của cả nhóm nằm trên tài khoản Cloudflare của bạn, chạy vừa trong gói miễn phí.

## Đưa lên lần đầu

Cần có [Node.js](https://nodejs.org) bản LTS (22.19 trở lên). Muốn giữ mã nguồn trên GitHub thì có thêm `git` và [GitHub CLI](https://cli.github.com).

| Linux | Windows |
| --- | --- |
| `./up.sh` | bấm đúp `up.cmd` |

Lệnh này lần lượt: tạo repo GitHub riêng tư và đẩy mã nguồn lên (bỏ qua được), rồi deploy máy chủ bằng `cf`. Bước nào thay đổi gì bên ngoài máy đều hỏi trước. Nếu chưa đăng nhập GitHub hay Cloudflare, công cụ của họ tự mở trình duyệt để bạn đăng nhập; script không hỏi mật khẩu hay token.

Cuối cùng script in ra một dòng dạng `https://be-tracker.<tên>.workers.dev/setup#…`. Mở app Raftmates, dán dòng đó vào ô địa chỉ, đặt tên nhóm và mật khẩu của bạn. Bạn là chủ nhóm.

Mời bạn bè: trong app vào **Cài đặt > Mọi người > Mời bạn bè**, chép link gửi đi. Mở link ra là thấy chỗ tải app và nút vào nhóm.

### Tự gõ từng lệnh

```sh
cd server
npm ci --omit=dev
npx cf auth login      # chỉ lần đầu
npx cf deploy
```

Lần deploy đầu tiên tạo file `server/setup-key.txt`. Mở app, dán địa chỉ mà `cf` in ra, bấm Đăng nhập; app thấy nhóm chưa có ai và hỏi khóa trong file đó. File này ở lại máy bạn, không lên GitHub hay Cloudflare (máy chủ chỉ giữ dấu vân tay của khóa).

### Xem thử trên máy mình trước

Không cần tài khoản Cloudflare, không có gì ra khỏi máy:

```sh
cd server
npm ci --omit=dev
npx cf dev                 # để cửa sổ này mở
```

Mở một cửa sổ khác, đổ dữ liệu mẫu vào (khóa là dòng cuối trong `server/setup-key.txt`):

```sh
cd server
node scripts/demo.mjs http://localhost:8787 KHÓA
```

Mở app, địa chỉ `http://localhost:8787`, tên đăng nhập `dang`, mật khẩu `con-thuyen-xanh-42`. Trên Linux, mở thêm cửa sổ thứ hai bằng `RAFTMATES_HOME=/tmp/linh ~/.local/bin/raftmates` và đăng nhập `linh` để thấy hai bên cập nhật cùng lúc.

## Cài app

- **Windows**: chạy `Raftmates-Setup.exe`. Không cần quyền quản trị. App chưa có chữ ký số nên Windows SmartScreen có thể hỏi; bấm *More info*, *Run anyway*.
- **Linux**: giải nén `raftmates-linux-x86_64.tar.gz` rồi chạy `./install.sh` trong thư mục `raftmates`. Gỡ bằng `./install.sh --remove`.

Đang dùng bản cũ tên Bè thì cài đè như trên: bộ cài gỡ Bè, còn đăng nhập và dữ liệu trên máy được giữ lại.

Cả hai file nằm sẵn trong `server/site/download` và cũng tải được từ trang của nhóm sau khi deploy.

## Cập nhật mã nguồn, push và deploy

Mọi việc đều là một lệnh, chạy trong thư mục mã nguồn đang có: `./up.sh` trên Linux, `up.cmd` trên Windows.

- **Có bản mới**: tải file `raftmates-….bundle` về thư mục Tải xuống rồi chạy lệnh trên. Script tự tìm thấy file, gộp vào mã nguồn của bạn, đẩy lên GitHub và deploy.
- **Bạn tự sửa mã**: cứ sửa rồi chạy lệnh trên. Script commit, đẩy lên GitHub và deploy.
- **Không muốn bị hỏi từng bước**: `./up.sh --yes`.

Script gộp chứ không bao giờ ghi đè hay force push. Chỗ nào bạn và bản mới cùng sửa thì nó dừng lại, giữ nguyên mã của bạn, chưa đẩy và chưa deploy gì, rồi chỉ ra file cần xem; bản mới nằm sẵn ở nhánh `ban-<số bản>` để gộp tay hoặc nhờ Claude Code gộp. Dữ liệu của nhóm giữ nguyên. App đang mở trên máy mọi người sẽ tự báo có bản mới.

Máy chỉ có file `.zip` đầy đủ thì giải nén vào thư mục mới rồi chạy lệnh trên, nhập đúng tên repo cũ.

## Khi có chuyện

- **Quay lại bản trước**: Cloudflare Dashboard > Workers & Pages > be-tracker > Deployments, bấm dấu ba chấm ở bản cũ rồi chọn Rollback. Việc này chỉ đổi mã, không đổi dữ liệu.
- **Lỡ xóa nhầm nhiều thứ**: trong app, **Cài đặt > Sao lưu, nhập, xuất**. Mỗi đêm có thay đổi là có một bản sao lưu, giữ 7 ngày gần nhất và 4 tuần. Cũng ở đó tải được toàn bộ về một file ZIP và khôi phục từ file đó.
- **Chủ nhóm quên mật khẩu**: `cd server`, `npm run new-key`, `npx cf deploy`, rồi làm theo dòng script in ra. Người khác quên thì quản trị tạo link đặt lại trong **Cài đặt > Mọi người**.
- **Hết mức miễn phí trong ngày**: app vẫn mở và sửa được trên máy, thay đổi được gửi khi mức miễn phí đếm lại lúc 7 giờ sáng giờ Việt Nam. Không phát sinh tiền, vì gói miễn phí dừng chứ không tính thêm.

Đừng đổi tên hay xóa `Hub`, `FileStore`, `Vault` trong `server/cloudflare.config.ts`, và đừng đổi `name` sau khi đã dùng: dữ liệu nằm trong đó.

## Nối với GitHub để tự deploy (không bắt buộc)

Chạy `up.sh` là đủ, phần này chỉ dành cho lúc muốn đẩy code là tự deploy. Trong Cloudflare Dashboard mở Workers & Pages > be-tracker > Settings > Builds, nối với repo, đặt thư mục gốc là `server`, lệnh deploy là `npx cf deploy`, và thêm biến build `RAFTMATES_SETUP_KEY` bằng nội dung file `setup-key.txt`. Cách này chưa được chạy thử với bộ mã này; tài liệu của `cf` về chạy tự động: https://developers.cloudflare.com/cf/ci/

## Sửa mã nguồn

```
server/   máy chủ: một Worker và ba Durable Object dùng SQLite (TypeScript)
app/      app: Rust, GPUI; app/core là phần không có giao diện (đồng bộ, dữ liệu, nén ảnh)
app/vendor  vài thư viện của GPUI có sửa, xem app/vendor/PATCHES.md
```

```sh
cd server && npm ci && npm test        # kiểm thử máy chủ
npx cf dev                             # máy chủ trên máy mình, không đụng tới Cloudflare
cd app && cargo test --profile fast --workspace    # kiểm thử app, gồm cả bấm và gõ trên giao diện thật
cargo run --profile fast               # chạy thử app
tools/release.sh                       # build bộ cài Linux và Windows vào server/site/download
```

Build trên Linux cần Rust 1.95 trở lên, `clang` và các gói `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev`; lúc chạy cần `libvulkan1`. Build bản Windows từ Linux cần thêm `mingw-w64`, `nsis` và `rustup target add x86_64-pc-windows-gnu`.

Tác giả các commit có sẵn để trung tính. Đặt tên của bạn trước khi commit: `git config user.name "Tên"`, `git config user.email "ban@example.com"`.

Giấy phép: Apache-2.0. Giấy phép của font, icon và thư viện nằm trong `licenses.txt` của mỗi bộ cài.
