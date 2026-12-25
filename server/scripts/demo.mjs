// Fills an empty local group with made-up work, for looking around and for screenshots. Never run it on a real group.
//   node scripts/demo.mjs http://localhost:8787 <setup key> [folder with pictures]
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
const [url, key, dir] = process.argv.slice(2);
if (!/^http:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/.test(url ?? "")) { console.error("Only for a server on this computer"); process.exit(1); }
const A = "0123456789abcdefghijklmnopqrstuvwxyz"; let k = 0;
const id = () => { let t = Date.now() * 1000 + k++, s = ""; for (let i = 0; i < 11; i++) { s = A[t % 36] + s; t = Math.floor(t / 36); } for (let i = 0; i < 11; i++) s += A[Math.floor(Math.random() * 36)]; return s; };
const PASS = "con-thuyen-xanh-42";
const call = async (tok, method, path, body) => { const r = await fetch(`${url}/api/${path}`, { method, headers: { ...(tok ? { authorization: "Bearer " + tok } : {}), ...(body instanceof Uint8Array ? {} : { "content-type": "application/json" }) }, body: body instanceof Uint8Array ? body : body && JSON.stringify(body) }); const j = await r.json().catch(() => null); if (!r.ok) throw new Error(`${path}: ${r.status} ${JSON.stringify(j)}`); return j; };
const ops = (t, ...l) => call(t, "POST", "m", { id: id(), ops: l.map(([op, args]) => ({ op, args })) });
const file = async (t, kind, name, b, more = {}) => { const f = id(); await call(t, "POST", "files", { id: f, name, kind, size: b.length, ...more }); for (let n = 0; n * 1048576 < b.length; n++) await call(t, "PUT", `files/${f}/${n}`, new Uint8Array(b.subarray(n * 1048576, (n + 1) * 1048576))); await call(t, "POST", `files/${f}/done`, {}); return f; };
const day = (n) => new Date(Date.now() + n * 864e5 + 7 * 36e5).toISOString().slice(0, 10);

const o = await call(null, "POST", "setup", { key, workspace: "Bè Cá", issueKey: "CA", name: "Hải Đăng", handle: "dang", password: PASS, tz: "Asia/Ho_Chi_Minh", lang: "vi" });
const T = { dang: o.token }, U = { dang: o.me };
for (const [name, handle] of [["Thùy Linh", "linh"], ["Minh Khôi", "khoi"], ["Bảo Trâm", "tram"], ["Quốc Anh", "anh"]]) { const i = await call(T.dang, "POST", "invites", { role: "member" }); const r = await call(null, "POST", "join", { token: i.token, name, handle, password: PASS }); T[handle] = r.token; U[handle] = r.me; }
const full = (await call(T.dang, "GET", "bootstrap")).full, st = Object.fromEntries(full.status.map((s) => [s.name, s.id])), S = (n) => st[n] ?? full.status.find((s) => s.type === n).id;
const L = { ve: id(), code: id(), nhac: id(), loi: id(), g: id() };
const have = Object.fromEntries(full.label.map((l) => [l.name, l.id])), label = async (k, name, color, groupId = null, isGroup = false) => { if (have[name]) L[k] = have[name]; else await ops(T.dang, ["label.create", { id: L[k], name, color, groupId, isGroup }]); };
await label("g", "Mảng", "#6f7d7b", null, true); await label("ve", "Đồ họa", "#d6409f", L.g); await label("code", "Lập trình", "#2f8be6", L.g); await label("nhac", "Âm thanh", "#9d5bd2", L.g); await label("loi", "Lỗi", "#e5484d");
// name: "Mảng", color: "#6f7d7b", isGroup: true }], ["label.create", { id: L.ve, name: "Đồ họa", color: "#d6409f", groupId: L.g }], ["label.create", { id: L.code, name: "Lập trình", color: "#2f8be6", groupId: L.g }], ["label.create", { id: L.nhac, name: "Âm thanh", color: "#9d5bd2", groupId: L.g }], ["label.create", { id: L.loi, name: "Lỗi", color: "#e5484d" }]);
const P = { demo: id(), trang: id(), phim: id() }, M = { a: id(), b: id(), c: id() };
await ops(T.dang, ["project.create", { id: P.demo, name: "Bản chơi thử", summary: "Một ngày trên biển, từ lúc nhổ neo tới khi bán hết cá.", icon: "🎮", color: "#0b736d", status: "active", leadId: U.dang, startDate: day(-30), targetDate: day(38), sort: "a1" }],
  ["project.create", { id: P.trang, name: "Trang giới thiệu", summary: "Trang một màn hình, có video và nút theo dõi.", icon: "🏝️", color: "#ff6b35", status: "active", leadId: U.linh, startDate: day(-8), targetDate: day(16), sort: "a2" }],
  ["project.create", { id: P.phim, name: "Đoạn phim mở đầu", summary: "Chín mươi giây kể chuyện chiếc bè.", icon: "🎬", color: "#6a6ff0", status: "planned", leadId: U.tram, startDate: day(20), targetDate: day(70), sort: "a3" }],
  ["milestone.create", { id: M.a, projectId: P.demo, name: "Bè nổi được", description: "Lái được bè, có sóng và gió.", targetDate: day(-6), sort: "a1" }], ["milestone.create", { id: M.b, projectId: P.demo, name: "Câu được cá", description: "Đủ vòng câu cá, kéo lưới, bán ở cảng.", targetDate: day(12), sort: "a2" }], ["milestone.create", { id: M.c, projectId: P.demo, name: "Mời bạn chơi thử", targetDate: day(38), sort: "a3" }]);
