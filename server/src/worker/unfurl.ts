/** Link previews. Fetching an address someone typed is risky, so every hop is checked before it is opened. */
import { safeUrl } from "../shared/doc";

/**
 * What a card shows. `closed`: there is something, but only for people who were let in. `by`: who made it, when the title doesn't say.
 * `on`: when it was posted. `big`: the picture is the point (a film, a wide picture), not a small mark beside the words.
 */
export interface Preview { title: string; description: string; site: string; image: string | null; icon: string | null; by: string; on: number | null; big: boolean; closed: boolean; /** A post has pictures that are not shown here. */ more?: boolean; /** Where the site turned this server away: the app may ask there itself and bring the answer. */ ask?: string; why?: string }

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
/** Where an address leads in the end, and what the server there said. */
async function open(url: string, accept: string, f: Fetcher_, self: string): Promise<{ r: Response; at: URL } | null> {
  let u = publicUrl(url);
  for (let hop = 0; u && hop < 6; hop++) {
    if (u.host === self) return null;
    const r = await f(u.href, {
      redirect: "manual", signal: AbortSignal.timeout(6000),
      headers: { accept, "user-agent": "Mozilla/5.0 (compatible; LinkPreview/1.0)", "accept-language": "vi,en;q=0.8" },
    });
    if (r.status < 300 || r.status >= 400) return { r, at: u };
    const l = r.headers.get("location");
    await r.body?.cancel();
    if (!l) return null;
    try { u = publicUrl(new URL(l, u).href); } catch { return null; }
    // Sent to a sign-in page: nothing behind it is for us.
    if (u && DOORS.test(u.hostname)) return { r: new Response(null, { status: 401 }), at: u };
  }
  return null;
}
export async function follow(url: string, accept: string, f: Fetcher_, self: string): Promise<Response | null> {
  const x = await open(url, accept, f, self);
  if (x && !x.r.ok) { await x.r.body?.cancel(); return null; }
  return x?.r ?? null;
}
const json = async (url: string, f: Fetcher_, self: string): Promise<{ status: number; j: any } | null> => {
  const x = await open(url, "application/json", f, self).catch(() => null);
  if (!x) return null;
  if (!x.r.ok || !x.r.body) { await x.r.body?.cancel(); return { status: x.r.status, j: null }; }
  return { status: x.r.status, j: await new Response(x.r.body.pipeThrough(cap(512 * 1024))).json().catch(() => null) };
};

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
const NAMED: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " ", hellip: "…", mdash: "—", ndash: "–", rsquo: "’", lsquo: "‘", rdquo: "”", ldquo: "“", middot: "·", bull: "•", copy: "©", reg: "®", trade: "™" };
export const plain = (s: string) => s.replace(/&(#x[\da-f]{1,6}|#\d{1,7}|[a-z]{2,6});/gi, (all, e: string) => {
  if (e[0] !== "#") return NAMED[e.toLowerCase()] ?? all;
  const n = /^#x/i.test(e) ? parseInt(e.slice(2), 16) : Number(e.slice(1));
  return n > 8 && n < 0x110000 && !(n >= 0xd800 && n < 0xe000) ? String.fromCodePoint(n) : "";
});
const cut = (s: string, max: number) => { const l = [...s]; return l.length > max ? l.slice(0, max - 1).join("").trimEnd() + "…" : s; };
const tidy = (s: unknown, max: number) => cut(plain(typeof s === "string" ? s : "").replace(/[\u0000-\u001f\u200b-\u200f\u202a-\u202e\u2066-\u2069\s]+/g, " ").trim(), max);
/** Keeps the line breaks of a post, but no more than one empty line at a time. */
const lines = (s: unknown, max: number) => cut(plain(typeof s === "string" ? s : "").split("\n").map((l) => l.replace(/[\u0000-\u001f\u200b-\u200f\u202a-\u202e\u2066-\u2069\s]+/g, " ").trim()).join("\n").replace(/\n{3,}/g, "\n\n").trim(), max);
const picture = (s: unknown, base: URL) => { try { return typeof s === "string" && s ? publicUrl(new URL(plain(s.trim()).slice(0, 2000), base).href)?.href ?? null : null; } catch { return null; } };
const when = (s: unknown) => { const n = typeof s === "string" ? Date.parse(s) : NaN; return n > 0 && n < Date.now() + 864e5 ? n : null; };

