import { Client as Mcp, StreamableHTTPClientTransport } from "@modelcontextprotocol/client";
import { afterAll, beforeAll, expect, test } from "vitest";
import { mix, newId } from "../src/shared/model";
import { type Client, invite, setup, startServer } from "./server";

/** Real MCP clients against the real server. */
let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, xem: Client, key: string;
const agent = async (c: Client, name = "Claude Code", read = false) => (await c.post("agents", { name, read })).body as { id: string; token: string };
/** Bình has all the keys a person may have by now. */
const agentOf = async (c: Client) => { const l = (await c.get("agents")).body; if (l.length) await c.call("DELETE", "agents/" + l[0].id); return (await agent(c)).token; };
const open: Mcp[] = [];
async function connect(token: string, pin?: string) {
  const m = new Mcp({ name: "test", version: "1" }, pin ? { versionNegotiation: { mode: pin === "legacy" ? "legacy" : "auto" } } as any : undefined);
  await m.connect(new StreamableHTTPClientTransport(new URL(s.url + "/mcp"), { requestInit: { headers: { authorization: "Bearer " + token } } })); open.push(m);
  return m;
}
const say = async (m: Mcp, name: string, args: object = {}) => { const r: any = await m.callTool({ name, arguments: args as any }); return { bad: !!r.isError, text: r.content[0].text as string }; };
const ask = async (m: Mcp, name: string, args: object = {}) => { const r = await say(m, name, args); if (r.bad) throw new Error(r.text); try { return JSON.parse(r.text); } catch { return r.text; } };
const READ = ["get_history", "get_inbox", "get_issue", "get_page", "get_progress", "get_workspace", "list_issues", "list_pages", "list_rooms", "read_chat", "view_file"], TALK = ["add_comment", "edit_comment", "edit_message", "mark_read", "react", "send_message"];
const ALL = [...READ, ...TALK, "add_link", "create_issue", "edit_canvas", "edit_page", "finish_cycle", "link_issues", "post_project_update", "save_cycle", "save_label", "save_milestone", "save_page", "save_project", "save_room", "save_status", "trash_issue", "trash_page", "update_issue", "update_issues", "upload_file"].sort();
const no = async (m: Mcp, name: string, args: object, why: RegExp) => { const r = await say(m, name, args); expect(r.bad, r.text).toBe(true); expect(r.text).toMatch(why); };

beforeAll(async () => { s = await startServer(); an = await setup(s.url); binh = await invite(an, "Bình", "binh"); xem = await invite(an, "Xem", "xem", "viewer"); key = (await agent(an)).token; });
afterAll(async () => { for (const m of open) await m.close().catch(() => {}); await s.stop(); });

test("a key opens /mcp and nothing else, and only while it stands", async () => {
  const k = await agent(an, "  Tạm  "), list = (await an.get("agents")).body;
  expect(k.token).toMatch(/^rm_[\w-]{32}$/); expect(list.find((x: any) => x.id === k.id)).toMatchObject({ name: "Tạm", read: false, usedAt: null }); expect(JSON.stringify(list)).not.toContain(k.token);
  for (const p of ["bootstrap", "account", "agents", "export"]) expect((await fetch(`${s.url}/api/${p}`, { headers: { authorization: "Bearer " + k.token } })).status, p).toBe(401);
  const hit = (h: Record<string, string>, body = '{"jsonrpc":"2.0","id":1,"method":"tools/list"}') => fetch(s.url + "/mcp", { method: "POST", body, headers: { "content-type": "application/json", accept: "application/json, text/event-stream", ...h } });
  expect((await hit({})).status).toBe(401); expect((await hit({ authorization: "Bearer " + an.jar })).status).toBe(401); expect((await hit({ authorization: "Bearer rm_" + "x".repeat(32) })).status).toBe(401);
  expect((await hit({ authorization: "Bearer " + k.token, origin: "https://evil.example" })).status).toBe(403); expect((await hit({ authorization: "Bearer " + k.token })).status).toBe(200);
  expect((await an.get("agents")).body.find((x: any) => x.id === k.id).usedAt).toBeGreaterThan(0);
  // Somebody else can neither see it nor take it away.
  expect((await binh.get("agents")).body).toEqual([]); await binh.call("DELETE", "agents/" + k.id); expect((await hit({ authorization: "Bearer " + k.token })).status).toBe(200);
  await an.call("DELETE", "agents/" + k.id); expect((await hit({ authorization: "Bearer " + k.token })).status).toBe(401);
  for (const name of ["", "x".repeat(41), "\u0000"]) expect((await an.post("agents", { name })).status).toBe(400);
  for (let i = 0; i < 20; i++) await agent(binh, "k" + i); expect((await binh.post("agents", { name: "one more" })).status).toBe(409);
});

