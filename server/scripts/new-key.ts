// npm run new-key: for an owner who can't sign in any more. The data stays as it is.
import { make } from "./setup-key.ts";

const key = make();
console.log(`
Đã đổi khóa trong setup-key.txt. Làm tiếp hai bước:

  1. cf deploy
  2. Mở app Raftmates, dán địa chỉ nhóm kèm đoạn này vào ô địa chỉ rồi đặt mật khẩu mới:

     <địa chỉ nhóm>/recover#${key}
`);
