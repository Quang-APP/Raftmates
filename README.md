# Raftmates

App quản lý công việc cho nhóm nhỏ: issue, board, cycle, project, tài liệu, canvas, chat, gọi nhóm, share màn hình, bình luận, reaction, emoji riêng của nhóm. App native cho Windows và Linux, viết bằng Rust và GPUI. Dữ liệu của cả nhóm nằm trên tài khoản Cloudflare của bạn, chạy vừa trong gói miễn phí.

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

Cả hai tải được từ trang của nhóm sau khi deploy. Trên máy bạn chúng nằm trong `server/site/download`, ngoài git: file cập nhật mang chúng theo và `up.sh` đặt vào đó.

## Không gian riêng

Bấm vào tên nhóm ở góc trên bên trái, chọn **Tạo không gian mới**, đặt tên là xong. Không cần deploy thêm gì.

- Mỗi không gian là một nhóm tách hẳn: issue, project, tài liệu, canvas, chat, cuộc gọi, file, nhãn, thành viên, link mời và bản sao lưu đều riêng. Lúc mới tạo chỉ có mình bạn. Người ở nhóm khác không thấy nó, kể cả tên.
- Mời người: đang ở trong không gian đó thì vào **Cài đặt > Mọi người > Mời bạn bè** rồi gửi link. Ai đã có tài khoản ở nhóm đầu chỉ cần mở link và bấm **Vào**. Ai chưa có thì tạo tài khoản như thường, và chỉ thấy đúng không gian đó.
- Chuyển qua lại: menu ở tên nhóm, hoặc `Alt 1`, `Alt 2`… Tin mới ở không gian khác vẫn báo, kèm tên không gian. Đang gọi mà chuyển đi thì cuộc gọi vẫn giữ.
- Đăng nhập ở máy khác thì các không gian của bạn tự hiện ra. Mật khẩu là một, đổi ở nhóm đầu.
- Rời: menu ở tên nhóm, **Rời không gian này**. Xóa hẳn, chỉ chủ làm được: **Cài đặt > Nhóm và cycle > Xóa không gian này**, gõ lại tên để xác nhận. Xóa rồi không lấy lại được.
- Các không gian dùng chung mức miễn phí của Cloudflare: chung dung lượng file và chung lượt gọi mỗi ngày. Mỗi người tạo được tối đa 15 không gian, cả máy chủ 60.

Ai muốn vào một không gian thì app phải từ bản 1.8.0. App cũ hơn vẫn dùng nhóm đầu bình thường.

## Giao diện

Trong app vào **Cài đặt > App trên máy này**: năm giao diện (Hoàng hôn, Cực quang, Bình minh, Nhiệt đới, Thủy mặc), mỗi cái có bản sáng và tối. Cảnh biển đi theo giao diện, theo giờ trong ngày, hoặc luôn là cảnh bạn chọn. Gõ `Ctrl K` rồi "giao diện" cũng đổi được.

Trang trải rộng gần hết cửa sổ khi bạn bấm nút mũi tên ngang ở góc phải thanh trên cùng, hoặc phím `]`. Bấm lần nữa để thu lại. App nhớ lựa chọn này.

Muốn đổi icon của project hoặc bộ lọc, mở nó ra rồi bấm thẳng vào icon. Chọn được mọi emoji, cả emoji riêng của nhóm.

Icon chuyển động khi bạn rê chuột hoặc bấm vào. Nước và avatar chỉ chuyển động khi bạn đang dùng app, khoảng 12 giây không động vào thì đứng yên để đỡ tốn pin. Muốn tắt hẳn thì bật **Bớt chuyển động**.

Lúc mở app có một cảnh ngắn khoảng 2 giây, trong lúc đó app nạp dữ liệu. Bấm phím bất kỳ để bỏ qua. Tắt hẳn hoặc xem lại ở **Cài đặt > App trên máy này > Màn mở app**.

Ở mục **Âm thanh** ngay trong trang đó, chọn tiếng riêng cho việc của bạn, tin khác và lúc xong việc, chỉnh to nhỏ, hoặc tắt hết. Bấm vào một tiếng là nghe thử. Tắt nhanh: `Ctrl K` rồi gõ "am thanh".