test("works with this year's clients and last year's", async () => {
  for (const era of ["auto", "legacy"]) {
    const m = await connect(key, era), l = await m.listTools(); expect(l.tools.map((t) => t.name).sort(), era).toEqual(ALL);
    expect(m.getInstructions()).toContain("get_workspace"); for (const t of l.tools) { expect(t.description!.length, t.name).toBeGreaterThan(20); expect(t.annotations, t.name).toBeTruthy(); expect(t.inputSchema.type, t.name).toBe("object"); }
    expect((await ask(m, "get_workspace")).you_act_for.username).toBe("an");
  }
});

test("an agent looks around, creates, changes and finds an issue by names alone", async () => {
  const m = await connect(key), w = await ask(m, "get_workspace");
  expect(w).toMatchObject({ group: "Nhóm Bè", issue_key: "BE", can_change: true }); expect(w.statuses.map((x: any) => x.name)).toContain("In progress"); expect(w.people.map((p: any) => p.username).sort()).toEqual(["an", "binh", "xem"]);
  expect(await ask(m, "save_project", { name: "Trò chơi", summary: "Bè cá", add_milestones: [{ name: "Alpha", target_date: "2027-01-31" }, { name: "alpha" }] })).toMatchObject({ name: "Trò chơi", milestones: ["Alpha"] });
  const a = await ask(m, "create_issue", { title: "Sửa lỗi đăng nhập", description: "Nhờ @binh xem, `@an` thì không. mail an@binh.com", status: "in progress", priority: "high", assignee: "Bình", labels: ["bug"], project: "tro choi", milestone: "alpha", due_date: "2027-01-10", estimate: 3 });
  expect(a).toMatchObject({ title: "Sửa lỗi đăng nhập", status: "In progress", priority: "high", assignee: "binh", labels: ["Bug"], project: "Trò chơi", milestone: "Alpha", due: "2027-01-10", estimate: 3 }); expect(a.url).toBe(`${s.url}/issue/${a.ref}`);
  const f = await binh.all(), i = f.issue.find((x: any) => `BE-${x.number}` === a.ref), him = f.user.find((u: any) => u.handle === "binh").id, d = (await binh.get("issue/" + i.id)).body.changes;
  expect(i.createdBy).toBe(f.user.find((u: any) => u.handle === "an").id); expect(d.find((x: any) => x.m === "description").v.doc).toBe(`Nhờ @[Bình](user:${him}) xem, \`@an\` thì không. mail an@binh.com`);
  expect(d.find((x: any) => x.v.kind === "created").v.data.via).toBe("Claude Code"); expect(f.notification.map((n: any) => n.kind).sort()).toEqual(["assigned", "mention"]);
  // A second one lands above the first, as it does in the app.
  const b = await ask(m, "create_issue", { title: "Viết bài thử", status: "In progress", parent: a.ref }), now = (await an.all()).issue, by = (r: string) => now.find((x: any) => `BE-${x.number}` === r); expect(by(b.ref).sort < by(a.ref).sort).toBe(true); expect(b.parent).toBe(a.ref);
  expect(await ask(m, "update_issue", { issue: a.url, status: "Done", assignee: "me", due_date: null, add_labels: ["Feature"], remove_labels: ["Bug"] })).toMatchObject({ status: "Done", assignee: "an", labels: ["Feature"] });
  expect((await ask(m, "list_issues")).issues.map((x: any) => x.ref)).toEqual([b.ref]); expect((await ask(m, "list_issues", { state: "done", assignee: "me", project: "Trò chơi" })).total).toBe(1);
  expect((await ask(m, "list_issues", { query: "dang nhap", state: "all" })).issues[0].ref).toBe(a.ref); expect((await ask(m, "list_issues", { query: b.ref })).total).toBe(1); expect((await ask(m, "list_issues", { parent: a.ref, label: "bug" })).total).toBe(0);
  await no(m, "create_issue", { title: "x", status: "Flying" }, /No status is called "Flying".*In progress/); await no(m, "update_issue", { issue: "BE-999", title: "x" }, /no issue BE-999/); await no(m, "update_issue", { issue: "XX-1", title: "x" }, /look like BE-12/); await no(m, "update_issue", { issue: a.ref }, /Nothing to change/); await no(m, "list_issues", { cycle: "current" }, /No cycle runs today/);
  await no(m, "create_issue", { title: "" }, /title/i); await no(m, "create_issue", { title: "x", due_date: "2027-02-30" }, /date/i);
});

