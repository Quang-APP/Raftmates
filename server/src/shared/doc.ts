import { ID_RE, MAX_DOC } from "./model";

/**
 * Texts are Markdown with three additions, which hold an id so a later rename never breaks them:
 *   @[Name](user:ID)   a person        #[BE-12](issue:ID)   an issue        ![name](file:ID)   an uploaded file
 *   #[Title](page:ID)  a document
 */
const TOKEN = /(@|#|!)\[((?:\\.|[^\]\\\n])*)\]\((user|issue|page|file):([0-9a-z_-]{10,40})\)/g;
const SIGN = { user: "@", issue: "#", page: "#", file: "!" } as const;

export function safeUrl(u: unknown): string | null {
  if (typeof u !== "string" || u.length > 2048) return null;
  const s = u.trim();
  if (!/^(https?:\/\/|mailto:)/i.test(s)) return null;
  try { new URL(s); return s; } catch { return null; }
}
/** Returns the text ready to store, or null when it can't be stored. */
export function cleanDoc(v: unknown): string | null {
  if (typeof v !== "string") return null;
  const s = v.replace(/\r\n?/g, "\n").replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, "").trimEnd();
  return s.length > MAX_DOC ? null : s;
}
/** What a person reads: no marks, names in place of ids. Used for search, notices and Discord. */
export function docText(s: string | null | undefined): string {
  return (s ?? "").replace(TOKEN, (_, k, name) => (k === "@" ? "@" : "") + name.replace(/\\(.)/g, "$1"))
    .replace(/^\s*(```|~~~).*$/gm, "").replace(/^\s{0,3}(#{1,6}\s+|>\s?)/gm, "").replace(/^(\s*)([-*+]|\d{1,9}[.)])\s+(\[[ xX]\]\s*)?/gm, "$1")
    .replace(/!?\[([^\]\n]*)\]\((https?:[^)\s]+)\)/g, "$1").replace(/(\*\*|__|~~|`)/g, "").replace(/\n{3,}/g, "\n\n").trim();
}
export function docIds(s: string | null | undefined, kind: "mention" | "media" | "issue" | "page"): string[] {
  const want = kind === "mention" ? "user" : kind === "media" ? "file" : kind, out = new Set<string>();
  for (const m of (s ?? "").matchAll(TOKEN)) if (m[3] === want && SIGN[want] === m[1] && ID_RE.test(m[4])) out.add(m[4]);
  return [...out];
}
/** Issues written as plain `KEY-12`. */
export function docNumbers(s: string | null | undefined, key: string): number[] {
  return [...new Set([...(s ?? "").matchAll(new RegExp(`(?<![\\p{L}\\p{N}/_-])${key}-(\\d{1,7})(?![\\p{L}\\p{N}_-])`, "gu"))].map((m) => Number(m[1])))];
}
export const isEmptyDoc = (s: string | null | undefined) => !s?.trim();