## Bình luận trong issue

Issue nhiều bình luận thì dùng thanh ngay trên phần **Diễn biến**: chỉ xem bình luận, chỉ xem thay đổi, xếp mới nhất lên trên, thu gọn hoặc mở hết. Bình luận cũ của cuộc trao đổi dài tự gập lại, bấm vào là mở.

- **Thu gọn** một bình luận: chỉ phía bạn gọn lại, tin mới trong đó vẫn báo số.
- **Đánh dấu xong** (dấu tích tròn): chuyện đã chốt thì gọn lại cho cả nhóm, ai cũng mở lại được.
- Bấm vào thông báo, Hộp thư hay kết quả tìm kiếm là nhảy thẳng tới đúng bình luận đó.

## Tài liệu

Mục **Tài liệu** nằm ngay dưới Project ở thanh bên (phím `G` rồi `D`), dành cho ý tưởng, thiết kế game, ghi chú buổi họp. Mỗi project cũng có tab **Tài liệu** chỉ gồm trang của project đó.

- **Viết**: bấm vào chỗ muốn sửa rồi gõ. App tự lưu, bấm **Xong** hoặc `Esc` để thôi viết. Gõ `/` để chèn khối, `@` để nhắc người, `#` để nhắc issue hoặc trang khác, kéo ảnh vào là chèn ảnh.
- **Viết cùng lúc**: nhiều người mở một trang và cùng gõ được. Chữ của mỗi người được gộp lại, con trỏ của bạn đứng yên tại chỗ. Mất mạng vẫn viết được, có mạng thì app gửi và gộp sau.
- **Sắp xếp**: kéo một trang thả lên trang khác để đưa nó vào trong. Bấm chuột phải để chuyển, đổi thứ tự, thêm vào yêu thích, chép link, bỏ vào thùng rác.
- **Liên kết hai chiều**: issue được nhắc trong trang sẽ hiện trang đó ở phần **Tài liệu** của issue, và trang liệt kê các issue mà nó nhắc.
- **Lấy lại**: nút ba chấm ở góc trên có **Bản trước đây**. Trang trong thùng rác giữ 30 ngày.

## Canvas

Canvas là một loại trang trong mục **Tài liệu**: bấm **Trang mới > Canvas trống**, hoặc chọn sẵn bố cục nhìn lại, sơ đồ luồng, sơ đồ ý tưởng. Cả nhóm vẽ chung một canvas cùng lúc và thấy con trỏ của nhau.

- **Công cụ** nằm ở thanh dưới, mỗi cái một phím: `N` ghi chú, `T` chữ, `R` `O` `D` hình hộp, bầu dục, thoi (còn tam giác, lục giác, viên thuốc), `A` mũi tên, `L` đường thẳng, `P` bút, `M` bút dạ quang, `E` tẩy, `F` khung, `I` thẻ issue, `V` chọn. Bấm đúp vào công cụ để giữ nó dùng nhiều lần.
- **Di chuyển**: lăn chuột để phóng to thu nhỏ, giữ phím cách rồi kéo (hoặc kéo bằng chuột giữa) để đi chỗ khác. Bàn di hai ngón thì kéo và chụm. `1` xem toàn bộ, `0` về cỡ thật, `2` xem phần đang chọn.
- **Nối**: mũi tên thả vào một vật là dính vào vật đó và đi theo nó. Chọn một vật rồi bấm chấm tròn bên cạnh, hoặc `Tab`, để có ngay vật tiếp theo đã nối sẵn.
- **Vẽ hình bằng bút**: vẽ một vòng tròn, hình hộp, hình thoi hoặc tam giác rồi giữ yên nửa giây, nét vẽ thành hình thật.
- **Issue**: dán link issue vào là có thẻ, thẻ luôn đúng trạng thái mới nhất, bấm đúp để mở. Chuột phải vào ghi chú, chọn **Biến thành issue**: ghi chú thành issue, thẻ nằm đúng chỗ cũ.
- **Ảnh**: dán hoặc kéo thả vào. Chữ dán vào thành ghi chú.
- **Gọn gàng**: kéo thì có vạch căn thẳng (giữ `Ctrl` để tắt). Chuột phải có xếp gọn, căn thẳng, cách đều, nhóm (`Ctrl G`), khóa (`Ctrl L`), lên trên, xuống dưới. Kéo khung là kéo cả đồ bên trong. Giữ `Alt` khi kéo để nhân đôi.