test("texts survive a round trip, and an agent never writes over somebody's words by accident", async () => {
  const m = await connect(key), a = await ask(m, "create_issue", { title: "Mô tả", description: "Chào @binh, xem BE-1" }), one = await ask(m, "get_issue", { issue: a.ref });
  expect(one.description).toBe("Chào @binh, xem BE-1"); const i = (await an.all()).issue.find((x: any) => x.title === "Mô tả");
  await binh.ops(["issue.describe", { id: i.id, doc: "Bình viết thêm ![ảnh.webp](file:0123456789abcdefghjkmn)", base: one.description_version }]);
  await no(m, "update_issue", { issue: a.ref, description: "của máy", description_version: one.description_version }, /changed since you read it/);
  const two = await ask(m, "get_issue", { issue: a.ref }); expect(two.description).toContain("![ảnh.webp](file:0123456789abcdefghjkmn)"); await ask(m, "update_issue", { issue: a.ref, description: two.description + "\n\nMáy thêm", description_version: two.description_version });
  const ch = (await an.get("issue/" + i.id)).body.changes; expect(ch.find((x: any) => x.m === "description").v.doc).toMatch(/ảnh\.webp.*\n\nMáy thêm$/s); expect(ch.find((x: any) => x.v.kind === "described").v.data).toEqual({ via: "Claude Code" }); expect((await an.get("history/" + i.id)).body.length).toBeGreaterThan(0);
});

test("comments, relations, links, the trash and project reports", async () => {
  const m = await connect(key), [a, b] = [await ask(m, "create_issue", { title: "Một" }), await ask(m, "create_issue", { title: "Hai" })];
  const c = await ask(m, "add_comment", { issue: a.ref, text: "Xong rồi nhé @binh." }); await ask(m, "add_comment", { issue: a.ref, text: "Thêm", reply_to: c.id }); await ask(m, "link_issues", { issue: a.ref, relation: "blocked_by", other: b.ref }); await ask(m, "add_link", { issue: a.ref, url: "https://github.com/a/b/pull/1", title: "PR 1" });
  const x = await ask(m, "get_issue", { issue: a.ref }); expect(x.discussion).toMatchObject([{ by: "an", agent: "Claude Code", text: "Xong rồi nhé @binh." }, { reply_to: c.id }]); expect(x.relations).toMatchObject([{ kind: "blocked by", ref: b.ref }]); expect(x.links).toMatchObject([{ title: "PR 1" }]);
  expect((await ask(m, "get_issue", { issue: b.ref })).relations[0].kind).toBe("blocks"); await ask(m, "link_issues", { issue: a.ref, relation: "blocked_by", other: b.ref, remove: true }); expect((await ask(m, "get_issue", { issue: a.ref })).relations).toBeUndefined();
  await no(m, "add_link", { issue: a.ref, url: "javascript:alert(1)" }, /web address/); await no(m, "add_comment", { issue: a.ref, text: "x", reply_to: "0123456789" }, /not found/);
  await ask(m, "trash_issue", { issue: b.ref }); await no(m, "update_issue", { issue: b.ref, title: "x" }, /in the trash/); expect((await ask(m, "get_issue", { issue: b.ref })).trashed).toBe(true); await ask(m, "trash_issue", { issue: b.ref, restore: true });
  await ask(m, "save_project", { name: "Kênh" }); await no(m, "save_project", { name: "kenh" }, /already a project/); await ask(m, "save_project", { project: "Kênh", status: "active", lead: "binh" }); await ask(m, "post_project_update", { project: "Kênh", health: "at_risk", text: "Chậm một tuần" }); expect((await ask(m, "get_workspace")).projects.find((p: any) => p.name === "Kênh")).toMatchObject({ status: "active", lead: "binh", health: "at_risk" });
});

