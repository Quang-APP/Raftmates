import { DurableObject } from "cloudflare:workers";
import { scrypt, timingSafeEqual } from "node:crypto";
import { CHUNK } from "../shared/model";
import type { Env } from "./index";
import { b64u, unb64u } from "./util";

/**
 * One small object per uploaded file. The bytes sit in SQLite rows of 1.5 MiB, which keeps the app on the
 * free plan without R2 (R2 needs a paid subscription checkout, and can bill).
 */
export class FileStore extends DurableObject<Env> {
  private initialized = false;
  private ready() {
    if (this.initialized) return;
    this.ctx.storage.sql.exec(`CREATE TABLE IF NOT EXISTS chunk (n INTEGER PRIMARY KEY, b BLOB NOT NULL, sha TEXT)`);
    if (!this.ctx.storage.sql.exec(`SELECT 1 FROM pragma_table_info('chunk') WHERE name='sha'`).toArray().length) this.ctx.storage.sql.exec(`ALTER TABLE chunk ADD COLUMN sha TEXT`);
    this.initialized = true;
  }
  private async digest(b: ArrayBuffer): Promise<string> { return [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))].map((x) => x.toString(16).padStart(2, "0")).join(""); }
  async put(n: number, b: ArrayBuffer): Promise<number> {
    if (b.byteLength > CHUNK || b.byteLength === 0) throw new Error("bad chunk");
    this.ready();
    const sha = await this.digest(b);
    this.ctx.storage.sql.exec(`INSERT OR REPLACE INTO chunk (n,b,sha) VALUES (?,?,?)`, n, b, sha);
    return b.byteLength;
  }
  /** Sizes of the stored pieces, used to resume an upload and to check a finished one. */
  async sizes(): Promise<[number, number][]> {
    this.ready();
    return this.ctx.storage.sql.exec<{ n: number; s: number }>(`SELECT n, length(b) s FROM chunk ORDER BY n`).toArray().map((r) => [r.n, r.s]);
  }
  /** A retry can skip only a piece whose bytes match the caller's piece. Old uploads are checked lazily. */
  async checksums(): Promise<[number, number, string][]> {
    this.ready();
    const sql = this.ctx.storage.sql, list = sql.exec<{ n: number; s: number; sha: string | null }>(`SELECT n,length(b) s,sha FROM chunk ORDER BY n`).toArray();
    const out: [number, number, string][] = [];
    for (const r of list) {
      let sha = r.sha;
      if (!sha) {
        const old = sql.exec<{ b: ArrayBuffer }>(`SELECT b FROM chunk WHERE n=?`, r.n).toArray()[0];
        if (!old) continue;
        sha = await this.digest(old.b);
        // Don't write a digest over a concurrent replacement; old chunks are only used for this resume check.
      }
      out.push([r.n, r.s, sha]);
    }
    return out;
  }
  async head(): Promise<Uint8Array> {
    this.ready();
    const r = this.ctx.storage.sql.exec<{ b: ArrayBuffer }>(`SELECT substr(b,1,64) b FROM chunk WHERE n=0`).toArray()[0];
    return new Uint8Array(r?.b ?? 0);
  }
  /** Streams bytes start..end (inclusive), reading one piece at a time. */
  async read(start: number, end: number): Promise<ReadableStream<Uint8Array>> {
    this.ready();
    const sql = this.ctx.storage.sql;
    let pos = start;
    return new ReadableStream<Uint8Array>({
      type: "bytes" as any,
      pull(c) {
        if (pos > end) { c.close(); return; }
        const n = Math.floor(pos / CHUNK), from = pos - n * CHUNK, to = Math.min(CHUNK, end - n * CHUNK + 1);
        const r = sql.exec<{ b: ArrayBuffer }>(`SELECT b FROM chunk WHERE n=?`, n).toArray()[0];
        if (!r) { c.error(new Error("missing data")); return; }
        const part = new Uint8Array(r.b).slice(from, to);
        if (!part.byteLength) { c.error(new Error("missing data")); return; }
        pos += part.byteLength;
        c.enqueue(part);
      },
    });
  }
  async wipe() { await this.ctx.storage.deleteAll(); this.initialized = false; }
}