Một canvas chứa tối đa 8000 vật. Bấm `?` để xem đủ phím tắt.

## Chat

Mục **Chat** nằm dưới Tài liệu ở thanh bên (phím `G` rồi `R`). Mỗi chuyện một nhóm chat, ví dụ Xàm xí, Ý tưởng, Đặt tên game: bấm dấu cộng cạnh chữ Chat để tạo, chọn icon, ghi nhóm nói về chuyện gì, cho cả nhóm hay chỉ vài người. Bấm vào avatar của ai là nhắn riêng với người đó, bấm **Ghi chú** là chỗ ghi cho riêng mình.

- **Biết ai đang làm gì**: thấy ai đang gõ, ai đã đọc tới đâu (avatar nhỏ dưới tin), ai đang mở app. Chuột phải vào tin, chọn **Ai đã xem** để xem cả người chưa đọc.
- **Tin nhắn**: trả lời đúng một tin, thả cảm xúc, sửa (`↑` để sửa tin cuối), xóa, ghim, chuyển tiếp, chép link tới đúng tin đó. Viết được **đậm**, danh sách, ô đánh dấu, mã. `@tên` để gọi một người, `@Mọi người` để gọi cả nhóm.
- **Ảnh, video, file**: dán, kéo thả hoặc bấm kẹp giấy. App nén ảnh và video trước khi gửi. Nút ảnh ở góc trên liệt kê mọi file từng gửi trong nhóm.
- **Bình chọn**: nút biểu đồ cạnh ô viết, hoặc phím `P`. Chọn một hay chọn nhiều, giấu tên người chọn, cho người khác thêm lựa chọn, tự đóng sau một giờ tới một tuần.
- **Gắn với việc**: gõ `#` để đưa issue vào tin, thẻ hiện đúng trạng thái mới nhất. Chuột phải vào tin rồi **Tạo issue từ tin này**. Nút chat ở trang project mở nhóm chat của project đó.
- **Tin chưa đọc**: mở nhóm là đứng ngay ở tin đầu tiên chưa đọc. **Chưa đọc từ đây** để lát nữa đọc lại.
- **Tìm**: `Ctrl F` tìm trong nhóm, `Ctrl K` tìm trong mọi tin nhắn. Gõ không dấu cũng ra.
- **Báo tin**: mỗi nhóm chọn riêng báo mọi tin, chỉ khi nhắc tới mình, hoặc không báo. Đổi tiếng báo ở **Cài đặt > App trên máy này**.
- **Mất mạng**: vẫn đọc được các tin đã mở và viết tiếp được. Có mạng thì app tự gửi.

`Alt ↑` `Alt ↓` đổi nhóm, thêm `Shift` thì chỉ qua nhóm có tin mới. Người có quyền chỉ xem vẫn nhắn và bình chọn được, nhưng không tạo nhóm và không gửi file.

## Gọi nhóm, share app và màn hình

Mở một nhóm chat hoặc tin nhắn riêng rồi bấm nút điện thoại ở góc trên. Trong nhóm thì ai muốn vào lúc nào cũng được, tên người đang gọi hiện ngay dưới nhóm ở thanh bên. Tin nhắn riêng thì máy bên kia đổ chuông.