test("labels: made, renamed, recolored, put into a group, and an issue keeps one of a group", async () => {
  const m = await connect(key), find = (l: any[], n: string) => l.find((x) => x.name === n);
  await ask(m, "save_label", { name: "Âm thanh", description: "Nhạc và tiếng" }); await no(m, "save_label", { name: "am thanh" }, /already a label/); await no(m, "save_label", {}, /needs a name/); await no(m, "save_label", { label: "Âm thanh" }, /Nothing to change/);
  expect(find(await ask(m, "save_label", { label: "am thanh", name: "Âm nhạc", color: "#2f8be6" }), "Âm nhạc")).toMatchObject({ color: "#2f8be6", description: "Nhạc và tiếng" });
  await ask(m, "save_label", { name: "Mảng", is_group: true }); for (const n of ["Code", "Vẽ"]) await ask(m, "save_label", { name: n, group: "Mảng" }); expect(find(await ask(m, "save_label", { label: "Âm nhạc", group: "Mảng" }), "Mảng/Âm nhạc")).toBeTruthy();
  const a = await ask(m, "create_issue", { title: "Nhãn", labels: ["Mảng/Code", "Bug"] }); expect((await ask(m, "update_issue", { issue: a.ref, add_labels: ["ve"] })).labels.sort()).toEqual(["Bug", "Mảng/Vẽ"]);
  await no(m, "save_label", { label: "Code", color: "blue" }, /color like/); await no(m, "save_label", { label: "Bug", group: "Code" }, /label group/); expect((await ask(m, "get_workspace")).label_groups).toEqual(["Mảng"]);
});

test("many issues at once, milestones, cycles, statuses and progress", async () => {
  const m = await connect(key), w = await ask(m, "get_workspace"), plus = (n: number) => { const d = new Date(w.today + "T00:00:00Z"); d.setUTCDate(d.getUTCDate() + n); return d.toISOString().slice(0, 10); };
  await ask(m, "save_project", { name: "Đua", add_milestones: [{ name: "Một" }] }); expect(await ask(m, "save_milestone", { project: "Đua", milestone: "Một", name: "Vòng 1", target_date: plus(9) })).toEqual([{ name: "Vòng 1", target: plus(9) }]); await ask(m, "save_milestone", { project: "Đua", name: "Vòng 2" }); await no(m, "save_milestone", { project: "Đua", name: "vong 2" }, /already has/);
  expect(await ask(m, "save_cycle", { start_date: plus(-2), end_date: plus(4), goal: "Chạy được" })).toMatchObject({ number: 1, goal: "Chạy được" }); await no(m, "save_cycle", { start_date: plus(1) }, /overlap/); expect((await ask(m, "save_cycle", { cycle: "current", name: "Khởi động" })).name).toBe("Khởi động");
  const l: any[] = []; for (const t of ["a", "b", "c"]) l.push(await ask(m, "create_issue", { title: "Đua " + t, project: "Đua" })); const refs = l.map((x) => x.ref);
  const n = await ask(m, "update_issues", { issues: refs, milestone: "Vòng 1", cycle: "current", assignee: "binh", estimate: 2, due_date: plus(-1), add_labels: ["Bug"] }); expect(n).toHaveLength(3); for (const x of n) expect(x).toMatchObject({ milestone: "Vòng 1", cycle: "Khởi động", assignee: "binh", labels: ["Bug"] });
  await no(m, "update_issues", { issues: [refs[0], "BE-9999"], priority: "low" }, /BE-9999/); await no(m, "update_issues", { issues: refs }, /Nothing to change/); expect((await ask(m, "get_issue", { issue: refs[0] })).priority).toBeUndefined();
  await ask(m, "update_issue", { issue: refs[0], status: "Done" }); await ask(m, "link_issues", { issue: refs[1], relation: "blocks", other: refs[2] });
  const p = await ask(m, "get_progress", { project: "dua" }); expect(p).toMatchObject({ total: 3, done: 1, points: { total: 6, done: 2 }, open_by_person: { binh: 2 }, milestones: [{ name: "Vòng 1", total: 3, done: 1 }, { name: "Vòng 2", total: 0 }] }); expect(p.late).toHaveLength(2); expect(p.blocked.map((x: any) => x.ref)).toEqual([refs[2]]);
  expect(await ask(m, "finish_cycle", { cycle: "current" })).toMatchObject({ name: "Khởi động", total: 3, done: 1 }); expect((await ask(m, "list_issues", { cycle: "2" })).total).toBe(2); expect((await ask(m, "get_progress", { cycle: "1" })).cycle.at_the_end).toEqual({ total: 3, done: 1 }); expect((await ask(m, "get_progress")).total).toBeGreaterThan(3);
  const st = await ask(m, "save_status", { name: "Kiểm thử", kind: "started" }); expect(st.map((x: any) => x.name).indexOf("Kiểm thử")).toBe(st.map((x: any) => x.name).indexOf("In review") + 1); await ask(m, "save_status", { status: "kiem thu", name: "Thử máy" }); expect((await ask(m, "update_issue", { issue: refs[1], status: "thu may" })).status).toBe("Thử máy"); await no(m, "save_status", { name: "Mới" }, /name and a kind/);
  await ask(m, "save_project", { project: "Đua", archived: true, icon: "🏁" }); expect((await ask(m, "get_workspace")).projects.some((x: any) => x.name === "Đua")).toBe(false); await no(m, "create_issue", { title: "x", project: "Đua" }, /No project/);
});

