/** Link previews. Fetching an address someone typed is risky, so every hop is checked before it is opened. */
import { safeUrl } from "../shared/doc";

export interface Preview { title: string; description: string; site: string; image: string | null }

/** True only for ordinary public web addresses: no private networks, no raw IPs, no odd ports, no credentials. */
export function publicUrl(u: string): URL | null {
  if (!safeUrl(u)) return null;
  const x = new URL(u);
  if (x.protocol !== "https:" && x.protocol !== "http:") return null;
  if (x.username || x.password || (x.port && x.port !== "80" && x.port !== "443")) return null;
  const h = x.hostname.toLowerCase().replace(/\.$/, "");
  if (!h.includes(".") || h.includes(":") || h.startsWith("[")) return null;
  if (/^[\d.]+$/.test(h) || /^0x/.test(h) || /\.\d+$/.test(h)) return null;
  if (/(^|\.)(localhost|local|internal|intranet|lan|home|corp|arpa|test|example|invalid|onion|nip\.io|sslip\.io|localtest\.me|lvh\.me)$/.test(h)) return null;
  return x;
}

type Fetcher_ = (u: string, i: RequestInit) => Promise<Response>;
export async function follow(url: string, accept: string, f: Fetcher_, self: string): Promise<Response | null> {
  let u = publicUrl(url);
  for (let hop = 0; u && hop < 5; hop++) {
    if (u.host === self) return null;
    const r = await f(u.href, {
      redirect: "manual", signal: AbortSignal.timeout(6000),
      headers: { accept, "user-agent": "Mozilla/5.0 (compatible; LinkPreview/1.0)", "accept-language": "vi,en;q=0.8" },
    });
    if (r.status >= 300 && r.status < 400) {
      const l = r.headers.get("location");
      await r.body?.cancel();
      if (!l) return null;
      let next: string;
      try { next = new URL(l, u).href; } catch { return null; }
      u = publicUrl(next);
      continue;
    }
    if (!r.ok) { await r.body?.cancel(); return null; }
    return r;
  }
  return null;
}

/** Lets at most `max` bytes through, then ends the stream cleanly. */
export function cap(max: number, fail = false) {
  let n = 0;
  return new TransformStream<Uint8Array, Uint8Array>({
    transform(c, ctl) {
      n += c.byteLength;
      if (n > max) { if (fail) ctl.error(new Error("too large")); else ctl.terminate(); } else ctl.enqueue(c);
    },
  });
}
const tidy = (s: string | undefined, max: number) =>
  (s ?? "").replace(/&(amp|lt|gt|quot|#39|#x27|apos|nbsp);/g, (_, e) => (({ amp: "&", lt: "<", gt: ">", quot: '"', nbsp: " " }) as any)[e] ?? "'").replace(/\s+/g, " ").trim().slice(0, max);

export async function unfurl(url: string, f: Fetcher_, self: string): Promise<Preview | null> {
  const u = publicUrl(url);
  if (!u) return null;
  const site = u.hostname.replace(/^www\./, "");
  const yt = youtubeId(url);
  if (yt) {
    const r = await follow(`https://www.youtube.com/oembed?format=json&url=${encodeURIComponent("https://www.youtube.com/watch?v=" + yt)}`, "application/json", f, self);
    const j: any = r ? await r.json().catch(() => null) : null;
    return { title: tidy(j?.title, 300) || "YouTube", description: tidy(j?.author_name, 200), site: "YouTube", image: `https://i.ytimg.com/vi/${yt}/hqdefault.jpg` };
  }
  const r = await follow(url, "text/html,application/xhtml+xml", f, self);
  if (!r) return null;
  if (!/html/.test(r.headers.get("content-type") ?? "") || !r.body) { await r.body?.cancel(); return { title: decodeURIComponent(u.pathname.split("/").pop() || site).slice(0, 300), description: "", site, image: null }; }
  const m: Record<string, string> = {};
  let title = "";
  const out = new HTMLRewriter()
    .on("meta", { element(e) { const k = (e.getAttribute("property") ?? e.getAttribute("name") ?? "").toLowerCase(), v = e.getAttribute("content"); if (k && v && !m[k] && /^(og:|twitter:|description)/.test(k)) m[k] = v; } })
    .on("head > title", { text(t) { if (title.length < 400) title += t.text; } })
    .transform(new Response(r.body.pipeThrough(cap(512 * 1024))));
  await out.arrayBuffer().catch(() => {});
  let image: string | null = null;
  try { const i = m["og:image:secure_url"] ?? m["og:image"] ?? m["twitter:image"]; if (i) image = publicUrl(new URL(tidy(i, 2000), r.url || url).href)?.href ?? null; } catch { /* a broken picture address is only a missing picture */ }
  return {
    title: tidy(m["og:title"] ?? m["twitter:title"], 300) || tidy(title, 300) || site,
    description: tidy(m["og:description"] ?? m["twitter:description"] ?? m.description, 500), site: tidy(m["og:site_name"], 80) || site, image,
  };
}
export function youtubeId(url: string): string | null {
  const m = url.match(/^https?:\/\/(?:www\.|m\.)?(?:youtube\.com\/(?:watch\?(?:[^#]*&)?v=|shorts\/|live\/|embed\/)|youtu\.be\/)([\w-]{11})(?![\w-])/i);
  return m ? m[1] : null;
}