const C = { old: id(), now: id(), next: id() };
await ops(T.dang, ["cycle.create", { id: C.now, name: "", goal: "Câu, kéo và bán được con cá đầu tiên", startDate: day(-6), endDate: day(7) }], ["cycle.create", { id: C.next, name: "", goal: "", startDate: day(8), endDate: day(21) }]);
let n = 0; const I = [], so = () => "b" + String(n++).padStart(3, "0"); const mk = async (who, title, f = {}) => { const i = id(); I.push(i); await ops(T[who], ["issue.create", { id: i, title, sort: so(), ...f }]); return i; };
const E = {};
if (dir) for (const f of readdirSync(dir).filter((x) => /^(ca_vui|bach-tuoc|nhay_nhot)\.webp$/.test(x)).sort()) { const w = f.startsWith("ca") ? "linh" : "khoi", fi = await file(T[w], "emoji", f, readFileSync(join(dir, f))), e = id(); await ops(T[w], ["emoji.create", { id: e, name: f.replace(".webp", ""), fileId: fi }]); E[f.replace(".webp", "")] = e; }
const em = (x, plain) => (E[x] ? `:[${x}](emoji:${E[x]})` : plain), rk = (x, plain) => (E[x] ? `:${E[x]}:` : plain);
const pic = dir && readdirSync(dir).includes("canh_bien.png") ? await file(T.linh, "image", "Cảnh biển.png", readFileSync(join(dir, "canh_bien.png")), { width: 1600, height: 900 }) : null;
const main = await mk("linh", "Vẽ lại chiếc bè nhìn từ trên xuống", { statusId: S("started"), priority: 2, assigneeId: U.linh, labelIds: [L.ve], projectId: P.demo, milestoneId: M.b, cycleId: C.now, estimate: 5, dueDate: day(2), ...(pic ? { fileIds: [pic] } : {}),
  desc: `Bè hiện tại nhìn hơi **phẳng**. Cần thấy được từng thanh gỗ và dây buộc.\n\n## Cần có\n- [x] Phác thảo ba kiểu bè\n- [x] Chọn một kiểu cùng @[Hải Đăng](user:${U.dang})\n- [ ] Vẽ sóng vỗ quanh mép bè\n- [ ] Xuất bản 2x cho màn hình lớn\n${pic ? `\n![Cảnh biển.png](file:${pic})\n` : ""}\n> Bè phải trông như tự tay cả nhóm đóng.\n\nMàu gỗ dùng \`#a8683a\`, buồm để trắng ngà.` });