- **Giọng nói:** app tự lọc ồn, chống vọng và cân độ lớn. Bấm vào tên một người để chỉnh to nhỏ riêng cho người đó. Muốn giữ phím mới nói thì đổi ở **Cài đặt > Gọi thoại và camera**, ở đó cũng thử được mic.
- **Share app hoặc màn hình:** bấm nút share là thấy ngay các app đang mở kèm hình xem trước, chọn một app thì người khác chỉ thấy cửa sổ đó, kể cả khi nó bị cửa sổ khác che, và chỉ nghe tiếng của app đó. Muốn thì vẫn chọn được cả màn hình. Mũi tên nhỏ cạnh nút share để đổi sang app khác mà không phải dừng. Có 720p tới cỡ gốc, 15, 30 hoặc 60 hình mỗi giây. **Chữ rõ nét** hợp với code và tài liệu, **Mượt** hợp với game và phim. Người khác bấm **Xem stream** mới nhận hình, nên không ai xem thì không tốn mạng.
- **Nhạc và app khác giữ nguyên độ lớn:** vào cuộc gọi hay có thông báo, app không làm nhỏ tiếng gì khác.
- **Camera:** bật tắt bất cứ lúc nào. Không mở phần cuộc gọi ra thì app cũng không tải hình.
- **Tương tác:** thả emoji bay (cả emoji riêng của nhóm), 12 tiếng vui, giơ tay. Ai không thích tiếng vui thì tắt riêng phía mình.
- **Vừa gọi vừa làm:** đi sang trang khác thì cuộc gọi vẫn chạy, màn hình đang xem thu nhỏ vào góc. `F11` xem đầy màn hình.

Phím tắt, dùng được cả lúc đang gõ: `Ctrl Shift M` tắt mở mic, `D` tắt mở tiếng, `V` camera, `S` share màn hình, `H` giơ tay, `E` rời cuộc gọi.

Tiếng và hình đi thẳng từ máy này sang máy kia, có mã hóa. Máy chủ của nhóm chỉ giúp các máy tìm thấy nhau nên không tốn thêm đồng nào. Đổi lại, người share gửi hình cho từng người xem: 5 người xem màn hình 1080p thì cần khoảng 10 tới 15 Mbps chiều tải lên, mạng yếu hơn thì app tự giảm nét.

Có những mạng chặn không cho hai máy nối thẳng. Khi đó app tự nhờ router mở cổng, rồi đi vòng qua máy của người thứ ba trong cuộc gọi, và nếu không còn ai thì đi vòng qua máy chủ Cloudflare của nhóm. Bạn không cần chỉnh gì: tên người đó hiện thêm chữ **nối qua máy chủ**, tiếng trễ hơn một chút và màn hình bớt nét. Nội dung vẫn khóa ở hai đầu, máy chủ không nghe hay xem được.

Đường qua máy chủ có mức dùng mỗi ngày để phần còn lại của app không bao giờ hết lượt miễn phí: khoảng hơn một tiếng rưỡi nếu lúc nào cũng có người nói, im lặng thì tốn ít hơn nhiều. Xem đã dùng bao nhiêu ở **Cài đặt > Dung lượng**, 7 giờ sáng đếm lại. Nối thẳng thì không tính.

Một cuộc gọi có tối đa 12 người. Trên Linux dùng Wayland, bạn chọn một app hay cả màn hình rồi hệ thống hiện danh sách để bấm, và phím giữ để nói chỉ chạy khi app đang ở trước mặt. Trên Windows, nếu máy hỏi có cho Raftmates dùng mạng không thì bấm **Cho phép**.

## Link

Dán link vào chat, bình luận, mô tả issue, tài liệu hay canvas thì app hiện luôn trang đó nói gì.

- **Bài trên X:** hiện đủ chữ, người viết, ngày đăng. X hiếm khi cho lấy ảnh, lúc đó thẻ ghi là bài có ảnh hoặc video.
- **Video, nhạc:** ảnh bìa, tên và kênh của YouTube, TikTok, Vimeo, Spotify, SoundCloud.
- **Google Drive, Docs, Sheets, Slides, Forms:** đúng icon của từng loại, tên file và ảnh thu nhỏ. File chưa mở cho người có link thì chỉ hiện icon kèm ổ khóa, vì Google không cho ai ngoài xem.
- **GitHub, Figma, Notion, Discord, Steam, Wikipedia, Facebook, Zalo và hơn 100 dịch vụ khác:** có icon riêng. Trang nào không có trong danh sách thì dùng icon của chính trang đó.
- **Link trong nhóm mình:** hiện issue, tài liệu hay nhóm chat đó như trong app.

Dán nhiều link cùng lúc thì mỗi link là một thẻ nhỏ. Bấm chuột phải vào thẻ để chép link, lấy lại xem trước, hoặc ẩn thẻ trong tin nhắn của mình. Muốn thẻ gọn hơn hay tắt hẳn: Cài đặt > App trên máy này > Xem trước link.

