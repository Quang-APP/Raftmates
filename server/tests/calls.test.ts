import { afterAll, beforeAll, expect, it } from "vitest";
import WebSocket from "ws";
import { mix, newId } from "../src/shared/model";
import { type Client, invite, setup, startServer } from "./server";

let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, chi: Client, A: string, B: string, C: string;
const mk = async (name: string, over: any = {}, c = an) => { const id = newId(); await c.ops(["room.create", { id, name, ...over }]); return id; };
const msgs = async (room: string, c = an) => (await c.get(`room/${room}`)).body.changes.map((x: any) => x.v);
const rest = (ms: number) => new Promise((r) => setTimeout(r, ms));
async function live(c: Client) {
  const ws = new WebSocket(s.url.replace("http", "ws") + "/api/ws", { headers: { authorization: "Bearer " + c.jar } }), heard: any[] = [];
  let shut = 0;
  ws.on("message", (d, bin) => { if (bin) return; const t = String(d); if (t !== "pong") heard.push(JSON.parse(t)); });
  ws.on("close", (n) => { shut = n; });
  await new Promise((r, e) => { ws.on("open", r); ws.on("error", e); });
  const send = (x: unknown) => ws.send(JSON.stringify(x));
  send({ t: "hello", seq: (await c.get("bootstrap")).body.seq });
  const now = () => heard.filter((m) => m.t === "calls").at(-1)?.calls as any[] | undefined;
  /** Waits until the calls, as this person sees them, are so. */
  const see = async (f: (l: any[]) => boolean) => { for (let i = 0; i < 100; i++) { const l = now(); if (l && f(l)) return l; await rest(20); } throw new Error("never saw: " + f + JSON.stringify(now())); };
  const hear = async (f: (m: any) => boolean) => { for (let i = 0; i < 100; i++) { const x = heard.find(f); if (x) return x; await rest(20); } throw new Error("never heard: " + f); };
  await see(() => true);
  return { ws, heard, send, see, hear, now, shut: () => shut, join: (room: string | null, leg = "leg-" + c.jar.slice(-6), more: any = {}) => send({ t: "call", room, leg, ...more }) };
}
beforeAll(async () => {
  s = await startServer(); an = await setup(s.url); [binh, chi] = [await invite(an, "Bình", "binh"), await invite(an, "Chi", "chi")];
  [A, B, C] = await Promise.all([an, binh, chi].map(async (c) => (await c.get("state")).body.me));
});
afterAll(() => s?.stop());

it("shows who sits in a call, and carries what machines need to find each other", async () => {
  const r = await mk("Phòng gọi"), [a, b, c] = [await live(an), await live(binh), await live(chi)];
  a.join(r, "aaaa1", { f: "m" });
  const [x] = await c.see((l) => l.length === 1);
  expect(x).toMatchObject({ room: r, by: A, who: [{ u: A, leg: "aaaa1", f: "m" }] }); expect(Math.abs(Date.now() - x.at)).toBeLessThan(5000);
  b.join(r, "bbbb1"); await a.see((l) => l[0]?.who.length === 2);
  b.join(r, "bbbb1", { f: "sh<script>" }); expect((await a.see((l) => l[0].who[1]?.f)).at(0).who[1]).toEqual({ u: B, leg: "bbbb1", f: "shsc" });
  const long = "x".repeat(9000);
  a.send({ t: "sig", to: "bbbb1", d: long }); expect(await b.hear((m) => m.t === "sig")).toEqual({ t: "sig", from: "aaaa1", u: A, d: long });
  // Chi sits nowhere: nothing from Chi gets through, and nothing reaches Chi.
  c.send({ t: "sig", to: "bbbb1", d: "psst" }); a.send({ t: "sig", to: "cccc1", d: "psst" }); await rest(150);
  expect(b.heard.filter((m) => m.t === "sig")).toHaveLength(1); expect(c.heard.some((m) => m.t === "sig")).toBe(false);
  // Whoever comes later learns of it at once.
  const late = await live(chi); expect(late.now()).toMatchObject([{ room: r, by: A }]); late.ws.close();
  a.join(null); await b.see((l) => l[0]?.who.length === 1); expect(b.now()![0].by).toBe(A);
  b.join(null); await c.see((l) => !l.length);
  // Too short to be worth a line.
  expect(await msgs(r)).toEqual([]);
  c.send({ t: "at", issue: null, pad: "x".repeat(3000) }); await rest(200); expect(c.shut()).toBe(1009);
  for (const x of [a, b]) x.ws.close();
});