await mk("linh", "Vẽ sóng vỗ quanh mép bè", { statusId: S("started"), priority: 3, assigneeId: U.linh, parentId: main, labelIds: [L.ve], projectId: P.demo, milestoneId: M.b, cycleId: C.now });
await mk("linh", "Xuất ảnh bè bản 2x", { statusId: S("todo"), priority: 4, assigneeId: U.linh, parentId: main, labelIds: [L.ve], projectId: P.demo, milestoneId: M.b });
const rows = [["dang", "Cá cắn câu nhưng phao không chìm", "started", 1, "khoi", [L.code, L.loi], M.b, C.now, 1, 3], ["dang", "Lưới kéo lên bị giật khi máy yếu", "todo", 2, "khoi", [L.code, L.loi], M.b, C.now, 4, 3], ["khoi", "Cân lại giá cá ở cảng", "todo", 3, "dang", [L.code], M.b, C.now, 5, 2], ["tram", "Tiếng sóng lặp nghe rõ chỗ nối", "todo", 3, "tram", [L.nhac], M.b, C.now, 6, 2], ["anh", "Thời tiết đổi dần thay vì đổi đột ngột", "backlog", 3, null, [L.code], M.c, null, null, 5], ["linh", "Bảng chọn mồi câu", "backlog", 4, "linh", [L.ve], M.b, null, null, 3], ["dang", "Viết lời dẫn cho năm phút đầu", "todo", 2, "anh", [], M.c, C.now, 3, 2], ["khoi", "Lưu game giữa chuyến đi", "done", 2, "khoi", [L.code], M.b, C.now, -1, 5], ["tram", "Nhạc nền lúc hoàng hôn", "done", 3, "tram", [L.nhac], M.b, C.now, -2, 3], ["linh", "Biểu tượng cho mười loài cá", "done", 3, "linh", [L.ve], M.b, C.now, -1, 5], ["dang", "Điều khiển bè bằng tay cầm", "done", 2, "khoi", [L.code], M.a, null, null, 3], ["dang", "Sóng và gió đẩy bè", "done", 1, "khoi", [L.code], M.a, null, null, 8], ["anh", "Góc nhìn đi theo bè", "done", 3, "dang", [L.code], M.a, null, null, 2]];
for (const [by, title, s, priority, a, labelIds, milestoneId, cycleId, due, estimate] of rows) await mk(by, title, { statusId: S(s), priority, assigneeId: a && U[a], labelIds, projectId: P.demo, milestoneId, cycleId, dueDate: due === null ? null : day(due), estimate });
for (const [t, s, a] of [["Viết đoạn chữ giới thiệu", "started", "linh"], ["Quay video 30 giây", "todo", "tram"], ["Nút theo dõi trên trang", "backlog", null], ["Chụp mười ảnh màn hình đẹp", "todo", "linh"]]) await mk("linh", t, { statusId: S(s), priority: 3, assigneeId: a && U[a], projectId: P.trang, labelIds: t.includes("ảnh") ? [L.ve] : [] });
const c1 = id(), c2 = id(), c3 = id();
await ops(T.khoi, ["comment.create", { id: c1, issueId: main, body: `Kiểu số 2 hợp nhất đó ${em("ca_vui", "🐟")} Mình thử ghép vào game rồi, nhìn từ xa vẫn rõ.` }]);
await ops(T.tram, ["comment.create", { id: c2, issueId: main, parentId: c1, body: `Đồng ý, @[Thùy Linh](user:${U.linh}) thêm cái cờ nhỏ ở đuôi bè nữa nha` }]);
await ops(T.linh, ["comment.create", { id: c3, issueId: main, body: `${em("nhay_nhot", "🎉")}${em("ca_vui", "🐟")}${em("bach-tuoc", "🐙")}` }]);
for (const [w, c, e] of [["dang", c1, "👍"], ["tram", c1, "👍"], ["linh", c1, rk("ca_vui", "🐟")], ["anh", c1, "🔥"], ["dang", c1, "🔥"], ["khoi", c2, "❤️"], ["dang", c3, rk("nhay_nhot", "🎉")]]) await ops(T[w], ["comment.react", { id: c, emoji: e, on: true }]);
for (const [w, e] of [["dang", "🔥"], ["khoi", "🔥"], ["tram", rk("bach-tuoc", "🐙")]]) await ops(T[w], ["issue.react", { id: main, emoji: e, on: true }]);
await ops(T.dang, ["relation.create", { id: id(), issueId: main, relatedId: I[5], type: "blocks" }], ["link.create", { id: id(), issueId: main, url: "https://example.com/bang-mau", title: "Bảng màu của nhóm" }]);
await ops(T.linh, ["view.create", { id: id(), name: "Lỗi cần sửa", icon: "🐛", shared: true, config: { layout: "list", groupBy: "status", sortBy: "priority", filters: [{ field: "label", values: [L.loi] }], showDone: "none", showSub: true, showEmpty: false }, sort: "a1" }], ["favorite.set", { id: id(), kind: "project", targetId: P.demo, on: true, sort: "a1" }]);
await ops(T.dang, ["favorite.set", { id: id(), kind: "issue", targetId: main, on: true, sort: "a1" }], ["projectUpdate.create", { id: id(), projectId: P.demo, health: "on", body: "Bè chạy ngon, câu được cá rồi. Tuần này lo **kéo lưới** và giá ở cảng." }], ["template.save", { id: id(), name: "Báo lỗi", title: "", body: "**Làm gì thì bị:**\n\n**Đáng lẽ phải thế nào:**\n\n**Máy:**", props: { priority: 2, labelIds: [L.loi] }, sort: "a1" }]);
for (const [w, i] of [["linh", 4], ["khoi", 6], ["tram", 9]]) await ops(T[w], ["comment.create", { id: id(), issueId: I[i], body: `@[Hải Đăng](user:${U.dang}) xem giúp mình chỗ này với` }]);
await ops(T.linh, ["issue.update", { id: I[8], assigneeId: U.dang }]);
const D = { sea: id(), game: id(), fish: id(), work: id(), price: id() };
await ops(T.dang, ["page.create", { id: D.game, title: "Tiệm cá trên bè", icon: "🎮", sort: "a0", doc: `Một tiệm cá nhỏ trôi trên biển. Người chơi thả lưới lúc sáng sớm, bán cá lúc trưa, và sửa bè mỗi tối.\n\n## Dành cho ai\n\nNhóm bạn 2 đến 4 người muốn chơi cùng nhau **nửa tiếng** mỗi tối.\n\n## Vòng chơi\n\n1. **Sáng:** thả lưới, xem #[CA-1](issue:${main})\n2. **Trưa:** cập bến, bán cá\n3. **Tối:** vá bè, mua mồi mới\n\n> Mỗi ngày trong game dài đúng 8 phút.\n\n## Luật chơi\n\n| Thứ | Làm gì | Con số |\n| --- | --- | --- |\n| Lưới | Rách dần sau mỗi lần thả | 12 lần |\n| Bão | Bè trôi, mất một thùng cá | 1 trên 7 ngày |\n\n## Còn đang phân vân\n\n- [x] Chơi chung một bè\n- [ ] Bao nhiêu loại cá là đủ` }],
  ["page.create", { id: D.fish, title: "Danh sách cá", icon: "🐟", parentId: D.game, sort: "a0", doc: "Cá cơm, cá đối, cá thu." }], ["page.create", { id: D.price, title: "Bảng giá cá", icon: "", projectId: P.demo, sort: "a0", doc: "Giá theo ngày." }]);
