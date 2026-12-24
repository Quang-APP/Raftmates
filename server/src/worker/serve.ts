import { CHUNK } from "../shared/model";
import type { Env } from "./index";
import type { Hub } from "./hub";
import { Err, bearer, json } from "./util";

const INLINE = /^(image\/(png|jpeg|gif|webp|avif)|video\/(mp4|webm)|audio\/(mpeg|mp4|ogg|wav)|application\/pdf)$/;

/** Parses one byte range. Returns null for "whole file" and "bad" when it can't be satisfied. */
export function parseRange(h: string | null, size: number): [number, number] | null | "bad" {
  const m = h?.match(/^bytes=(\d*)-(\d*)$/);
  if (!m || (!m[1] && !m[2])) return null;
  let s: number, e: number;
  if (!m[1]) { const n = Number(m[2]); if (!n) return "bad"; s = Math.max(0, size - n); e = size - 1; }
  else { s = Number(m[1]); e = m[2] ? Math.min(Number(m[2]), size - 1) : size - 1; }
  return s >= size || s > e ? "bad" : [s, e];
}

export async function serveFile(req: Request, env: Env, hub: DurableObjectStub<Hub>, id: string): Promise<Response> {
  const a = await hub.fileFor(bearer(req), id);
  if ("error" in a) throw new Err(a.status!, a.error!);
  const inline = INLINE.test(a.mime) && !new URL(req.url).searchParams.has("download");
  const h = new Headers({
    "content-type": INLINE.test(a.mime) ? a.mime : "application/octet-stream",
    "content-disposition": `${inline ? "inline" : "attachment"}; filename="${a.name.replace(/[^\x20-\x7e]|["\\%]/g, "_")}"; filename*=UTF-8''${encodeURIComponent(a.name).replace(/['()*]/g, (c) => "%" + c.charCodeAt(0).toString(16))}`,
    "x-content-type-options": "nosniff", "cross-origin-resource-policy": "same-origin", "accept-ranges": "bytes",
    // The bytes behind an id never change, so the browser keeps them and scrolling costs no requests.
    "cache-control": "private, max-age=31536000, immutable", etag: `"${id}"`,
  });
  if (a.mime !== "application/pdf") h.set("content-security-policy", "default-src 'none'; sandbox");
  if (req.headers.get("if-none-match") === `"${id}"`) return new Response(null, { status: 304, headers: h });
  const r = parseRange(req.headers.get("range"), a.size);
  if (r === "bad") { h.set("content-range", `bytes */${a.size}`); return new Response(null, { status: 416, headers: h }); }
  const [s, e] = r ?? [0, a.size - 1];
  h.set("content-length", String(e - s + 1));
  if (r) h.set("content-range", `bytes ${s}-${e}/${a.size}`);
  if (req.method === "HEAD") return new Response(null, { status: r ? 206 : 200, headers: h });
  const body = await env.FILES.getByName(id).read(s, e);
  return new Response(body, { status: r ? 206 : 200, headers: h });
}

export async function putChunk(req: Request, env: Env, hub: DurableObjectStub<Hub>, id: string, n: number): Promise<Response> {
  const len = Number(req.headers.get("content-length") ?? 0);
  if (len > CHUNK) throw new Err(413, "too_large");
  const a = await hub.uploadFor(bearer(req), id);
  if ("error" in a) throw new Err(a.status!, a.error!);
  const last = Math.ceil(a.size / CHUNK) - 1, want = n === last ? a.size - last * CHUNK : CHUNK;
  if (n > last) throw new Err(400, "bad_chunk");
  const b = await req.arrayBuffer();
  if (b.byteLength !== want) throw new Err(400, "bad_chunk", "The upload was cut off");
  await env.FILES.getByName(id).put(n, b);
  return json({ ok: true });
}