test("history, inbox, reactions, templates and an agent's own comments", async () => {
  const m = await connect(key), b = await connect(await agentOf(binh)), a = await ask(m, "create_issue", { title: "Hộp thư", assignee: "binh", description: "Gửi" });
  await ask(m, "update_issue", { issue: a.ref, priority: "urgent", status: "In progress" }); const h = await ask(m, "get_history", { issue: a.ref }); expect(h).toContainEqual(expect.objectContaining({ by: "an", agent: "Claude Code", what: "priority", from: "none", to: "urgent" })); expect(h).toContainEqual(expect.objectContaining({ what: "status", from: "Backlog", to: "In progress" })); expect(h.at(-1).what).toBe("created");
  const box = await ask(b, "get_inbox", { limit: 100 }); expect(box).toContainEqual(expect.objectContaining({ kind: "assigned", from: "an", issue: a.ref, unread: true })); expect(await ask(b, "mark_read", { issues: [a.ref] })).toEqual({ marked: 1 }); expect((await ask(b, "get_inbox", { limit: 100 })).some((x: any) => x.issue === a.ref)).toBe(false); expect((await ask(b, "get_inbox", { all: true, limit: 100 })).some((x: any) => x.issue === a.ref)).toBe(true); expect((await ask(b, "mark_read")).marked).toBeGreaterThan(0);
  const c = await ask(m, "add_comment", { issue: a.ref, text: "Sai chính tả" }); await ask(m, "edit_comment", { comment: c.id, text: "Đúng chính tả" }); await ask(m, "react", { issue: a.ref, comment: c.id, emoji: "🎉" }); await ask(m, "react", { issue: a.ref, emoji: "👍" }); await no(m, "react", { issue: a.ref, emoji: "ok" }, /one emoji/); await no(m, "react", { issue: a.ref, emoji: ":khong-co:" }, /No emoji|no emoji/);
  const i = (await an.all()).issue.find((x: any) => x.title === "Hộp thư"), me = i.createdBy; expect(i.reactions).toEqual({ "👍": [me] }); const got = (await an.get("issue/" + i.id)).body.changes.find((x: any) => x.id === c.id).v; expect(got).toMatchObject({ body: "Đúng chính tả", reactions: { "🎉": [me] } });
  const own = newId(); await an.ops(["comment.create", { id: own, issueId: i.id, body: "tay" }]); await no(m, "edit_comment", { comment: own, remove: true }, /didn't write it/); await no(b, "edit_comment", { comment: c.id, text: "x" }, /didn't write it/); await ask(m, "edit_comment", { comment: c.id, remove: true }); expect((await ask(m, "get_issue", { issue: a.ref })).discussion).toHaveLength(1);
  await ask(m, "add_link", { issue: a.ref, url: "https://a.example/x" }); await ask(m, "add_link", { issue: a.ref, url: "https://a.example/x", remove: true }); expect((await ask(m, "get_issue", { issue: a.ref })).links).toBeUndefined();
  const lb = (await an.all()).label.find((x: any) => x.name === "Bug").id; await an.ops(["template.save", { id: newId(), name: "Báo lỗi", title: "", body: "## Các bước", props: { priority: 2, labelIds: [lb] }, sort: "a0" }]); const t = await ask(m, "create_issue", { title: "Từ mẫu", template: "bao loi", priority: "low" }); expect(t).toMatchObject({ priority: "low", labels: ["Bug"] }); expect((await ask(m, "get_issue", { issue: t.ref })).description).toBe("## Các bước");
  await ask(m, "trash_issue", { issue: t.ref }); expect((await ask(m, "list_issues", { state: "trash" })).issues.map((x: any) => x.ref)).toContain(t.ref);
});