/**
 * Password hashing runs in an object of its own: a Worker on the free plan has 10 ms of CPU, an object has 30 s,
 * and the slow hash never holds up anyone else's work. scrypt N=2^14 r=8 p=5 is one of OWASP's recommended settings.
 */
export class Vault extends DurableObject<Env> {
  private kdf(password: string, salt: Uint8Array): Promise<Buffer> {
    return new Promise((ok, no) => scrypt(password.normalize("NFKC"), salt, 32, { N: 16384, r: 8, p: 5, maxmem: 64 << 20 }, (e, k) => (e ? no(e) : ok(k as Buffer))));
  }
  async hash(password: string): Promise<{ salt: string; hash: string }> {
    const salt = crypto.getRandomValues(new Uint8Array(16));
    return { salt: b64u(salt), hash: b64u(await this.kdf(password, salt)) };
  }
  async verify(password: string, salt: string, hash: string): Promise<boolean> {
    const k = await this.kdf(password, unb64u(salt)), h = unb64u(hash);
    return k.byteLength === h.byteLength && timingSafeEqual(k, h);
  }
}

/** The real type, read from the first bytes. Only types on this list are ever shown inside a page. */
export function sniff(b: Uint8Array): string | null {
  const s = (o: number, t: string) => [...t].every((c, i) => b[o + i] === c.charCodeAt(0));
  if (b[0] === 0x89 && s(1, "PNG")) return "image/png";
  if (b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return "image/jpeg";
  if (s(0, "GIF8")) return "image/gif";
  if (s(0, "RIFF") && s(8, "WEBP")) return "image/webp";
  if (s(0, "RIFF") && s(8, "WAVE")) return "audio/wav";
  if (s(4, "ftypavif") || s(4, "ftypavis")) return "image/avif";
  if (s(4, "ftypM4A")) return "audio/mp4";
  if (s(4, "ftypqt")) return "video/quicktime";
  if (s(4, "ftyphei") || s(4, "ftypmif1") || s(4, "ftypmsf1")) return null;
  if (s(4, "ftyp")) return "video/mp4";
  if (b[0] === 0x1a && b[1] === 0x45 && b[2] === 0xdf && b[3] === 0xa3) return "video/webm";
  if (s(0, "OggS")) return "audio/ogg";
  if (s(0, "ID3") || (b[0] === 0xff && (b[1] & 0xe6) === 0xe2)) return "audio/mpeg";
  if (s(0, "%PDF-")) return "application/pdf";
  return null;
}

/** Width and height of a picture, read from its first bytes. */
export function measure(b: Uint8Array): [number, number] | null {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength), kind = sniff(b);
  try {
    if (kind === "image/png") return [v.getUint32(16), v.getUint32(20)];
    if (kind === "image/gif") return [v.getUint16(6, true), v.getUint16(8, true)];
    if (kind === "image/webp") {
      const f = String.fromCharCode(...b.subarray(12, 16)), u24 = (o: number) => v.getUint16(o, true) | (v.getUint8(o + 2) << 16);
      if (f === "VP8X") return [u24(24) + 1, u24(27) + 1];
      if (f === "VP8L") { const n = v.getUint32(21, true); return [(n & 0x3fff) + 1, ((n >>> 14) & 0x3fff) + 1]; }
      return [v.getUint16(26, true) & 0x3fff, v.getUint16(28, true) & 0x3fff];
    }
    if (kind === "image/jpeg") for (let o = 2; ; ) {
      const m = v.getUint8(o + 1);
      if (v.getUint8(o) !== 0xff) return null;
      if (m >= 0xc0 && m <= 0xcf && m !== 0xc4 && m !== 0xc8 && m !== 0xcc) return [v.getUint16(o + 7), v.getUint16(o + 5)];
      o += 2 + v.getUint16(o + 2);
    }
  } catch { /* cut off, or not what it says */ }
  return null;
}
