import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { newId } from "../src/shared/model";
import { Client, invite, setup, startServer } from "./server";
let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client;
const PNG = "base64:iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
const H = { "content-type": "text/html; charset=utf-8" }, J = { "content-type": "application/json" };
const page = (head: string, body = "") => [200, H, `<!doctype html><html><head>${head}</head><body>${body}</body></html>`];
const og = (o: Record<string, string>) => Object.entries(o).map(([k, v]) => (k.startsWith("twitter") || k === "description" ? `<meta name="${k}" content="${v}">` : `<meta property="${k}" content="${v}"/>`)).join("");
const to = (l: string, status = 302) => [status, { location: l }, ""];
const enc = encodeURIComponent;
const tweet = `<blockquote class="twitter-tweet" data-lang="en" data-dnt="true"><p lang="vi" dir="ltr">Tối nay tụi mình mở bản chơi thử &amp; mời mọi người 🎣<br><br>Ai muốn đi biển? <a href="https://twitter.com/hashtag/indiegame?src=hash">#indiegame</a> <a href="https://t.co/AbC123xyz9">pic.twitter.com/AbC123xyz9</a></p>&mdash; Bến Tàu &quot;studio&quot; (@bentau) <a href="https://twitter.com/bentau/status/1234567890?ref_src=twsrc">December 1, 2026</a></blockquote>\n\n`;
const WEB: Record<string, unknown> = {
  // X: the words come from its own door, the picture from the page when it is there
  [`https://publish.x.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc("https://x.com/bentau/status/1234567890")}`]: [200, J, JSON.stringify({ html: tweet, author_name: "Bến Tàu", type: "rich" })],
  "https://x.com/bentau/status/1234567890": page(og({ "og:title": "Bến Tàu on X", "og:image": "https://pbs.twimg.com/media/Gx1.jpg:large" })),
  [`https://publish.x.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc("https://x.com/khoa/status/5")}`]: [403, J, "{}"],
  "https://x.com/khoa/status/5": page("<title>X</title>"),
  "https://x.com/bentau": page("<title>X</title>"),
  // X turns servers away now and then, and hands everybody the same empty page.
  [`https://publish.x.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc("https://x.com/OpenBoats/status/777")}`]: [429, J, "{}"],
  [`https://publish.twitter.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc("https://twitter.com/OpenBoats/status/777")}`]: [429, J, "{}"],
  "https://x.com/OpenBoats/status/777": page("<title>X</title>" + og({ "og:site_name": "X (formerly Twitter)", "og:title": "X" })),
  [`https://publish.x.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc("https://x.com/i/status/778")}`]: [400, J, "{}"],
  [`https://publish.twitter.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc("https://twitter.com/i/status/778")}`]: [200, J, JSON.stringify({ html: tweet, author_name: "Bến Tàu" })],
  [`https://publish.x.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc("https://x.com/xoa/status/404")}`]: [404, J, "{}"],
  "https://www.reddit.com/r/ben/comments/1/ca/": [403, H, "blocked"],
  [`https://www.reddit.com/oembed?url=${enc("https://www.reddit.com/r/ben/comments/1/ca/")}`]: [429, H, "blocked"],
  [`https://publish.x.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc("https://x.com/OpenBoats/status/779")}`]: [200, J, JSON.stringify({ html: `<blockquote class="x"><div>Bài dài<br>dòng hai</div></blockquote><script async src="https://platform.x.com/widgets.js"></script>`, author_name: "Open Boats", author_url: "https://x.com/OpenBoats" })],
  "https://www.threads.net/@ben/post/1": page("<title>Threads</title>"),
  // films and music
  [`https://www.youtube.com/oembed?format=json&url=${enc("https://www.youtube.com/watch?v=abcdefghijk")}`]: [200, J, JSON.stringify({ title: "Câu cá đêm &amp; bão lớn", author_name: "Kênh Bến Tàu", type: "video", provider_name: "YouTube", thumbnail_url: "https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg" })],
  [`https://www.youtube.com/oembed?format=json&url=${enc("https://www.youtube.com/watch?v=privatefilm")}`]: [401, J, "Unauthorized"],
  [`https://www.youtube.com/oembed?format=json&url=${enc("https://www.youtube.com/watch?v=nosuchfilm1")}`]: [404, J, "Not Found"],
  [`https://open.spotify.com/oembed?url=${enc("https://open.spotify.com/track/1x")}`]: [200, J, JSON.stringify({ title: "Sóng", provider_name: "Spotify", type: "rich", thumbnail_url: "https://i.scdn.co/image/ab" })],
  [`https://www.tiktok.com/oembed?url=${enc("https://www.tiktok.com/@ben/video/77")}`]: [200, J, JSON.stringify({ title: "Mẻ cá đầu tiên #game", author_name: "Bến", provider_name: "TikTok", type: "video", thumbnail_url: "https://p16.tiktokcdn.com/a.jpeg" })],
  // Google
  "https://docs.google.com/document/d/1AbC/edit?usp=sharing": page(og({ "og:title": "Kịch bản chương 1", "og:type": "article", "og:site_name": "Google Docs", "og:image": "https://lh7.google.com/thumb=w1200-h630-p", "og:image:width": "1200" }) + `<title>Kịch bản chương 1 - Google Docs</title><link rel="shortcut icon" href="https://ssl.gstatic.com/docs/documents/images/kix-favicon.ico"><link rel="icon" sizes="192x192" href="https://ssl.gstatic.com/docs/documents/images/docs_192.png"><link rel="mask-icon" href="/x.svg">`),
  "https://drive.google.com/file/d/9Zz/view": page("<title>ban-do-dao.png - Google Drive</title>" + og({ "og:title": "ban-do-dao.png", "og:image": "https://lh3.googleusercontent.com/d/9Zz" })),
  "https://drive.google.com/drive/folders/secret": to("https://accounts.google.com/ServiceLogin?continue=x"),
  "https://maps.app.goo.gl/xyz": to("https://www.google.com/maps/place/C%E1%BA%A3ng+c%C3%A1+Th%E1%BB%8D+Quang/@16.1,108.2,17z"),
  "https://www.google.com/maps/place/C%E1%BA%A3ng+c%C3%A1+Th%E1%BB%8D+Quang/@16.1,108.2,17z": page("<title>Google Maps</title>"),
  // work
  "https://github.com/raft/oar": page(og({ "og:site_name": "GitHub", "og:title": "GitHub - raft/oar: Rows a boat across a network", "og:description": "Rows a boat across a network. Contribute to raft/oar development by creating an account on GitHub.", "og:image": "https://opengraph.githubassets.com/1/raft/oar", "twitter:card": "summary_large_image" })),
  "https://github.com/raft/oar/pull/12": page(og({ "og:site_name": "GitHub", "og:title": "Turn faster by mai · Pull Request #12 · raft/oar", "og:description": "Half the time." })),
  "https://www.figma.com/design/KEY/Boat-screens": page(og({ "og:site_name": "Figma", "og:title": "Boat screens – Figma", "og:image": "/thumb.png" })),
  "https://team.notion.site/Plan-0123456789abcdef0123456789abcdef": page("<title>Log in | Notion</title>"),
  "https://store.steampowered.com/app/42/Raft/": page(og({ "og:title": "Save 33% on Raft Night on Steam", "og:site_name": "Steam", "og:description": "Row home before the storm.", "og:image": "https://shared.steamstatic.com/a.jpg", "twitter:card": "summary_large_image" })),
  "https://discord.com/api/v10/invites/bentau?with_counts=true": [200, J, JSON.stringify({ guild: { id: "77", name: "Bến Tàu", icon: "abc", description: "Nơi nói chuyện câu cá" }, approximate_member_count: 1234 })],
  "https://vi.wikipedia.org/api/rest_v1/page/summary/C%C3%A1_thu": [200, J, JSON.stringify({ title: "Cá thu", extract: "Cá thu là tên chung của nhiều loài cá.", thumbnail: { source: "https://upload.wikimedia.org/a.jpg" } })],
  // the rest of the world
  "https://blog.vn/bai-1": page(`<title>Bài &quot;một&quot; &#8211; Blog</title><meta name="description" content="Dòng một&#10;Dòng hai">` + `<link rel="alternate" type="application/json+oembed" href="/oembed?u=1"><link rel="apple-touch-icon" href="/touch.png"><link rel="icon" type="image/svg+xml" href="/i.svg">`),
  "https://blog.vn/oembed?u=1": [200, J, JSON.stringify({ title: "x", author_name: "Mai", thumbnail_url: "https://blog.vn/t.png", type: "link" })],
  "https://blog.vn/t.png": [200, { "content-type": "image/png" }, PNG], "https://blog.vn/touch.png": [200, { "content-type": "image/png" }, PNG],
  "https://shop.jp/": [200, { "content-type": "text/html; charset=Shift_JIS" }, "base64:" + Buffer.concat([Buffer.from("<html><head><title>"), Buffer.from([0x92, 0xde, 0x82, 0xe8]), Buffer.from("</title></head></html>")]).toString("base64")],
  "https://cloud.dev/x": [403, H, "<title>Attention Required! | Cloudflare</title>"], "https://cloud.dev/y": page("<title>Just a moment...</title>"),
  "https://gone.vn/": [404, H, "<title>404</title>"], "https://ill.vn/": [500, H, ""],
  "https://loop.vn/": to("https://loop.vn/"), "https://sly.vn/": to("http://169.254.169.254/latest/meta-data"), "https://sly2.vn/": to("https://router.local/"), "https://img.vn/bien%20dem.png?x=1": [200, { "content-type": "image/png" }, PNG],
  "https://evil.vn/": page(og({ "og:title": "tên\u202e đảo​ ngược", "og:image": "http://127.0.0.1/a.png", "og:description": "x".repeat(5000) })),
};
beforeAll(async () => { s = await startServer(); an = await setup(s.url); binh = await invite(an, "Bình", "binh"); await an.raw("POST", "__test/net", WEB); }); afterAll(() => s?.stop());
const see = async (u: string, more = "") => (await an.get("preview?u=" + enc(u) + more)).body;