it("keeps calls of closed rooms among those inside", async () => {
  const r = await mk("Kín", { memberIds: [B] }), [a, b, c] = [await live(an), await live(binh), await live(chi)];
  a.join(r, "aaaa2"); await b.see((l) => l.length === 1);
  c.join(r, "cccc2"); expect(await c.hear((m) => m.t === "no")).toMatchObject({ room: r, why: "gone" });
  await rest(100); expect(c.heard.filter((m) => m.t === "calls").every((m) => !m.calls.length)).toBe(true); expect(JSON.stringify(c.heard.filter((m) => m.t !== "delta"))).not.toContain("aaaa2");
  // Sent out of the room is sent out of its call.
  b.join(r, "bbbb2"); await a.see((l) => l[0]?.who.length === 2);
  await an.ops(["room.update", { id: r, memberIds: [A] }]); 
  expect(await b.hear((m) => m.t === "no")).toMatchObject({ room: r, why: "gone" }); await a.see((l) => l[0]?.who.length === 1); await b.see((l) => !l.length);
  for (const x of [a, b, c]) x.ws.close();
});

it("lets a person sit in one place only, and come back after a broken line", async () => {
  const [r, q] = [await mk("Một"), await mk("Hai")], [a, a2, b] = [await live(an), await live(an), await live(binh)];
  a.join(r, "aaaa3"); b.join(r, "bbbb3"); const at = (await b.see((l) => l[0]?.who.length === 2))[0].at;
  a2.join(q, "aaaa4"); await a.hear((m) => m.t === "moved"); await b.see((l) => l.length === 2 && l.every((c) => c.who.length === 1));
  a2.join(r, "aaaa4"); await b.see((l) => l.length === 1 && l[0].who.length === 2); expect(b.now()![0].at).toBe(at);
  // The line breaks and is back on a new one under the same name: still one call, that began when it began.
  a2.ws.terminate(); b.ws.terminate(); await a.see((l) => !l.length);
  const b2 = await live(binh); b2.join(r, "bbbb3", { at, by: A }); expect((await a.see((l) => l.length === 1))[0]).toMatchObject({ at, by: A });
  await rest(600); expect(await msgs(r)).toEqual([]);
  // The new line may be there before the old one is known to be dead.
  const b3 = await live(binh); b3.join(r, "bbbb3"); await rest(100); expect(b2.heard.some((m) => m.t === "moved")).toBe(false); b2.ws.close(); await rest(100); expect(b3.now()).toMatchObject([{ room: r, who: [{ leg: "bbbb3" }] }]);
  b3.join(null); await a.see((l) => !l.length);
  for (const x of [a, b3]) x.ws.close();
});

it("leaves a line when a call is over, and when nobody answered", async () => {
  const r = await mk("Họp"), dm = mix(A, B), [a, b] = [await live(an), await live(binh)];
  await an.ops(["room.create", { id: dm, kind: "dm", memberIds: [B] }]);
  a.join(r, "aaaa5", { at: Date.now() - 125_000, by: A }); await b.see((l) => l.length === 1); b.join(r, "bbbb5"); await a.see((l) => l[0]?.who.length === 2);
  b.join(null); a.join(null); await a.see((l) => !l.length); await rest(100);
  const [m] = await msgs(r); expect(m).toMatchObject({ n: 1, userId: A, body: "📞 Cuộc gọi 2 phút, 2 người", call: { missed: false } }); expect(m.call.who.sort()).toEqual([A, B].sort()); expect(m.call.end - m.call.at).toBeGreaterThan(125_000);
  const seats = (await binh.all()).seat; expect(seats.find((x: any) => x.id === mix(r, B)).read).toBe(1); expect(seats.find((x: any) => x.id === mix(r, C))?.read ?? 0).toBe(0);
  expect((await an.try(["message.edit", { id: m.id, body: "x" }])).status).toBe(403);
  // One rings, the other says no.
  a.join(dm, "aaaa5"); await b.see((l) => l[0]?.room === dm); b.send({ t: "nay", room: dm }); expect(await a.hear((m) => m.t === "nay")).toEqual({ t: "nay", room: dm, u: B });
  a.join(null); await rest(150);
  const [k] = await msgs(dm); expect(k).toMatchObject({ body: "📞 Cuộc gọi nhỡ", call: { missed: true, who: [A] } });
  expect((await binh.all()).seat.find((x: any) => x.id === mix(dm, B))?.read ?? 0).toBe(0);
  // The line of the only one breaks for good.
  a.join(dm, "aaaa6"); await b.see((l) => l.length === 1); a.ws.terminate(); await b.see((l) => !l.length); await rest(700); expect(await msgs(dm)).toHaveLength(2);
  await an.ops(["message.delete", { id: k.id }]); expect((await msgs(dm))[0]).toMatchObject({ body: "", call: null });
  b.ws.close();
});

