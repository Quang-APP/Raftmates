import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { CHUNK, MAX_FILE, STORAGE_CAP, newId } from "../src/shared/model";
import { Client, invite, setup, startServer } from "./server";
let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client;
beforeAll(async () => { s = await startServer(); an = await setup(s.url); binh = await invite(an, "Bình", "binh"); }); afterAll(() => s?.stop());
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
async function up(c: Client, bytes: Uint8Array, over: any = {}) {
  const id = newId(), r = await c.post("files", { id, name: "a.png", kind: "image", size: bytes.length, ...over });
  if (r.status !== 200) return { id, ...r };
  for (let n = 0; n * CHUNK < bytes.length; n++) { const p = await c.raw("PUT", `files/${id}/${n}`, new Uint8Array(bytes.subarray(n * CHUNK, (n + 1) * CHUNK))); if (p.status !== 200) return { id, status: p.status, body: await p.json() }; }
  return { id, ...(await c.post(`files/${id}/done`)) };
}
const big = (n: number) => { const b = Buffer.alloc(n); for (let i = 0; i < n; i += 4) b.writeUInt32LE((i * 2654435761) >>> 0, i > n - 4 ? n - 4 : i); return b; };

describe("files", () => {
  it("returns exactly the bytes that went in, whole and in ranges", async () => {
    const b = big(CHUNK * 3 + 12345), r = await up(an, b, { name: "Phim câu cá.bin", kind: "file" });
    expect(r.status).toBe(200);
    const g = await an.raw("GET", "files/" + r.id);
    expect(Buffer.compare(Buffer.from(await g.arrayBuffer()), b)).toBe(0);
    expect(g.headers.get("content-disposition")).toMatch(/^attachment;.*filename\*=UTF-8''Phim%20c%C3%A2u/);
    expect(g.headers.get("cache-control")).toContain("must-revalidate"); expect(g.headers.get("vary")).toContain("Authorization");
    for (const [h, a, z] of [["bytes=0-0", 0, 0], [`bytes=${CHUNK - 5}-${CHUNK + 5}`, CHUNK - 5, CHUNK + 5], ["bytes=-100", b.length - 100, b.length - 1], [`bytes=${CHUNK * 2}-`, CHUNK * 2, b.length - 1], ["bytes=0-999999999", 0, b.length - 1]] as const) {
      const p = await an.raw("GET", "files/" + r.id, undefined, { range: h });
      expect(p.status).toBe(206); expect(p.headers.get("content-range")).toBe(`bytes ${a}-${z}/${b.length}`);
      expect(Buffer.compare(Buffer.from(await p.arrayBuffer()), b.subarray(a, z + 1)), h).toBe(0);
    }
    expect((await an.raw("GET", "files/" + r.id, undefined, { range: `bytes=${b.length}-` })).status).toBe(416);
    expect((await an.raw("GET", "files/" + r.id, undefined, { "if-none-match": `"${r.id}"` })).status).toBe(304);
  });
  it("resumes an upload that broke off", async () => {
    const b = big(CHUNK * 2 + 10), id = newId(), init = { id, name: "x", kind: "file", size: b.length };
    await an.post("files", init); await an.raw("PUT", `files/${id}/0`, new Uint8Array(b.subarray(0, CHUNK)));
    expect((await an.post(`files/${id}/done`)).body.error).toBe("incomplete");
    expect((await an.get(`files/${id}/parts`)).body).toEqual({ ready: false, parts: [[0, CHUNK]] });
    const { createHash } = await import("node:crypto");
    expect((await an.get(`files/${id}/parts?hashes=1`)).body).toEqual({ ready: false, hashes: [[0, CHUNK, createHash("sha256").update(b.subarray(0, CHUNK)).digest("hex")]] });
    expect((await an.post("files", init)).status).toBe(200);
    expect((await an.get("files/" + id)).status).toBe(404);
    for (const n of [1, 2]) await an.raw("PUT", `files/${id}/${n}`, new Uint8Array(b.subarray(n * CHUNK, (n + 1) * CHUNK)));
    expect((await an.post(`files/${id}/done`)).status).toBe(200);
    expect((await an.raw("PUT", `files/${id}/1`, new Uint8Array(b.subarray(CHUNK, 2 * CHUNK)))).status).toBe(409);
    expect((await an.get(`files/${id}/parts?hashes=1`)).body.hashes).toHaveLength(3);
  });
  it("trusts the bytes, not the name", async () => {
    const html = Buffer.from("<script>alert(1)</script>"), r = await up(an, html, { name: "cat.png" });
    expect(r.body).toMatchObject({ mime: "application/octet-stream", kind: "file" });
    const g = await an.raw("GET", "files/" + r.id);
    expect(g.headers.get("content-disposition")).toMatch(/^attachment/); expect(g.headers.get("x-content-type-options")).toBe("nosniff"); expect(g.headers.get("content-security-policy")).toContain("sandbox");
    const svg = await up(an, Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"/>'), { name: "a.svg" }); expect(svg.body.mime).toBe("application/octet-stream");
    expect((await up(an, PNG)).body).toMatchObject({ mime: "image/png", kind: "image" });
    expect((await up(an, html, { kind: "avatar" })).body.error).toBe("bad_file");
    const evil = await up(an, PNG, { name: 'a"\r\nSet-Cookie: x=1\u202egnp.exe' });
    const h = (await an.raw("GET", "files/" + evil.id)).headers; expect(h.get("set-cookie")).toBeNull(); expect(evil.body.name).not.toMatch(/[\r\n\u202e]/);
  });
  it("keeps the group's own emoji small, unique and owned", async () => {
    expect((await up(an, big(300_000), { kind: "emoji" })).status).toBe(413);
    expect((await up(an, Buffer.from("<svg/>"), { kind: "emoji" })).body.error).toBe("bad_file");
    const f = await up(binh, PNG, { kind: "emoji" }), id = newId(), other = await up(an, PNG, { kind: "emoji" });
    expect((await an.try(["emoji.create", { id, name: "vui", fileId: f.id }])).body.error).toBe("bad_file");
    expect((await binh.try(["emoji.create", { id, name: "Có dấu", fileId: f.id }])).status).toBe(400);
    await binh.ops(["emoji.create", { id, name: "vui", fileId: f.id }]);
    expect((await an.try(["emoji.create", { id: newId(), name: "vui", fileId: other.id }])).body.error).toBe("emoji_taken");
    expect((await an.get("bootstrap")).body.full.emoji).toMatchObject([{ id, name: "vui", fileId: f.id }]);
    const issue = newId();
    await an.ops(["issue.create", { id: issue, title: "emoji" }], ["issue.react", { id: issue, emoji: `:${id}:`, on: true }], ["issue.react", { id: issue, emoji: "👍🏽", on: true }], ["issue.react", { id: issue, emoji: "🇻🇳", on: true }], ["issue.react", { id: issue, emoji: "👨‍👩‍👧", on: true }]);
    for (const e of ["a", "1", "👍👍", ":" + newId() + ":", "", "<b>"]) expect((await an.try(["issue.react", { id: issue, emoji: e, on: true }])).status, e).toBe(400);
    const cu = await invite(an, "Cúc", "cuc");
    expect((await cu.try(["emoji.update", { id, name: "buon" }])).status).toBe(403);
    expect((await cu.try(["emoji.delete", { id }])).status).toBe(403);
    await an.ops(["emoji.update", { id, name: "cuoi" }], ["emoji.delete", { id }], ["issue.react", { id: issue, emoji: `:${id}:`, on: false }]);
    expect((await an.get("bootstrap")).body.full.issue.find((c: any) => c.id === issue).reactions).toEqual({ "👍🏽": [expect.any(String)], "🇻🇳": [expect.any(String)], "👨‍👩‍👧": [expect.any(String)] });
  });
  it("is for members only", async () => {
    const r = await up(an, PNG);
    expect((await new Client(s.url).get("files/" + r.id)).status).toBe(401);
    const id = newId(); await an.post("files", { id, name: "x", kind: "file", size: 5 });
    expect((await binh.raw("PUT", `files/${id}/0`, new Uint8Array(5))).status).toBe(404);
    expect((await binh.post(`files/${id}/done`)).status).toBe(404);
    expect((await binh.post("files", { id, name: "x", kind: "file", size: 5 })).status).toBe(409);
  });
  it("holds to its limits", async () => {
    expect((await an.post("files", { id: newId(), name: "x", kind: "video", size: MAX_FILE + 1 })).body.error).toBe("too_large");
    for (const bad of [{ size: 0 }, { size: 1.5 }, { size: "9" }, { kind: "exe" }, { id: "../../x" }]) expect((await an.post("files", { id: newId(), name: "x", kind: "file", size: 5, ...bad })).status).toBe(400);
    const id = newId(); await an.post("files", { id, name: "x", kind: "file", size: 5 });
    expect((await an.raw("PUT", `files/${id}/0`, new Uint8Array(6))).status).toBe(400);
    expect((await an.raw("PUT", `files/${id}/1`, new Uint8Array(5))).status).toBe(400);
    await an.call("POST", "__test/sql", `UPDATE file SET size=${STORAGE_CAP} WHERE id='${id}'`);
    expect((await an.post("files", { id: newId(), name: "x", kind: "file", size: 5 })).body.error).toBe("storage_full");
    await an.call("POST", "__test/sql", `DELETE FROM file WHERE id='${id}'`);
  });
  it("attaches, deletes, brings back, and frees the space", async () => {
    const i = newId(), f = await up(an, PNG), t = await up(an, PNG, { kind: "thumb" });
    await an.call("POST", "__test/sql", `UPDATE file SET thumbId='${t.id}' WHERE id='${f.id}'`);
    await an.ops(["issue.create", { id: i, title: "ảnh", desc: `![a.png](file:${f.id})` }]);
    const count = async () => (await an.all()).issue.find((x: any) => x.id === i).fileCount;
    expect(await count()).toBe(1);
    expect((await binh.get("files/" + f.id)).status).toBe(200);
    await an.ops(["issue.trash", { id: i }]);
    expect((await binh.get("files/" + f.id)).status).toBe(404);
    await an.ops(["issue.restore", { id: i }]);
    expect((await binh.get("files/" + f.id)).status).toBe(200);
    expect((await binh.try(["file.delete", { id: f.id }])).status).toBe(403);
    await an.ops(["file.delete", { id: f.id }]); expect(await count()).toBe(0);
    await an.ops(["file.restore", { id: f.id }]); expect(await count()).toBe(1);
    await an.ops(["file.delete", { id: f.id }]);
    expect((await binh.post("storage/purge")).status).toBe(403);
    expect((await an.post("storage/purge")).body.files).toBe(3);
    expect((await an.get("files/" + f.id)).status).toBe(404);
  });
  it("sweeps up uploads nobody used", async () => {
    const f = await up(an, PNG); await an.call("POST", "__test/sql", `UPDATE file SET createdAt=1 WHERE id='${f.id}'`);
    await an.get("__test/alarm"); expect((await an.get("files/" + f.id)).status).toBe(404);
  });
});