await ops(T.linh, ["page.create", { id: D.work, title: "Cách nhóm làm việc", icon: "🧭", sort: "a1", doc: `Họp tối thứ Ba. @[Hải Đăng](user:${U.dang}) nhớ mang bánh.` }]);
// A canvas with a little of everything.
const B = [
  { i: "frame1", t: "frame", x: 0, y: 0, w: 690, h: 520, txt: "Một ngày trên bè", c: 6 }, { i: "frame2", t: "frame", x: 740, y: 0, w: 520, h: 520, txt: "Ý tưởng cho bản sau", c: 4 },
  { i: "start1", t: "shape", k: "pill", x: 40, y: 60, w: 160, h: 60, c: 7, al: 1, txt: "Sáng sớm" }, { i: "nets01", t: "shape", x: 265, y: 45, w: 170, h: 90, c: 5, al: 1, txt: "Thả lưới" }, { i: "storm1", t: "shape", k: "diamond", x: 500, y: 20, w: 160, h: 140, c: 0, al: 1, txt: "Có bão?" },
  { i: "sell01", t: "shape", x: 495, y: 260, w: 170, h: 90, c: 5, al: 1, txt: "Bán cá ở bến" }, { i: "mend01", t: "shape", x: 265, y: 260, w: 170, h: 90, c: 1, al: 1, txt: "Vá bè" }, { i: "night1", t: "shape", k: "pill", x: 40, y: 275, w: 160, h: 60, c: 11, al: 1, txt: "Đi ngủ" },
  ...[["start1", "nets01"], ["nets01", "storm1"], ["storm1", "sell01", "Không"], ["storm1", "mend01", "Có"], ["sell01", "mend01"], ["mend01", "night1"]].map(([a, b, txt], n) => ({ i: `wire0${n}`, t: "line", x: 0, y: 0, w: 1, h: 1, a: [a, .5, .5], b: [b, .5, .5], e: 2, ...(txt ? { txt } : {}) })),
  { i: "note01", t: "note", x: 770, y: 40, w: 200, h: 200, c: 0, txt: "Hải âu trộm cá nếu để quên trên boong" }, { i: "note02", t: "note", x: 1000, y: 40, w: 200, h: 200, c: 3, txt: "Khách quen có câu chuyện riêng" }, { i: "note03", t: "note", x: 770, y: 270, w: 200, h: 200, c: 8, txt: "Đổi mùa, đổi loài cá" }, { i: "note04", t: "note", x: 1000, y: 270, w: 200, h: 200, c: 5, txt: "Hai bè buộc vào nhau thì chơi chung" },
  { i: "words1", t: "text", x: 40, y: 390, w: 420, h: 106, k: "box", fs: 20, txt: "Mỗi ngày dài đúng 8 phút, bỏ dở lúc nào cũng được" },
  { i: "card01", t: "card", x: 480, y: 395, w: 190, h: 100, r: I[0] },
].map((x, z) => ({ ...x, z: z + 1 }));
await ops(T.dang, ["page.create", { id: D.sea, kind: "board", title: "Một ngày trong game", icon: "", projectId: P.demo, sort: "a1" }], ["board.edit", { id: D.sea, set: B, del: [] }]);
// Rooms, and what was said there.
const G = { fun: id(), idea: id(), name: id(), art: id(), old: id() }, Z = "0123456789abcdefghjkmnpqrstvwxyz", mix = (a, b) => [...a].map((x, i) => Z[(Math.max(0, Z.indexOf(x)) + Math.max(0, Z.indexOf(b[i]))) % 32]).join("");
await ops(T.dang, ["room.create", { id: G.fun, name: "Xàm xí", icon: "🤪", topic: "Nói gì cũng được" }], ["room.create", { id: G.idea, name: "Ý tưởng", icon: "💡", topic: "Quăng ý tưởng vào đây, đừng chê vội" }],
  ["room.create", { id: G.name, name: "Đặt tên game", icon: "🎮", topic: "Chốt tên trước khi mở trang Steam", projectId: P.demo }], ["room.create", { id: G.old, name: "Đi biển tháng 8", icon: "🏝️" }]);