it("has room for twelve", async () => {
  const r = await mk("Đông"), all: Awaited<ReturnType<typeof live>>[] = [];
  const who = await Promise.all(Array.from({ length: 13 }, (_, i) => invite(an, `Bạn ${i}`, `ban${i}`)));
  for (const [i, c] of who.entries()) { const l = await live(c); all.push(l); l.join(r, "many" + i); }
  expect(await all[12].hear((m) => m.t === "no")).toMatchObject({ why: "full" }); expect((await all[0].see((l) => l[0]?.who.length === 12))[0].who).toHaveLength(12);
  for (const x of all) x.ws.close();
}, 30_000);

/** A bundle as the app makes it: for each leg, packets. */
const bundle = (...to: [string, Buffer][]) => Buffer.concat([Buffer.from([1]), ...to.flatMap(([l, d]) => { const n = Buffer.alloc(4); n.writeUInt32BE(d.length); return [Buffer.from([l.length]), Buffer.from(l), n, d]; })]);
it("hands packets on between members whose networks keep them apart, up to the day's share", async () => {
  const r = await mk("Mạng chặt"), other = await mk("Phòng khác"), [a, b, c] = [await live(an), await live(binh), await live(chi)];
  const got = (x: typeof a) => { const l: Buffer[] = []; x.ws.on("message", (d: Buffer, bin) => { if (bin) l.push(d); }); return l; };
  const [ga, gb, gc] = [got(a), got(b), got(c)], full = async (l: Buffer[], n: number) => { for (let i = 0; i < 100 && l.length < n; i++) await rest(20); expect(l).toHaveLength(n); };
  a.ws.send(bundle(["bbbb7", Buffer.from("too early")]));
  a.join(r, "aaaa7"); b.join(r, "bbbb7"); c.join(other, "cccc7"); await a.see((l) => l.length === 2 && l.some((x) => x.who.length === 2));
  expect(a.heard.filter((m) => m.t === "calls").at(-1).pass).toBe(true);
  const big = Buffer.alloc(120_000, 7);
  a.ws.send(bundle(["bbbb7", Buffer.from("hello")], ["cccc7", Buffer.from("psst")], ["nobody", Buffer.from("x")], ["bbbb7", big]));
  await full(gb, 2); expect(gb[0].equals(bundle(["aaaa7", Buffer.from("hello")]))).toBe(true); expect(gb[1].equals(bundle(["aaaa7", big]))).toBe(true);
  // Nonsense hurts nobody.
  for (const x of [[], [1], [2, 1, 65], [1, 200, 1], [1, 5, 98, 98, 98, 98, 55, 255, 255, 255, 255, 1], [1, 0, 0, 0, 0, 0]]) a.ws.send(Buffer.from(x));
  b.ws.send(bundle(["aaaa7", Buffer.from("back")])); await full(ga, 1); expect(ga[0].equals(bundle(["bbbb7", Buffer.from("back")]))).toBe(true);
  // No flood: forty in a second.
  await rest(1100); for (let i = 0; i < 90; i++) b.ws.send(bundle(["aaaa7", Buffer.from([i])])); for (let i = 0; i < 30 && ga.length <= 30; i++) await rest(100); await rest(500); expect(ga.length).toBeGreaterThan(30); expect(ga.length).toBeLessThan(90);
  const used = async () => (await an.get("storage")).body.today.passed;
  expect(await used()).toBeGreaterThan(40);
  // The share is used up: all are told, nothing passes any more, and the app itself goes on.
  await rest(1100); await fetch(s.url + "/api/__test/pass", { method: "POST", body: String((await used()) + 3) });
  const n = ga.length; for (let i = 0; i < 6; i++) b.ws.send(bundle(["aaaa7", Buffer.from([i])]));
  await a.hear((m) => m.t === "calls" && m.pass === false); await rest(150); expect(ga.length).toBe(n + 3);
  await an.ops(["message.send", { id: newId(), roomId: r, body: "vẫn chat được" }]);
  // Somebody who missed that is told again.
  const told = b.heard.filter((m) => m.t === "calls").length; await rest(1100); b.ws.send(bundle(["aaaa7", Buffer.from("x")])); for (let i = 0; i < 50 && b.heard.filter((m) => m.t === "calls").length === told; i++) await rest(20); expect(b.heard.filter((m) => m.t === "calls").length).toBeGreaterThan(told);
  expect((await live(chi)).heard.filter((m) => m.t === "calls").at(-1).pass).toBe(false);
  await fetch(s.url + "/api/__test/pass", { method: "POST", body: "60000" });
  expect(gc).toHaveLength(0);
  c.ws.send(Buffer.alloc(300_001, 1)); await rest(200); expect(c.shut()).toBe(1009);
  for (const x of [a, b]) x.ws.close();
});