test("a status goes by its name first, and by its kind in any language", async () => {
  const m = await connect(key), a = await ask(m, "create_issue", { title: "Các bước", status: "todo" }), to = async (status: string) => (await ask(m, "update_issue", { issue: a.ref, status })).status; expect(a.status).toBe("To do");
  await ask(m, "save_status", { status: "In progress", name: "Đang làm" }); expect([await to("in progress"), await to("đang làm"), await to("In review"), await to("started"), await to("closed"), await to("cancelled")]).toEqual(["Đang làm", "Đang làm", "In review", "Đang làm", "Done", "Canceled"]);
  await no(m, "update_issue", { issue: a.ref, status: "bay" }, /There is: .*"Đang làm"/); await ask(m, "save_status", { status: "Đang làm", name: "In progress" });
});

test("an agent can do no more than its person, and a reading key only reads", async () => {
  const eyes = await connect((await agent(an, "Đọc", true)).token), names = async (m: Mcp) => (await m.listTools()).tools.map((t) => t.name).sort();
  expect(await names(eyes)).toEqual(READ); expect((await ask(eyes, "get_workspace")).can_change).toBe(false); expect((await say(eyes, "create_issue", { title: "x" }).catch((e) => ({ bad: true, text: String(e) }))).bad).toBe(true);
  const v = await agent(xem, "Mắt"), m = await connect(v.token); expect(await names(m)).toEqual([...READ, ...TALK].sort()); expect(await names(await connect((await agentOf(binh))))).toEqual(ALL.filter((t) => t !== "save_status"));
  const id = (await an.all()).user.find((u: any) => u.handle === "xem").id; await an.ops(["user.setActive", { id, active: false }]); await expect(m.listTools()).rejects.toThrow(); await an.ops(["user.setActive", { id, active: true }]); await expect(m.listTools()).rejects.toThrow();
});

test("changes by hand and by an agent stay two steps, and everybody sees them at once", async () => {
  const m = await connect(key), a = await ask(m, "create_issue", { title: "Bước" }), i = (await an.all()).issue.find((x: any) => x.title === "Bước");
  await an.ops(["issue.update", { id: i.id, priority: 1 }]); await ask(m, "update_issue", { issue: a.ref, priority: "low" });
  const l = (await an.get("issue/" + i.id)).body.changes.filter((x: any) => x.v.kind === "priority"); expect(l.map((x: any) => x.v.data.via ?? "tay").sort()).toEqual(["Claude Code", "tay"]);
});

test("a runaway agent is stopped long before the free day is used up", async () => {
  const k = await agent(an, "Vòng lặp"), m = await connect(k.token), a = await ask(m, "create_issue", { title: "Lặp" }); let last = { bad: false, text: "" }, n = 0;
  for (; n < 320 && !last.bad; n++) last = await say(m, "update_issue", { issue: a.ref, title: "Lặp " + n }); expect(last.text).toMatch(/120 changes a minute/); expect(n).toBeGreaterThan(100);
  const day = Math.floor(Date.now() / 86_400_000), k2 = await agent(an, "Nhiều"); await an.raw("POST", "__test/sql", `UPDATE token SET data='{"name":"Nhiều","read":false,"day":${day},"n":2000}' WHERE id='${k2.id}'`); await no(await connect(k2.token), "create_issue", { title: "x" }, /2000 changes today/);
  for (const name of ["agents"]) expect((await an.get(name)).status).toBe(200); void newId;
});

test("a group from 1.0.2 gets the new column and keeps its comments", async () => {
  const id = newId(), i = (await an.all()).issue[0].id; await an.ops(["comment.create", { id, issueId: i, body: "cũ" }]);
  const b = (await an.get("export")).body; for (const c of b.data.comment) delete c.via; expect((await an.post("restore", b)).status).toBe(200); expect((await an.get("issue/" + i)).body.changes.find((x: any) => x.id === id).v).toMatchObject({ body: "cũ", via: null });
  // Keys are no part of a backup, and bringing one back doesn't take them away.
  expect(JSON.stringify(b)).not.toContain("Claude Code\",\"read"); expect((await ask(await connect(key), "get_workspace")).issue_key).toBe("BE");
});