await ops(T.linh, ["room.create", { id: G.art, name: "Đồ họa", icon: "🎨", topic: "Bản nháp, màu và nét vẽ", projectId: P.demo, memberIds: [U.dang, U.tram] }]);
const say = async (w, roomId, body, more = {}) => { const i = id(); await ops(T[w], ["message.send", { id: i, roomId, body, ...more }]); return i; };
await say("anh", G.old, "Chốt vé rồi nha"); await ops(T.dang, ["room.update", { id: G.old, archived: true }]);
await say("tram", G.idea, "Mình nghĩ bè nên có một con mèo ngủ trên mái"); const cat = await say("khoi", G.idea, "Mèo mà ăn vụng cá thì mỗi sáng phải đếm lại thùng cá 😹");
await say("linh", G.idea, "Vẽ được nè, để mình phác thử", { replyTo: cat }); await say("anh", G.idea, "Cho mèo đội nón lá luôn đi", { replyTo: cat });
await ops(T.linh, ["message.react", { id: cat, emoji: "😂", on: true }]); await ops(T.tram, ["message.react", { id: cat, emoji: "😂", on: true }]); await ops(T.dang, ["message.pin", { id: cat, on: true }]);
await say("dang", G.idea, `Tạo issue cho con mèo rồi nha: #[CA-1](issue:${main})\n\n- [x] Mèo ngủ\n- [ ] Mèo ăn vụng\n- [ ] Mèo đội nón lá`);
await say("linh", G.name, "Tuần sau phải có tên rồi đó mọi người"); await say("khoi", G.name, "Tên tiếng Anh hay tiếng Việt?"); await say("linh", G.name, "Tiếng Anh cho dễ tìm, nhưng đọc lên phải thấy biển");
const vote = await say("dang", G.name, "", { poll: { q: "Game mình tên gì?", opts: ["Raft & Relax", "Cá Về Bến", "Tiny Tide", "Bè Ơi"].map((text, i) => ({ id: "o" + i, text })), multi: true, add: true, ends: Date.now() + 2 * 864e5 } });
for (const [w, picks] of [["linh", ["o2", "o0"]], ["khoi", ["o2"]], ["tram", ["o3", "o2"]], ["anh", ["o1"]]]) await ops(T[w], ["poll.vote", { id: vote, picks }]);
await say("tram", G.name, "Tiny Tide nghe dễ thương ghê"); await say("anh", G.name, `@[Hải Đăng](user:${U.dang}) nhớ kiểm tra tên miền trước khi chốt nha`);
if (pic) await say("linh", G.art, `![Cảnh biển.png](file:${pic})\nMàu trời lúc 5 giờ chiều, mọi người thấy sao?`);
await say("tram", G.art, "Đẹp quá trời, giữ y vậy luôn 🧡");
for (const [w, x] of [["anh", "Trưa nay ai đi ăn bún cá không"], ["khoi", "Có mình"], ["khoi", "Mà quán đó nghỉ thứ Sáu mà"], ["anh", "Trời ơi"], ["anh", "Thôi mì gói"], ["tram", "🍜"], ["linh", em("ca_vui", "🐟") + em("nhay_nhot", "🎉")], ["khoi", "Mì gói thì mình có 3 gói vị cá, đúng chủ đề luôn"]]) await say(w, G.fun, x);
const dm = mix(U.dang, U.linh);
await ops(T.linh, ["room.create", { id: dm, kind: "dm", memberIds: [U.linh, U.dang] }]); await say("linh", dm, "Đăng ơi, rảnh gọi mình 10 phút nha"); await say("linh", dm, "Mình muốn hỏi về mấy cái cột buồm");
for (const r of [G.idea, G.art]) await ops(T.dang, ["seat.set", { roomId: r, read: 99 }]);
for (const w of ["linh", "khoi", "tram"]) for (const r of [G.idea, G.name, G.fun]) await ops(T[w], ["seat.set", { roomId: r, read: 99 }]);
await ops(T.dang, ["seat.set", { roomId: G.name, star: true }]);
console.log(JSON.stringify({ users: Object.keys(T), password: PASS }));