// ---- what a page says about itself
interface Page { m: Record<string, string>; title: string; icons: [number, string][]; oembed: string; words: string }
async function read(r: Response): Promise<Page> {
  const bytes = new Uint8Array(await new Response(r.body!.pipeThrough(cap(768 * 1024))).arrayBuffer());
  // Not every page is written in UTF-8: Japanese shops, old forums.
  const start = new TextDecoder("latin1").decode(bytes.subarray(0, 2048));
  const set = /charset=["']?([\w-]+)/i.exec(r.headers.get("content-type") ?? "")?.[1] ?? /<meta[^>]+charset=["']?([\w-]+)/i.exec(start)?.[1] ?? "utf-8";
  let text: string;
  try { text = new TextDecoder(set).decode(bytes); } catch { text = new TextDecoder().decode(bytes); }
  const p: Page = { m: {}, title: "", icons: [], oembed: "", words: "" };
  let seen = false;
  const out = new HTMLRewriter()
    .on("meta", { element(e) { const k = (e.getAttribute("property") ?? e.getAttribute("name") ?? e.getAttribute("itemprop") ?? "").toLowerCase(), v = e.getAttribute("content"); if (k && v && !p.m[k] && /^(og:|twitter:|article:published|description$|date$|author$|application-name$)/.test(k)) p.m[k] = v; } })
    .on("title", { element() { seen = !!p.title; }, text(t) { if (!seen && p.title.length < 400) p.title += t.text; } })
    .on("link", { element(e) {
      const rel = (e.getAttribute("rel") ?? "").toLowerCase(), href = e.getAttribute("href");
      if (!href) return;
      if (/(^|\s)alternate(\s|$)/.test(rel) && /json\+oembed/.test(e.getAttribute("type") ?? "")) p.oembed ||= href;
      if (!/(^|\s)(icon|apple-touch-icon(-precomposed)?)(\s|$)/.test(rel) || /svg/.test(e.getAttribute("type") ?? "") || /\.svg([?#]|$)/i.test(href) || /^data:/i.test(href) || p.icons.length > 20) return;
      const size = Number(/(\d+)x/i.exec(e.getAttribute("sizes") ?? "")?.[1] ?? (/apple/.test(rel) ? 180 : 32));
      // 64 is enough for the largest place it is shown at; a much larger one only costs time.
      p.icons.push([size >= 48 ? 1000 - Math.min(900, Math.abs(size - 96)) : size, href]);
    } })
    .transform(new Response(text, { headers: { "content-type": "text/html; charset=utf-8" } }));
  await out.arrayBuffer().catch(() => {});
  p.icons.sort((a, b) => b[0] - a[0]);
  return p;
}

/** Pages that only ask who is there, or that say no to anything that is not a browser. */
const DOORS = /(^|\.)(accounts\.google\.com|login\.(microsoftonline|live|yahoo)\.com|login\.salesforce\.com|id\.atlassian\.com|auth\.\w+\.\w+)$/;
const DOOR_WORDS = /^(log ?in|sign ?in|sign ?up|login|đăng nhập|ログイン|authenticat|welcome back|just a moment|attention required|access denied|are you a robot|verify you are|security check|checking your browser|request access|you need access|page not found|404\b|403\b|error\b|not found|forbidden|redirecting|loading|untitled$)/i;
const DOOR_ANY = /\b(log in or sign up|log into facebook|log in to (facebook|instagram|continue)|sign in - google|đăng nhập vào|login • instagram)\b/i;
const GONE = /^(page not found|404\b|not found)/i;

// ---- sites that say more when they are asked their own way
const host = (u: URL) => u.hostname.toLowerCase().replace(/^(www|m|mobile|vm|vt)\./, "");
const OEMBED: [RegExp, string][] = [
  [/^(youtube\.com|youtu\.be|music\.youtube\.com|youtube-nocookie\.com)$/, "https://www.youtube.com/oembed?format=json&url="],
  [/^vimeo\.com$/, "https://vimeo.com/api/oembed.json?url="],
  [/^(dailymotion\.com|dai\.ly)$/, "https://www.dailymotion.com/services/oembed?format=json&url="],
  [/^(soundcloud\.com|on\.soundcloud\.com)$/, "https://soundcloud.com/oembed?format=json&url="],
  [/^open\.spotify\.com$/, "https://open.spotify.com/oembed?url="],
  [/^tiktok\.com$/, "https://www.tiktok.com/oembed?url="],
  [/^reddit\.com$/, "https://www.reddit.com/oembed?url="],
  [/^(flickr\.com|flic\.kr)$/, "https://www.flickr.com/services/oembed/?format=json&url="],
  [/^canva\.com$/, "https://canva.com/_oembed?url="],
  [/^speakerdeck\.com$/, "https://speakerdeck.com/oembed.json?url="],
  [/^ted\.com$/, "https://www.ted.com/services/v1/oembed.json?url="],
];
const blank = (site: string): Preview => ({ title: "", description: "", site, image: null, icon: null, by: "", on: null, big: false, closed: false });

/** The words of a post on X, out of the piece of page that X hands out for other sites. */
const xAsk = (clean: string, at = "publish.x.com") => `https://${at}/oembed?omit_script=1&dnt=true&lang=en&url=${encodeURIComponent(clean)}`;
const xPost = (u: URL) => /^\/(?:i\/web\/|i\/)?(?:(\w{1,20})\/)?status(?:es)?\/(\d+)/.exec(u.pathname);
/** A card out of what X says about a post. */
function told(j: any, u: URL): Preview | null {
  if (typeof j?.html !== "string" || !/<blockquote/i.test(j.html)) return null;
  const m = xPost(u), by = /^https?:\/\/(?:www\.)?(?:x|twitter)\.com\/(\w{1,20})\/?$/.exec(typeof j.author_url === "string" ? j.author_url : "")?.[1] ?? "";
  // Written in some other way than usual: all its words, then.
  const w = readPost(j.html) ?? { text: lines(j.html.replace(/<br\s*\/?>|<\/p>/gi, "\n").replace(/<script[\s\S]*?<\/script>|<[^>]+>/gi, ""), 900), name: "", handle: by, on: null, media: false };
  if (!w.text && !w.media && !w.name) return null;
  const name = w.name || tidy(j.author_name, 80) || "@" + (w.handle || m?.[1] || "x");
  return { ...blank("X"), title: w.handle && !name.startsWith("@") ? `${name} (@${w.handle})` : name, description: w.text, on: w.on, more: w.media };
}
export function readPost(html: string): { text: string; name: string; handle: string; on: number | null; media: boolean } | null {
  const p = /<p[^>]*>([\s\S]*?)<\/p>/i.exec(html), tail = /<\/p>\s*(?:&mdash;|—)\s*([\s\S]*?)\(@(\w{1,20})\)\s*(?:<a[^>]*>([^<]*)<\/a>)?/i.exec(html);
  if (!p && !tail) return null;
  const raw = (p?.[1] ?? "").replace(/<br\s*\/?>/gi, "\n").replace(/<[^>]+>/g, "");
  const media = /\bpic\.(twitter|x)\.com\/\w+/.test(raw);
  return { text: lines(raw.replace(/\s*\bpic\.(twitter|x)\.com\/\w+/g, "").replace(/\s*https:\/\/t\.co\/\w+\s*$/g, ""), 900), name: tidy((tail?.[1] ?? "").replace(/<[^>]+>/g, ""), 80), handle: tail?.[2] ?? "", on: when(tail?.[3]), media };
}
async function post(u: URL, f: Fetcher_, self: string): Promise<Preview | null> {
  const m = xPost(u);
  if (!m) return null;
  const clean = `https://x.com/${m[1] ?? "i"}/status/${m[2]}`, ask = xAsk(clean);
  // X gives other sites the words, but the picture only where it feels like it.
  const [r, page] = await Promise.all([
    json(ask, f, self).then(async (r) => (r?.j?.html || r?.status === 404 ? r : (await json(xAsk(clean.replace("x.com", "twitter.com"), "publish.twitter.com"), f, self).then((o) => (o?.j?.html ? o : null))) ?? r)),
    open(clean, "text/html", f, self).then(async (x) => (x?.r.ok && x.r.body && /html/.test(x.r.headers.get("content-type") ?? "") ? read(x.r) : (await x?.r.body?.cancel(), null))).catch(() => null),
  ]);
  const p = told(r?.j, u), base = blank("X");
  const image = picture(page?.m["og:image"] ?? page?.m["twitter:image"], u), shown = image && /\/(media|ext_tw_video_thumb|amplify_video_thumb|tweet_video_thumb|card_img)\//.test(image) ? image : null;
  // Its page is the same empty shell for every post, so there is nothing to learn from it when X says no.
  if (!p) return r?.status === 404 ? base : { ...base, closed: r?.status === 403, ask, why: String(r?.status || "no answer") };
  return { ...p, image: shown, big: !!shown, more: p.more && !shown };
}
async function invite(u: URL, f: Fetcher_, self: string): Promise<Preview | null> {
  const code = /^(?:discord\.gg|discord\.com\/invite|discordapp\.com\/invite)\/([\w-]{2,40})/.exec(host(u) + u.pathname)?.[1];
  if (!code) return null;
  const g = (await json(`https://discord.com/api/v10/invites/${code}?with_counts=true`, f, self))?.j;
  if (!g?.guild?.name) return null;
  const n = Number(g.approximate_member_count) || 0;
  return { ...blank("Discord"), title: tidy(g.guild.name, 200), description: tidy(g.guild.description, 300), by: n ? `${n.toLocaleString("en-US")} members` : "", image: /^\d+$/.test(g.guild.id) && /^\w+$/.test(g.guild.icon ?? "") ? `https://cdn.discordapp.com/icons/${g.guild.id}/${g.guild.icon}.png?size=128` : null };
}
async function article(u: URL, f: Fetcher_, self: string): Promise<Preview | null> {
  const m = /^\/wiki\/([^?#]+)$/.exec(u.pathname);
  if (!m || !/^[a-z-]{2,12}(\.m)?\.wikipedia\.org$/.test(u.hostname)) return null;
  const j = (await json(`https://${u.hostname.replace(".m.", ".")}/api/rest_v1/page/summary/${m[1]}`, f, self))?.j;
  if (!j?.title) return null;
  return { ...blank("Wikipedia"), title: tidy(j.title, 300), description: tidy(j.extract, 400), image: picture(j.thumbnail?.source, u) };
}

/** Ends of titles that only repeat the name of the site, which the card says anyway. */
const TAILS = /\s*[-–|·•]\s*(YouTube|Google (Docs|Sheets|Slides|Forms|Drive|Maps|Photos|Tài liệu|Trang tính|Trang trình bày|Biểu mẫu|Bản đồ|ドキュメント|スプレッドシート|スライド|ドライブ)|GitHub|GitLab|Figma|Notion|Dropbox|Trello|Loom|Medium|DEV Community|Stack Overflow|Wikipedia|npm|Miro|Canva|Qiita|Zenn|Twitch|Steam|Linear|itch\.io|Pinterest|Confluence|Jira|SlideShare|Substack)\s*$/i;
/** GitHub puts everything into one line. */
function hub(p: Preview, u: URL): Preview {
  const issue = /^([\s\S]*?) (?:by (\S+) )?· (Issue|Pull Request|Discussion) #(\d+) · ([\w.-]+\/[\w.-]+)/.exec(p.title), repo = /^(?:GitHub - )?([\w.-]+\/[\w.-]+)(?:: ([\s\S]*))?$/.exec(p.title);
  if (issue) return { ...p, title: issue[1], by: [issue[5], "#" + issue[4]].join(" ") };
  if (repo && u.pathname.split("/").filter(Boolean).length <= 2) return { ...p, title: repo[1], description: p.description.replace(/ (?:- |\. )?(?:Contribute to [\w.-]+\/[\w.-]+ development by creating an account on GitHub\.?|- [\w.-]+\/[\w.-]+)$/i, "") || tidy(repo[2], 400) };
  return p;
}

/** Google keeps private files behind its sign-in page, so their coloured icon is taken from where Google keeps its pictures. */
const GOOGLE: [RegExp, string][] = [[/^drive\.google\.com/, "drive"], [/^docs\.google\.com\/document/, "docs"], [/^docs\.google\.com\/spreadsheets/, "sheets"], [/^docs\.google\.com\/presentation/, "slides"], [/^docs\.google\.com\/forms/, "forms"], [/^calendar\.google\.com/, "calendar"], [/^meet\.google\.com/, "meet"]];
export async function unfurl(url: string, f: Fetcher_, self: string): Promise<Preview | null> {
  const p = await look(url, f, self), name = p && !p.icon && GOOGLE.find(([re]) => re.test(url.replace(/^https?:\/\//i, "")))?.[1];
  return name ? { ...p, icon: `https://ssl.gstatic.com/images/branding/product/1x/${name}_2020q4_48dp.png` } : p;
}
async function look(url: string, f: Fetcher_, self: string): Promise<Preview | null> {
  const u = publicUrl(url);
  if (!u) return null;
  const h = host(u), site = u.hostname.replace(/^www\./, "");
  if (/^(x|twitter|fxtwitter|vxtwitter)\.com$/.test(h)) { const p = await post(u, f, self); if (p) return p; }
  if (/^(discord\.gg|discord(app)?\.com)$/.test(h)) { const p = await invite(u, f, self); if (p) return p; }
  if (/wikipedia\.org$/.test(h)) { const p = await article(u, f, self); if (p) return p; }

  const yt = youtubeId(url), own = OEMBED.find(([re]) => re.test(h))?.[1];
  let shut = false, ask: { ask?: string; why?: string } = {};
  if (own && u.pathname.length > 1) {
    const r = await json(own + encodeURIComponent(yt ? "https://www.youtube.com/watch?v=" + yt : url), f, self), p = r?.j && embedded(r.j, u);
    if (p?.title) return { ...p, site: p.site || site, image: yt ? `https://i.ytimg.com/vi/${yt}/hqdefault.jpg` : p.image };
    shut = r?.status === 401 || r?.status === 403;
    if (!r || r.status === 403 || r.status === 429 || r.status >= 500) ask = { ask: own + encodeURIComponent(yt ? "https://www.youtube.com/watch?v=" + yt : url), why: String(r?.status || "no answer") };
    // YouTube's page has nothing more to say about a film that its own door denies.
    if (yt) return r ? { ...blank("YouTube"), image: r.status === 404 || r.status === 400 ? null : `https://i.ytimg.com/vi/${yt}/hqdefault.jpg`, closed: shut, big: !shut && r.status !== 404 && r.status !== 400, ...ask } : { ...blank("YouTube"), ...ask };
  }

  const p = await page(u, url, h, site, shut, f, self);
  if (p?.title) return p;
  return ask.ask ? { ...(p ?? blank(site)), ...ask } : p;
}
/** What the app was told where this server was turned away. */
export function brought(url: string, j: any): Preview | null {
  const u = publicUrl(url);
  if (!u) return null;
  if (/^(x|twitter|fxtwitter|vxtwitter)\.com$/.test(host(u))) return told(j, u);
  const p = OEMBED.some(([re]) => re.test(host(u))) ? embedded(j, u) : null, yt = youtubeId(url);
  return p?.title ? { ...p, site: p.site || u.hostname.replace(/^www\./, ""), image: yt ? `https://i.ytimg.com/vi/${yt}/hqdefault.jpg` : p.image } : null;
}
/** A title that is only the name of the site says nothing about the page. */
export function bare(p: { title: string; site: string }, u: URL) {
  const t = p.title.toLowerCase().trim(), l = u.hostname.toLowerCase().replace(/^(www|m|mobile)\./, "").split(".");
  return u.pathname.length > 1 && (t === p.site.toLowerCase() || t === l.join(".") || t === l[l.length - 2]);
}
async function page(u: URL, url: string, h: string, site: string, shut: boolean, f: Fetcher_, self: string): Promise<Preview | null> {
  const x = await open(url, "text/html,application/xhtml+xml", f, self).catch(() => null);
  if (!x) return shut ? { ...blank(site), closed: true } : null;
  const { r, at } = x, stopped = [401, 403, 407, 999].includes(r.status);
  if (stopped) { await r.body?.cancel(); return { ...blank(site), closed: r.status !== 403 }; }
  if (!r.ok && r.status !== 404) { await r.body?.cancel(); return null; }
  const type = r.headers.get("content-type") ?? "";
  if (!/html/.test(type) || !r.body) {
    await r.body?.cancel();
    if (!r.ok) return null;
    let name = u.pathname.split("/").pop() || site; try { name = decodeURIComponent(name); } catch { /* as it is */ }
    const image = /^image\/(png|jpeg|gif|webp|avif)/.test(type) ? u.href : null;
    return { ...blank(site), title: tidy(name, 300), image, big: !!image };
  }
  const { m, title: head, icons, oembed } = await read(r);
  let p: Preview = {
    ...blank(tidy(m["og:site_name"] ?? m["application-name"], 80) || site),
    title: tidy(m["og:title"] ?? m["twitter:title"], 300) || tidy(head, 300),
    description: lines(m["og:description"] ?? m["twitter:description"] ?? m.description, 600),
    image: picture(m["og:image:secure_url"] ?? m["og:image"] ?? m["og:image:url"] ?? m["twitter:image"] ?? m["twitter:image:src"], at),
    icon: picture(icons[0]?.[1] ?? "/favicon.ico", at), on: when(m["article:published_time"] ?? m.date),
    big: /^(summary_large_image|player)$/.test(m["twitter:card"] ?? "") || /^video/.test(m["og:type"] ?? "") || Number(m["og:image:width"]) >= 800,
  };
  if (oembed && (!p.title || !p.image)) {
    let to = ""; try { to = new URL(plain(oembed), at).href; } catch { /* no such address */ }
    const more = to && embedded((await json(to, f, self))?.j, at);
    if (more) p = { ...p, title: p.title || more.title, image: p.image ?? more.image, by: more.by, big: p.big || more.big };
  }
  if (GONE.test(p.title) || r.status === 404) return { ...p, title: "", description: "", image: null };
  if (DOOR_WORDS.test(p.title) || DOOR_ANY.test(p.title)) return { ...p, title: "", description: "", image: null, big: false, closed: /log|sign|đăng nhập|ログイン|auth|access|welcome/i.test(p.title) };
  for (let i = 0; i < 2; i++) p.title = p.title.replace(TAILS, "");
  if (/^steampowered\.com$|(^|\.)steampowered\.com$/.test(h)) p.title = p.title.replace(/^(?:Save \d+% on |Tiết kiệm \d+% trên )/, "").replace(/ (?:on|trên) Steam$/, "");
  if (h === "github.com") p = hub(p, u);
  if (p.title.toLowerCase() === p.description.toLowerCase()) p.description = "";
  if (bare(p, u) && !p.description) p.title = "";
  // A place on the map says its name only in the address.
  const place = /\/maps\/place\/([^/@]+)/.exec(at.pathname)?.[1];
  if (place && /(^|\.)google\./.test(at.hostname)) { let n = place.replace(/\+/g, " "); try { n = decodeURIComponent(n); } catch { /* as it is */ } p = { ...p, title: tidy(n, 200), site: "Google Maps" }; }
  return p;
}
function embedded(j: any, base: URL): Preview | null {
  if (!j || typeof j !== "object") return null;
  return { ...blank(tidy(j.provider_name, 80)), title: tidy(j.title, 300), by: tidy(j.author_name, 120), image: picture(j.thumbnail_url, base), big: j.type === "video" || j.type === "photo" };
}
export function youtubeId(url: string): string | null {
  const m = url.match(/^https?:\/\/(?:www\.|m\.|music\.)?(?:youtube(?:-nocookie)?\.com\/(?:watch\?(?:[^#]*&)?v=|shorts\/|live\/|embed\/)|youtu\.be\/)([\w-]{11})(?![\w-])/i);
  return m ? m[1] : null;
}