test("an agent sends the picture a person pasted, and looks at one", async () => {
  const m = await connect((await agent(an, "Ảnh")).token), { execFileSync } = await import("node:child_process"), { mkdtempSync, writeFileSync, rmSync } = await import("node:fs"), { tmpdir } = await import("node:os"), { join } = await import("node:path");
  const dir = mkdtempSync(join(tmpdir(), "drop-")), sh = (run: string, file: string) => JSON.parse(execFileSync("sh", ["-c", run.replace("PATH_OF_THE_FILE", join(dir, file))], { encoding: "utf8" }));
  // A PNG larger than one stored piece: 640 by 400, filled up behind its end.
  const png = Buffer.concat([Buffer.from("89504e470d0a1a0a0000000d49484452000002800000019008060000003bd9b2a1", "hex"), Buffer.alloc(2_000_000, 7)]); writeFileSync(join(dir, "anh dan.png"), png); writeFileSync(join(dir, "log.txt"), "dòng một\ndòng hai"); writeFileSync(join(dir, "none"), "");
  try {
    const up = await ask(m, "upload_file", { name: "lỗi [đăng nhập].png" }), f = sh(up.run, "anh dan.png");
    expect(f).toMatchObject({ type: "image/png" }); expect(f.markdown).toBe(`![lỗi \\[đăng nhập\\].png](file:${f.file})`);
    expect(sh(up.run, "anh dan.png").error).toBe("gone"); // once only
    const race = (await ask(m, "upload_file", { name: "race.txt" })).run.split(" ").at(-1);
    const first = "winner one", second = "winner two, different size";
    const results = await Promise.all([first, second].map((body) => fetch(race, { method: "PUT", body })));
    expect(results.map((r) => r.status).sort()).toEqual([200, 404]);
    const winner = results.findIndex((r) => r.ok), uploaded = await results[winner].json() as any;
    expect((await an.get("files/" + uploaded.file)).body).toBe([first, second][winner]);

    const i = await ask(m, "create_issue", { title: "Ảnh trong mô tả", description: `Màn hình lỗi:\n\n${f.markdown}` }), w = await ask(m, "get_issue", { issue: i.ref });
    expect(w.description).toContain(`(file:${f.file})`); expect(w.files).toEqual([{ id: f.file, name: "lỗi [đăng nhập].png", type: "image/png", bytes: png.length }]);
    const id = (await an.all()).issue.find((x: any) => `BE-${x.number}` === i.ref).id, meta = (await an.get("issue/" + id)).body.changes.find((x: any) => x.m === "file" && x.v.id === f.file).v; expect(meta).toMatchObject({ kind: "image", width: 640, height: 400, ready: true });
    const got = await an.raw("GET", "files/" + f.file); expect(Buffer.from(await got.arrayBuffer()).equals(png)).toBe(true);
    const seen: any = await m.callTool({ name: "view_file", arguments: { file: f.file } }); expect(seen.content[0]).toMatchObject({ type: "image", mimeType: "image/png" }); expect(Buffer.from(seen.content[0].data, "base64").equals(png)).toBe(true);
    // Straight onto an issue that is there already, and a text to read back.
    const log = sh((await ask(m, "upload_file", { name: "log.txt", issue: i.ref })).run, "log.txt"); expect(log.attached_to).toBe(i.ref); expect(await ask(m, "view_file", { file: "file:" + log.file })).toBe("dòng một\ndòng hai");
    expect((await ask(m, "get_issue", { issue: i.ref })).files).toHaveLength(2);
    expect(sh((await ask(m, "upload_file", { name: "x" })).run, "none").error).toBe("empty");
    expect((await fetch(s.url + "/api/drop/" + "a".repeat(32), { method: "PUT", body: "x" })).status).toBe(404);
    const late = (await ask(m, "upload_file", { name: "to.bin" })).run.split(" ").at(-1); expect((await fetch(late, { method: "PUT", body: new Uint8Array(26 * 1024 * 1024) })).status).toBe(413);
    await no(m, "view_file", { file: "nope" }, /no such file/); await no(m, "upload_file", { name: "a.png", issue: "BE-9999" }, /no issue/);
    // A reader may look, not send. Others' keys can't look at a file that is on no issue.
    const r = await connect((await agent(an, "Đọc", true)).token); expect((await r.listTools()).tools.map((t) => t.name)).toContain("view_file"); expect((await r.listTools()).tools.map((t) => t.name)).not.toContain("upload_file");
    const loose = sh((await ask(m, "upload_file", { name: "riêng.txt" })).run, "log.txt"); await no(r, "view_file", { file: loose.file }, /no such file/);
  } finally { rmSync(dir, { recursive: true }); }
});

