// The key that opens a new group. It is made once, the first time this folder is deployed, and kept in setup-key.txt.
import { createHash, randomBytes } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const file = join(dirname(fileURLToPath(import.meta.url)), "..", "setup-key.txt");
/** The key in the file, or null. Only the last line counts, so a note can stand above it. */
export const read = () => (existsSync(file) ? readFileSync(file, "utf8").trim().split(/\s+/).at(-1) || null : null);
export function make() {
  const key = randomBytes(24).toString("base64url");
  writeFileSync(file, "Khóa thiết lập, dán vào app để tạo nhóm hoặc lấy lại tài khoản chủ nhóm. Dùng được một lần, đừng gửi cho ai.\n\n" + key + "\n", { mode: 0o600 });
  return key;
}
/** What the Worker gets: a fingerprint that does not give the key away. */
export const setup = (key: string = process.env.RAFTMATES_SETUP_KEY ?? read() ?? make()) => createHash("sha256").update(key).digest("base64url");
