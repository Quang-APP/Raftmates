export class Err extends Error {
  constructor(public status: number, public code: string, message?: string, public extra?: Record<string, unknown>) { super(message ?? code); }
}
export const json = (v: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(v), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...headers } });

const te = new TextEncoder();
export const b64u = (b: ArrayBuffer | Uint8Array) => {
  let s = "";
  for (const x of b instanceof Uint8Array ? b : new Uint8Array(b)) s += String.fromCharCode(x);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
};
export const unb64u = (s: string) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
export const randomToken = (bytes = 32) => b64u(crypto.getRandomValues(new Uint8Array(bytes)));
/** Only hashes of tokens are stored, so a leaked database opens no session. */
export const sha = async (s: string) => b64u(await crypto.subtle.digest("SHA-256", te.encode(s)));
export async function sameSecret(a: string, b: string) {
  const [x, y] = await Promise.all([a, b].map((s) => crypto.subtle.digest("SHA-256", te.encode(s))));
  return crypto.subtle.timingSafeEqual(x, y);
}
export async function hmacHex(secret: string, body: ArrayBuffer) {
  const k = await crypto.subtle.importKey("raw", te.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return [...new Uint8Array(await crypto.subtle.sign("HMAC", k, body))].map((b) => b.toString(16).padStart(2, "0")).join("");
}
/** The app sends the token of its session with every request. There are no cookies, so no website can act for anyone. */
export const bearer = (req: Request): string | null => req.headers.get("authorization")?.match(/^Bearer ([\w-]{20,100})$/)?.[1] ?? null;
export async function readJson(req: Request, max = 1_000_000): Promise<any> {
  if (!(req.headers.get("content-type") ?? "").startsWith("application/json")) throw new Err(415, "bad_request", "Send JSON");
  if (Number(req.headers.get("content-length") ?? 0) > max) throw new Err(413, "too_large");
  const t = await req.text();
  if (t.length > max) throw new Err(413, "too_large");
  try { return JSON.parse(t); } catch { throw new Err(400, "bad_request", "Invalid JSON"); }
}