test("talks in rooms as the person would, and never in a chat of two", async () => {
  const m = await connect((await agentOf(binh))), [A, B] = await Promise.all([an, binh].map(async (c) => (await c.get("state")).body.me));
  expect(await ask(m, "save_room", { name: "Đặt tên game", icon: "🎮", topic: "Càng ngộ càng tốt" })).toMatchObject({ name: "Đặt tên game" }); expect((await say(m, "save_room", { name: "dat ten game" })).bad).toBe(true);
  const r = (await an.all()).room.find((x: any) => x.name === "Đặt tên game").id, first = newId(); await an.ops(["message.send", { id: first, roomId: r, body: "Ai có tên nào hay?" }]);
  expect((await ask(m, "list_rooms")).find((x: any) => x.name === "Đặt tên game")).toMatchObject({ messages: 1, unread: 1 });
  const sent = await ask(m, "send_message", { room: "đặt tên game", text: "@an thử **Tiệm Bánh Trên Mây**", reply_to: first }); expect((await ask(m, "read_chat", { room: "Đặt tên game" })).messages).toMatchObject([{ id: first, by: "an" }, { id: sent.id, by: "binh", agent: "Claude Code", text: "@an thử **Tiệm Bánh Trên Mây**", answers: { id: first, by: "an" } }]);
  expect((await an.all()).notification.some((n: any) => n.kind === "chat" && n.issueId === r)).toBe(true); const mine = await connect((await agentOf(an))); expect((await ask(mine, "get_inbox")).some((n: any) => n.room === "Đặt tên game" && n.why === "mention")).toBe(true);
  await ask(m, "send_message", { room: "Đặt tên game", poll: { question: "Tên nào?", choices: ["Tiệm Bánh Trên Mây", "Bánh Bay"], hours: 24 } }); const p = (await ask(m, "read_chat", { room: "Đặt tên game", limit: 1 })); expect(p).toMatchObject({ messages: [{ poll: { question: "Tên nào?", choices: [{ text: "Tiệm Bánh Trên Mây", votes: 0 }, { text: "Bánh Bay", votes: 0 }] } }] }); expect(p.more_before).toBe(p.messages[0].id);
  await ask(m, "react", { message: first, emoji: "🎉" }); expect((await ask(m, "read_chat", { query: "ten nao hay" })).messages).toMatchObject([{ id: first, room: "Đặt tên game", reactions: { "🎉": 1 } }]); expect((await say(m, "react", { emoji: "🎉" })).bad).toBe(true);
  await ask(m, "edit_message", { message: sent.id, text: "đổi ý rồi" }); await ask(m, "edit_message", { message: sent.id, remove: true }); expect((await say(m, "edit_message", { message: first, remove: true })).bad).toBe(true); expect((await ask(m, "read_chat", { room: "Đặt tên game", before: p.messages[0].id })).messages.map((x: any) => x.id)).toEqual([first]);
  // What two say to each other, and what is said in a room Bình is not in.
  await an.ops(["room.create", { id: mix(A, B), kind: "dm", memberIds: [B] }]); await an.ops(["message.send", { id: newId(), roomId: mix(A, B), body: "bí mật con thỏ" }]); const x = newId(); await an.ops(["room.create", { id: x, name: "Chỉ An", memberIds: [] }], ["message.send", { id: newId(), roomId: x, body: "bí mật con rùa" }]);
  expect((await ask(m, "list_rooms")).map((q: any) => q.name)).not.toContain("Chỉ An"); expect((await ask(m, "read_chat", { query: "bi mat con" })).messages ?? []).toEqual([]); expect((await say(m, "read_chat", { room: "Chỉ An" })).bad).toBe(true); expect((await say(m, "send_message", { room: "Chỉ An", text: "x" })).bad).toBe(true);
  expect(JSON.stringify(await ask(m, "get_inbox", { all: true }))).not.toContain("thỏ");
});