Máy chủ của nhóm là bên đi hỏi trang web, mỗi link một lần cho cả nhóm, nên trang đó không biết ai trong nhóm đang xem và vẫn nằm trong gói miễn phí. Trang nào từ chối máy chủ, như X hay Reddit đôi khi làm, thì app của người đang xem hỏi thẳng trang đó bằng cổng công khai của họ, rồi chia lại thẻ cho cả nhóm.

## Cho AI agent quản lý issue

Máy chủ có sẵn MCP ở địa chỉ `https://<địa chỉ nhóm>/mcp`, nên Claude Code, Codex, Cursor và các app hỗ trợ MCP đọc, tạo, sửa được issue thay bạn.

1. Trong app vào **Cài đặt > AI agent > Tạo khóa**.
2. Chép dòng lệnh cho Claude Code, chạy một lần trong terminal. App khác thì điền địa chỉ và header hiện ở đó.
3. Có nhiều không gian thì vẫn chỉ cần một khóa, tạo ở nhóm đầu. Nói tên không gian với agent, ví dụ "tạo issue này ở Dự án riêng", hoặc đưa mã hay link issue là nó tự tìm đúng chỗ. Không nói gì thì agent làm ở nhóm đầu. Ở mỗi không gian agent có quyền đúng như bạn ở đó; không gian bạn không tham gia thì nó không thấy. Khóa đã tạo từ trước dùng được luôn, chỉ cần mở lại agent. Khóa tạo bên trong một không gian ở bản 1.8.0 thì vẫn chỉ dùng ở đó.
4. Nhờ agent: "Tạo issue cho lỗi này trên Raftmates", "Tuần này project nào đang trễ?"…

Agent làm được:

- **Issue**: tìm, đọc, tạo (cả từ mẫu), sửa một hoặc 50 issue một lần, việc con, chặn nhau, link, bỏ vào thùng rác và lấy lại, xem lịch sử.
- **Nhãn, trạng thái, project, milestone, cycle**: tạo, đổi tên, đổi màu, xếp nhóm, kết thúc cycle, viết báo cáo project.
- **Ảnh và file**: dán ảnh vào Claude Code rồi bảo "tạo issue kèm ảnh này", agent tải ảnh lên và đặt vào mô tả hoặc bình luận. Agent cũng xem được ảnh và file chữ có sẵn trong issue. Mỗi file tối đa 25 MB. Nếu agent báo không thấy file của ảnh vừa dán thì lưu ảnh ra máy rồi đưa đường dẫn cho nó.
- **Tài liệu**: liệt kê, đọc, tạo, sửa từng đoạn hoặc viết thêm, bỏ vào thùng rác. Có người đang viết cùng thì chữ của họ vẫn được giữ.
- **Canvas**: đọc mọi thứ trên canvas, thêm, sửa, nối, xóa, ví dụ "vẽ sơ đồ luồng đăng nhập lên một canvas mới".
- **Chat**: đọc, tìm, nhắn, tạo bình chọn và thả cảm xúc trong các nhóm chat mà người tạo khóa đang ở, ví dụ "tóm tắt chat hôm nay". Agent không đọc được chat riêng giữa hai người.
- **Trao đổi**: bình luận, nhắc `@tên`, thả cảm xúc, đọc hộp thư, xem tiến độ của project hoặc cycle.

Agent chỉ có quyền như người tạo khóa, và việc nó làm hiện kèm tên khóa. Khóa có thể đặt chỉ đọc. Agent không xóa hẳn được gì, không mời người, không đổi vai trò, không đụng tới sao lưu. Mỗi khóa sửa tối đa 120 lần một phút và 2000 lần một ngày, để một agent chạy sai không dùng hết mức miễn phí. Khóa giống mật khẩu: đừng gửi cho ai, lỡ lộ thì xóa trong app.

Claude trên web và điện thoại chưa nối được, vì ở đó cần kiểu đăng nhập khác (OAuth).

## Cập nhật mã nguồn, push và deploy

Mọi việc đều là một lệnh, chạy trong thư mục mã nguồn đang có: `./up.sh` trên Linux, `up.cmd` trên Windows.