describe("what a link leads to", () => {
  it("shows a post on X in full, with who wrote it and when", async () => {
    for (const u of ["https://x.com/bentau/status/1234567890?s=20", "https://twitter.com/bentau/status/1234567890", "https://mobile.twitter.com/bentau/status/1234567890/photo/1"]) {
      const p = await see(u);
      expect(p, u).toMatchObject({ title: 'Bến Tàu "studio" (@bentau)', site: "X", description: "Tối nay tụi mình mở bản chơi thử & mời mọi người 🎣\n\nAi muốn đi biển? #indiegame", image: "https://pbs.twimg.com/media/Gx1.jpg:large", big: true, closed: false });
      expect(new Date(p.on).getUTCFullYear()).toBe(2026);
    }
    expect(await see("https://x.com/khoa/status/5")).toMatchObject({ title: "", site: "X", closed: true });
    // The second door, and the way of writing it without a name.
    expect(await see("https://x.com/i/web/status/778")).toMatchObject({ title: 'Bến Tàu "studio" (@bentau)', more: true });
    expect(await see("https://x.com/OpenBoats/status/779")).toMatchObject({ title: "Open Boats (@OpenBoats)", description: "Bài dài\ndòng hai" });
    expect(await see("https://x.com/xoa/status/404")).toMatchObject({ title: "", closed: false });
    expect((await see("https://x.com/xoa/status/404")).ask).toBeUndefined();
  });
  it("lets the app ask where the server was turned away, and nobody write anything else", async () => {
    const u = "https://x.com/OpenBoats/status/777", p = await see(u);
    expect(p).toMatchObject({ title: "", site: "X", why: "429", ask: `https://publish.x.com/oembed?omit_script=1&dnt=true&lang=en&url=${enc(u)}` });
    for (const j of [null, "x", {}, { html: "<b>không phải bài</b>" }, { html: 5 }]) expect((await binh.post("preview", { u, j })).body.title).toBe("");
    expect((await binh.post("preview", { u, j: { html: tweet, author_name: "Bến Tàu" } })).body).toMatchObject({ title: 'Bến Tàu "studio" (@bentau)', more: true, closed: false });
    expect((await see(u)).ask).toBeUndefined();
    // Answered once, it stays as it is. A page that needed no help takes none.
    expect((await binh.post("preview", { u, j: { html: tweet.replace("Tối nay", "Sáng mai"), author_name: "Kẻ khác" } })).body.description).toMatch(/^Tối nay/);
    expect((await binh.post("preview", { u: "https://github.com/raft/oar", j: { title: "giả" } })).body.title).not.toBe("giả");
    expect((await binh.post("preview", { u: "https://chua.vn/", j: { title: "giả" } })).body).toEqual({ title: "" });
    expect((await binh.post("preview", {})).body).toEqual({ title: "" });
    const r = "https://www.reddit.com/r/ben/comments/1/ca/";
    expect(await see(r)).toMatchObject({ title: "", ask: `https://www.reddit.com/oembed?url=${enc(r)}` });
    expect((await binh.post("preview", { u: r, j: { title: "Con cá này to quá", author_name: "ben", provider_name: "reddit" } })).body).toMatchObject({ title: "Con cá này to quá", by: "ben" });
  });
  it("does not take the name of a site for the name of a page", async () => {
    expect((await see("https://x.com/bentau")).title).toBe("");
    expect((await see("https://www.threads.net/@ben/post/1")).title).toBe("");
  });
  it("knows films and music", async () => {
    for (const u of ["https://youtu.be/abcdefghijk?t=3", "https://www.youtube.com/watch?list=1&v=abcdefghijk", "https://youtube.com/shorts/abcdefghijk", "https://music.youtube.com/watch?v=abcdefghijk"]) expect(await see(u), u).toMatchObject({ title: "Câu cá đêm & bão lớn", by: "Kênh Bến Tàu", site: "YouTube", big: true, image: "https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg" });
    expect(await see("https://youtu.be/privatefilm")).toMatchObject({ title: "", closed: true });
    expect(await see("https://youtu.be/nosuchfilm1")).toMatchObject({ title: "", closed: false, image: null });
    expect(await see("https://open.spotify.com/track/1x")).toMatchObject({ title: "Sóng", site: "Spotify", image: "https://i.scdn.co/image/ab", big: false });
    expect(await see("https://www.tiktok.com/@ben/video/77")).toMatchObject({ title: "Mẻ cá đầu tiên #game", by: "Bến", site: "TikTok", big: true });
  });
  it("names what lies on Google, and says when it is not shared", async () => {
    expect(await see("https://docs.google.com/document/d/1AbC/edit?usp=sharing")).toMatchObject({ title: "Kịch bản chương 1", site: "Google Docs", icon: "https://ssl.gstatic.com/docs/documents/images/docs_192.png", image: "https://lh7.google.com/thumb=w1200-h630-p", closed: false });
    expect(await see("https://drive.google.com/file/d/9Zz/view")).toMatchObject({ title: "ban-do-dao.png", image: "https://lh3.googleusercontent.com/d/9Zz" });
    expect(await see("https://drive.google.com/drive/folders/secret")).toMatchObject({ title: "", closed: true, image: null, icon: "https://ssl.gstatic.com/images/branding/product/1x/drive_2020q4_48dp.png" });
    expect(await see("https://maps.app.goo.gl/xyz")).toMatchObject({ title: "Cảng cá Thọ Quang", site: "Google Maps" });
  });
  it("tidies what other places say", async () => {
    expect(await see("https://github.com/raft/oar")).toMatchObject({ title: "raft/oar", description: "Rows a boat across a network.", site: "GitHub", big: true });
    expect(await see("https://github.com/raft/oar/pull/12")).toMatchObject({ title: "Turn faster", by: "raft/oar #12", description: "Half the time." });
    expect(await see("https://www.figma.com/design/KEY/Boat-screens")).toMatchObject({ title: "Boat screens", image: "https://www.figma.com/thumb.png" });
    expect(await see("https://team.notion.site/Plan-0123456789abcdef0123456789abcdef")).toMatchObject({ title: "", closed: true });
    expect(await see("https://store.steampowered.com/app/42/Raft/")).toMatchObject({ title: "Raft Night", site: "Steam", big: true });
    expect(await see("https://discord.gg/bentau")).toMatchObject({ title: "Bến Tàu", site: "Discord", by: "1,234 members", image: "https://cdn.discordapp.com/icons/77/abc.png?size=128" });
    expect(await see("https://vi.wikipedia.org/wiki/C%C3%A1_thu")).toMatchObject({ title: "Cá thu", description: "Cá thu là tên chung của nhiều loài cá.", site: "Wikipedia" });
  });
  it("reads any other page: its words, its picture, its icon", async () => {
    expect(await see("https://blog.vn/bai-1")).toMatchObject({ title: 'Bài "một" – Blog', description: "Dòng một\nDòng hai", site: "blog.vn", by: "Mai", image: "https://blog.vn/t.png", icon: "https://blog.vn/touch.png" });
    expect((await see("https://shop.jp/")).title).toBe("釣り");
    expect(await see("https://img.vn/bien%20dem.png?x=1")).toMatchObject({ title: "bien dem.png", big: true, image: "https://img.vn/bien%20dem.png?x=1" });
    for (const k of ["", "&icon=1"]) { const r = await an.raw("GET", "preview/image?u=" + enc("https://blog.vn/bai-1") + k); expect(r.status).toBe(200); expect(r.headers.get("content-type")).toBe("image/png"); expect((await r.arrayBuffer()).byteLength).toBe(70); }
    expect((await an.raw("GET", "preview/image?u=" + enc("https://never.seen/"))).status).toBe(404);
  });
  it("never takes a door for a title, and stays off private networks", async () => {
    for (const u of ["https://cloud.dev/x", "https://cloud.dev/y", "https://gone.vn/"]) expect((await see(u)).title, u).toBe("");
    for (const u of ["https://ill.vn/", "https://loop.vn/", "https://sly.vn/", "https://sly2.vn/", "https://no.where/", "http://192.168.1.1/", "http://localhost/", "https://a:b@blog.vn/", "javascript:alert(1)", "https://blog.vn:8080/", "", "https://blog.vn/" + "a".repeat(3000)]) expect(await see(u), u).toEqual({ title: "" });
    const asked = (await an.get("__test/asked")).body as string[];
    expect(asked.filter((a) => /169\.254|\.local|192\.168|localhost|127\.0|:8080/.test(a))).toEqual([]);
    const p = await see("https://evil.vn/"); expect(p.title).toBe("tên đảo ngược"); expect(p.image).toBe(null); expect([...p.description].length).toBe(600);
  });
  it("asks a page once, however many people look, and again when somebody wants news", async () => {
    await an.raw("POST", "__test/net", { ...WEB, "https://once.vn/": page("<title>Một</title>") });
    const l = await Promise.all([an, binh, an, binh].map((c) => c.get("preview?u=" + enc("https://once.vn/"))));
    expect(l.map((r) => r.body.title)).toEqual(["Một", "Một", "Một", "Một"]);
    const n = async () => ((await an.get("__test/asked")).body as string[]).filter((a) => a === "https://once.vn/").length;
    expect(await n()).toBe(1);
    await see("https://once.vn/"); await see("https://once.vn/", "&fresh=1"); expect(await n()).toBe(1);
    await an.raw("POST", "__test/net", { ...WEB, "https://once.vn/": page("<title>Hai</title>") });
    await fetch(s.url + "/api/__test/sql", { method: "POST", body: "UPDATE card SET at=at-60000" });
    expect((await see("https://once.vn/")).title).toBe("Một"); expect((await see("https://once.vn/", "&fresh=1")).title).toBe("Hai");
    // A page that is ill now keeps the words from before.
    await an.raw("POST", "__test/net", {}); await fetch(s.url + "/api/__test/sql", { method: "POST", body: "UPDATE card SET at=at-60000" });
    expect((await see("https://once.vn/", "&fresh=1")).title).toBe("Hai");
  });
  it("gives a link on an issue the words that are known", async () => {
    const id = newId(), l = newId(); await an.ops(["issue.create", { id, title: "a" }], ["link.create", { id: l, issueId: id, url: "https://github.com/raft/oar" }]);
    expect((await an.get("issue/" + id)).body.changes.find((c: any) => c.id === l).v).toMatchObject({ title: "raft/oar", site: "GitHub", hasImage: true });
  });
});