- **Có bản mới**: tải file `raftmates-….bundle` về thư mục Tải xuống rồi chạy lệnh trên. Script tự tìm thấy file, gộp vào mã nguồn của bạn, lấy bộ cài mới ra, đẩy mã nguồn lên GitHub và deploy.
- **Bạn tự sửa mã**: cứ sửa rồi chạy lệnh trên. Script commit, đẩy lên GitHub và deploy.
- **Không muốn bị hỏi từng bước**: `./up.sh --yes`.

Script gộp chứ không bao giờ ghi đè hay force push. Chỗ nào bạn và bản mới cùng sửa thì nó dừng lại, giữ nguyên mã của bạn, chưa đẩy và chưa deploy gì, rồi chỉ ra file cần xem; bản mới nằm sẵn ở nhánh `ban-<số bản>` để gộp tay hoặc nhờ Claude Code gộp. Dữ liệu của nhóm giữ nguyên. App đang mở trên máy mọi người sẽ tự báo có bản mới.

Tải mã nguồn từ GitHub về một máy khác thì chưa có bộ cài. Đặt file `raftmates-….bundle` của bản đó vào thư mục Tải xuống rồi chạy lệnh trên, script lấy ra giúp; thiếu bộ cài thì nó hỏi trước khi deploy.

Máy chỉ có file `.zip` đầy đủ thì giải nén vào thư mục mới rồi chạy lệnh trên, nhập đúng tên repo cũ.

## Khi có chuyện

- **Quay lại bản trước**: Cloudflare Dashboard > Workers & Pages > be-tracker > Deployments, bấm dấu ba chấm ở bản cũ rồi chọn Rollback. Việc này chỉ đổi mã, không đổi dữ liệu.
- **Lỡ xóa nhầm nhiều thứ**: trong app, **Cài đặt > Sao lưu, nhập, xuất**. Mỗi đêm có thay đổi là có một bản sao lưu, giữ 7 ngày gần nhất và 4 tuần. Cũng ở đó tải được toàn bộ về một file ZIP và khôi phục từ file đó.
- **Chủ nhóm quên mật khẩu**: `cd server`, `npm run new-key`, `npx cf deploy`, rồi làm theo dòng script in ra. Người khác quên thì quản trị tạo link đặt lại trong **Cài đặt > Mọi người**.
- **Hết mức miễn phí trong ngày**: app vẫn mở và sửa được trên máy, thay đổi được gửi khi mức miễn phí đếm lại lúc 7 giờ sáng giờ Việt Nam. Không phát sinh tiền, vì gói miễn phí dừng chứ không tính thêm.

Đừng đổi tên hay xóa `Hub`, `FileStore`, `Vault` trong `server/cloudflare.config.ts`, và đừng đổi `name` sau khi đã dùng: dữ liệu nằm trong đó.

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

Build trên Linux cần Rust 1.95 trở lên, `clang`, `cmake`, `nasm` và các gói `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev`; lúc chạy cần `libvulkan1`. Build bản Windows từ Linux cần thêm `mingw-w64`, `nsis` và chạy `rustup toolchain install $(sh app/win.sh --toolchain) --target x86_64-pc-windows-gnu` từ thư mục gốc.

Bản 1.8.3 tạm ghim riêng Rust Windows-GNU ở 1.100.1: Rust 1.101 đổi cách dùng TLS, còn linker GNU trên Ubuntu 24.04 tạo sai relocation trong mã máy, dẫn đến app crash lúc khởi động khi Windows bật ASLR. Không tắt ASLR. Khi nâng Rust, cần chuyển sang toolchain Windows được hỗ trợ (GNU binutils ≥ 2.44, GCC ≥ 14.2, MinGW-w64 ≥ 12, hoặc MSVC), chạy `app/tools/verify_windows_pe.py` trên file EXE và test khởi động từ installer thật trên Windows trước khi phát hành.

Tác giả các commit có sẵn để trung tính. Đặt tên của bạn trước khi commit: `git config user.name "Tên"`, `git config user.email "ban@example.com"`.

Giấy phép: Apache-2.0. Giấy phép của font, icon và thư viện nằm trong `licenses.txt` của mỗi bộ cài.
