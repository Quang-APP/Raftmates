import type { FileMeta, Role, User } from "../shared/model";
import { PALETTE, RANK, fold, newId } from "../shared/model";
import { enter } from "./chat";
import type { Hub } from "./hub";
import { seed } from "./ops";
import { Err, json, readJson } from "./util";

/**
 * A space is a group of its own on the same server: its own database (another object of the class Hub), its own people, keys, files and
 * backups. Nothing is shared but the way in. An account is made in one of them, its home, and from there its person opens the others without a
 * second password. The home remembers which ("tie"), and each space knows only who its own people are. No question ever asks two of them at
 * once, so there is no list in which one could show up in the other.
 *
 * The first group is called "main". It keeps the list of all spaces, by id only, so that together they stay inside the free plan.
 */
export const MAIN = "main", SPACE_RE = /^[0-9a-z]{16}$/;
const ALL_MOST = 60, MINE_MOST = 15;
/** The name of a space's object, and what its files begin with. */
export const hubName = (space: string) => (space === MAIN ? MAIN : "space:" + space);
export const fileName = (space: string, id: string) => (space === MAIN ? id : `${space}/${id}`);
/** Where its pages begin, and where its questions go. */
export const base = (origin: string, space: string) => (space === MAIN ? origin : `${origin}/s/${space}`);
export const apiBase = (origin: string, space: string) => (space === MAIN ? `${origin}/api` : `${origin}/api/~${space}`);
/** Which space an address is about, and the address inside it. */
export function split(path: string): [string, string] { const m = path.match(/^\/api\/~([0-9a-z]{16})(\/.*)$/); return m ? [m[1], "/api" + m[2]] : [MAIN, path]; }
/** A key for an agent carries its space, since all agents use one address. */
export const keyFor = (space: string, random: string) => (space === MAIN ? "rm_" + random : `rms_${space}_${random}`);
export const spaceOfKey = (key: string | null) => key?.match(/^rms_([0-9a-z]{16})_/)?.[1] ?? MAIN;

/** The person as another space gets to know them. */
export interface Persona { name: string; handle: string; color: string; cred: { salt: string; hash: string } | null; picture: { name: string; mime: string; width: number | null; height: number | null; bytes: Uint8Array } | null }
/** From where somebody comes, so that signing out there ends it here too. */
export interface From { home: string; uid: string; sid: string; ua: string }
export type Let = { error: string; status: number; message?: string } | { error?: undefined; uid: string; token: string };
export interface Glance { state: "in" | "out" | "gone"; name: string; key: string; role: Role; people: number }
interface Tie { userId: string; space: string; uid: string; at: number; locked: number }

const no = (status: number, error: string, message?: string) => ({ error, status, message });
const letters = (n: number) => { const abc = "0123456789abcdefghijklmnopqrstuvwxyz"; let s = ""; while (s.length < n) for (const b of crypto.getRandomValues(new Uint8Array(32))) if (b < 252 && s.length < n) s += abc[b % 36]; return s; };
const ties = (h: Hub, userId: string) => h.db.all<Tie>(`SELECT * FROM tie WHERE userId=? ORDER BY at`, userId);
const tieTo = (h: Hub, userId: string, space: string) => h.db.one<Tie>(`SELECT * FROM tie WHERE userId=? AND space=?`, userId, space);
function tie(h: Hub, userId: string, space: string, uid: string) { h.db.run(`INSERT OR REPLACE INTO tie VALUES (?,?,?,?,0)`, userId, space, uid, tieTo(h, userId, space)?.at ?? Date.now()); tell(h, userId); }
/** The other computers of this person look at their list again. */
function tell(h: Hub, userId: string) { for (const w of h.socketsOf(userId)) try { w.send(`{"t":"spaces"}`); } catch { /* closing */ } }

async function persona(h: Hub, u: User): Promise<Persona> {
  const f = h.db.get("file", u.avatarId), c = h.db.one<{ salt: string; hash: string }>(`SELECT salt,hash FROM cred WHERE userId=?`, u.id);
  const picture = f?.ready && f.size <= 1_500_000 ? { name: f.name, mime: f.mime, width: f.width, height: f.height, bytes: await h.bytesOf(f) } : null;
  return { name: u.name, handle: u.handle, color: u.color, cred: c ? { salt: c.salt, hash: c.hash } : null, picture };
}
const from = (h: Hub, user: User, sid: string, req: Request): From => ({ home: h.space, uid: user.id, sid, ua: (req.headers.get("user-agent") ?? "").slice(0, 300) });
const answer = (r: Let, space: string) => { if (r.error !== undefined) throw new Err(r.status, r.error, r.message); return json({ id: space, me: r.uid, token: r.token }); };

// ==== at home: what a signed-in person asks =========================================================================
export async function list(h: Hub, user: User): Promise<Response> {
  const l = await Promise.all(ties(h, user.id).map(async (t) => {
    const g = await h.other(t.space).glance(t.uid);
    if (g.state === "gone") { h.db.run(`DELETE FROM tie WHERE userId=? AND space=?`, user.id, t.space); return []; }
    return g.state === "in" ? [{ id: t.space, name: g.name, key: g.key, role: g.role, people: g.people, locked: false }].map((x) => (t.locked ? { ...x, name: "", key: "", people: 0, locked: true } : x)) : [];
  }));
  return json({ here: h.space, spaces: l.flat() });
}
export async function create(h: Hub, req: Request, user: User, sid: string): Promise<Response> {
  if (RANK[user.role] < RANK.member) throw new Err(403, "forbidden", "You don't have permission to do that");
  const a = await readJson(req), name = String(a.name ?? "").trim(), key = String(a.key ?? "").toUpperCase(), ws = h.db.get("workspace", "ws")!;
  if (!name || name.length > 60) throw new Err(400, "bad_name", "Enter a name for the space");
  if (!/^[A-Z][A-Z0-9]{0,5}$/.test(key)) throw new Err(400, "bad_key_prefix", "The issue code is 1 to 6 letters or digits");
  h.hit("space:" + user.id, 10);
  const id = letters(16), ok = await h.main().enroll(id, `${h.space}/${user.id}`);
  if (ok.error) throw new Err(409, "too_many", ok.error);
  let r: Let;
  try { r = await h.other(id).begin(id, { name, key, tz: typeof a.tz === "string" ? a.tz : ws.tz, vi: a.lang !== "en" }, await persona(h, user), from(h, user, sid, req)); }
  catch (e) { await h.main().strike(id); throw e; }
  if (r.error === undefined) tie(h, user.id, id, r.uid);
  return answer(r, id);
}
export async function open(h: Hub, req: Request, user: User, sid: string): Promise<Response> {
  const a = await readJson(req), t = tieTo(h, user.id, String(a.id ?? ""));
  if (!t) throw new Err(404, "gone");
  if (t.locked) {
    // Somebody else gave this account its password. That opens this group, but not what its person has elsewhere.
    if (typeof a.password !== "string" || !a.password) throw new Err(403, "locked", "Type the password you had before it was reset");
    h.hit("unlock:" + user.id, 10);
  }
  const r = await h.other(t.space).arrive(t.uid, from(h, user, sid, req), t.locked ? a.password : null);
  if (r.error === "gone") h.db.run(`DELETE FROM tie WHERE userId=? AND space=?`, user.id, t.space);
  if (r.error === undefined && t.locked) { h.db.run(`UPDATE tie SET locked=0 WHERE userId=? AND space=?`, user.id, t.space); tell(h, user.id); }
  return answer(r, t.space);
}
export async function join(h: Hub, req: Request, user: User, sid: string): Promise<Response> {
  const a = await readJson(req), id = String(a.id ?? "");
  if (id !== MAIN && !SPACE_RE.test(id)) throw new Err(404, "bad_link", "This link has expired or was already used");
  if (id === h.space) throw new Err(409, "already", "You are in this group already");
  if (typeof a.token !== "string" || a.token.length > 100) throw new Err(404, "bad_link", "This link has expired or was already used");
  h.hit("spacejoin:" + user.id, 20);
  const t = tieTo(h, user.id, id);
  if (t?.locked) throw new Err(403, "locked", "Type the password you had before it was reset");
  const r = await h.other(id).welcome(a.token, await persona(h, user), t?.uid ?? null, from(h, user, sid, req));
  if (r.error === undefined) tie(h, user.id, id, r.uid);
  return answer(r, id);
}
/** What happens to an account at home counts for the spaces that were opened from there. */
export async function followed(h: Hub, userId: string, what: { cred?: boolean; lock?: boolean; sid?: string; keep?: string | null }) {
  const l = ties(h, userId);
  if (!l.length) return;
  if (what.lock) h.db.run(`UPDATE tie SET locked=1 WHERE userId=?`, userId);
  const c = what.cred ? h.db.one<{ salt: string; hash: string }>(`SELECT salt,hash FROM cred WHERE userId=?`, userId) ?? null : null;
  await Promise.all(l.map((t) => h.other(t.space).left(t.uid, h.space, userId, { sid: what.sid, keep: what.keep ?? null, cred: t.locked || what.lock ? null : c }).catch(() => {})));
}

// ==== at home: where an agent of this person may go =====================================================================
/** The other spaces a key reaches: those its person is in, as whom. Not the locked ones, since those wait for the old password. */
export const reach = (h: Hub, userId: string) => ties(h, userId).filter((t) => !t.locked).map((t) => ({ space: t.space, uid: t.uid }));
export const spacesOf = async (h: Hub, userId: string) => (await Promise.all(reach(h, userId).map(async (t) => ({ ...t, ...(await h.other(t.space).glance(t.uid)) })))).filter((x) => x.state === "in");
/** Which other space a call is meant for: the one that is named, or that its links and references name. Null for this one. */
export async function whereTo(h: Hub, userId: string, host: string, named: string | undefined, refs: unknown[]): Promise<{ space: string; uid: string } | null> {
  const ws = h.db.get("workspace", "ws")!, all = reach(h, userId), low = (s: string) => fold(s.trim()), to = (space: string) => (space === h.space ? null : all.find((t) => t.space === space));
  if (named?.trim()) {
    const w = named.trim(), id = SPACE_RE.test(w) ? to(w) : undefined;
    if (id !== undefined) return id;
    const l = [{ space: h.space, uid: "", name: ws.name, key: ws.key }, ...(await spacesOf(h, userId))], one = [l.filter((x) => low(x.name) === low(w)), l.filter((x) => x.key === w.toUpperCase())].find((x) => x.length);
    if (one?.length === 1) return one[0].space === h.space ? null : { space: one[0].space, uid: one[0].uid };
    throw new Err(400, "unknown", `${one ? "More than one" : "No"} space is called ${JSON.stringify(w)}. There is: ${l.map((x) => `${JSON.stringify(x.name)} (${x.key}${one ? ", id " + x.space : ""})`).join(", ")}`);
  }
  const found = new Map<string, { space: string; uid: string } | null>();
  let near: Awaited<ReturnType<typeof spacesOf>> | undefined;
  for (const r of refs) {
    if (typeof r !== "string") continue;
    const link = r.trim().match(/^(https?:\/\/[^/]+)\/(?:s\/([0-9a-z]{16})\/)?(?:issue|page|chat)\//), key = r.trim().match(/^([a-z][a-z0-9]{0,5})-\d{1,7}$/i)?.[1].toUpperCase();
    if (link && link[1] === host) {
      const s = link[2] ?? MAIN, t = to(s);
      if (t === undefined) throw new Err(404, "gone", "That link leads to a space this person is not in");
      found.set(s, t);
    } else if (key === ws.key) found.set(h.space, null);
    else if (key) {
      const l = (near ??= await spacesOf(h, userId)).filter((x) => x.key === key);
      if (l.length > 1) throw new Err(400, "unknown", `More than one space uses the code ${key}. Say which with space: ${l.map((x) => `${JSON.stringify(x.name)} (id ${x.space})`).join(", ")}`);
      if (l.length) found.set(l[0].space, { space: l[0].space, uid: l[0].uid });
    }
  }
  if (found.size > 1) throw new Err(400, "invalid", "These belong to different spaces. Do one space at a time");
  return [...found.values()][0] ?? null;
}

// ==== in the space: what a home asks for its person ===================================================================
export function glance(h: Hub, uid: string): Glance {
  const ws = h.made ? h.db.get("workspace", "ws") : null, u = ws && h.db.get("user", uid);
  if (!ws || h.closing) return { state: "gone", name: "", key: "", role: "viewer", people: 0 };
  return u?.active ? { state: "in", name: ws.name, key: ws.key, role: u.role, people: h.db.one<{ n: number }>(`SELECT COUNT(*) n FROM user WHERE active=1`)!.n } : { state: "out", name: "", key: "", role: "viewer", people: 0 };
}
async function visit(h: Hub, uid: string, f: From): Promise<Let> {
  const { token, sid } = await h.openSession(uid, f.ua);
  h.db.run(`INSERT OR REPLACE INTO visit VALUES (?,?,?,?)`, sid, f.home, f.uid, f.sid);
  h.db.run(`DELETE FROM visit WHERE sid NOT IN (SELECT id FROM session)`);
  return { uid, token };
}
/** Makes the person known here. A name that is taken gets a number. */
async function settle(h: Hub, p: Persona, role: Role): Promise<{ user: User; file: FileMeta | null }> {
  const { db } = h, stem = p.handle.slice(0, 20);
  let handle = p.handle;
  for (let n = 2; db.one(`SELECT id FROM user WHERE handle=?`, handle); n++) handle = stem + n;
  const user: User = { id: newId(), handle, name: p.name, role, color: PALETTE.includes(p.color as any) ? p.color : PALETTE[0], avatarId: null, active: true, createdAt: Date.now() };
  if (!p.picture) return { user, file: null };
  const file: FileMeta = {
    id: newId(), issueId: null, name: p.picture.name, mime: p.picture.mime, size: p.picture.bytes.byteLength, kind: "avatar", width: p.picture.width, height: p.picture.height, duration: null, hash: null, thumbId: null,
    createdBy: user.id, createdAt: Date.now(), ready: true, deletedAt: null, originalSize: null,
  };
  await h.store(file.id).put(0, p.picture.bytes.slice().buffer);
  return { user: { ...user, avatarId: file.id }, file };
}
function write(h: Hub, p: Persona, x: { user: User; file: FileMeta | null }) {
  if (x.file) h.db.put("file", x.file, false);
  h.db.put("user", x.user);
  if (p.cred) h.db.run(`INSERT OR REPLACE INTO cred VALUES (?,?,?,?)`, x.user.id, p.cred.salt, p.cred.hash, Date.now());
}
export async function found(h: Hub, space: string, a: { name: string; key: string; tz: string; vi: boolean }, p: Persona, f: From): Promise<Let> {
  const { db } = h;
  if (h.made) return no(409, "ready");
  db.migrate();
  db.setMeta("space", space);
  let tz = "Asia/Ho_Chi_Minh";
  try { new Intl.DateTimeFormat("en", { timeZone: a.tz }); tz = String(a.tz || tz).slice(0, 60); } catch { /* keep the default */ }
  const x = await settle(h, p, "owner");
  db.tx(() => {
    db.put("workspace", { id: "ws", name: a.name, key: a.key, tz, cycleWeeks: 2, cycleAuto: false, createdAt: Date.now() });
    write(h, p, x);
    seed(db, a.vi);
    db.setMeta("ready", "1");
  });
  await h.schedule();
  return visit(h, x.user.id, f);
}
export async function arrive(h: Hub, uid: string, f: From, password: string | null): Promise<Let> {
  if (!h.made || h.closing) return no(404, "gone");
  if (!h.db.get("user", uid)?.active) return no(403, "not_in", "You are no longer in this space");
  if (password !== null && !(await h.checkPassword(uid, password))) return no(400, "wrong_password", "That was not the password");
  return visit(h, uid, f);
}
export async function welcome(h: Hub, token: string, p: Persona, uid: string | null, f: From): Promise<Let> {
  if (!h.made || h.closing) return no(404, "bad_link", "This link has expired or was already used");
  const { db } = h, invite = async () => { try { return await h.token(token, "invite"); } catch { return null; } };
  if (!(await invite())) return no(404, "bad_link", "This link has expired or was already used");
  const old = db.get("user", uid);
  // Who is in already keeps the invitation for somebody else.
  if (old?.active) return visit(h, old.id, f);
  const x = old ? null : await settle(h, p, "member");
  // Copying the picture took a moment. Look again, so a one-person link never lets two people in.
  const t = await invite();
  if (!t) { if (x?.file) await h.store(x.file.id).wipe(); return no(404, "bad_link", "This link has expired or was already used"); }
  const d = JSON.parse(t.data) as { role: Role; uses: number }, now = db.get("user", uid);
  if (!now && db.one(`SELECT id FROM user WHERE handle=?`, x!.user.handle)) x!.user.handle = `${x!.user.handle.slice(0, 18)}-${letters(4)}`;
  const user = now ? { ...now, active: true, role: d.role } : { ...x!.user, role: d.role };
  const r = db.tx(() => {
    db.run(`UPDATE token SET data=? WHERE hash=?`, JSON.stringify({ ...d, uses: d.uses - 1 }), t.hash);
    if (now) db.put("user", user); else write(h, p, { user, file: x!.file });
    for (const room of db.list("room", `WHERE memberIds IS NULL`)) enter(db, room, user.id);
  });
  h.broadcast(r.changes, r.seq, user.id);
  return visit(h, user.id, f);
}
export function left(h: Hub, uid: string, home: string, homeUid: string, w: { sid?: string; keep: string | null; cred: { salt: string; hash: string } | null }) {
  if (!h.made) return;
  const { db } = h, gone = db.all<{ sid: string }>(`SELECT sid FROM visit WHERE home=? AND uid=?${w.sid === undefined ? " AND from_<>?" : " AND from_=?"}`, home, homeUid, w.sid ?? w.keep ?? "").map((x) => x.sid);
  for (const s of gone) { db.run(`DELETE FROM session WHERE id=?`, s); db.run(`DELETE FROM visit WHERE sid=?`, s); }
  const dead = new Set(gone);
  if (dead.size) h.kick((s) => dead.has(s.s));
  if (w.cred && db.get("user", uid)) db.run(`INSERT OR REPLACE INTO cred VALUES (?,?,?,?)`, uid, w.cred.salt, w.cred.hash, Date.now());
}

// ==== leaving and closing ===============================================================================================
export function leave(h: Hub, user: User): Response {
  if (h.space === MAIN) throw new Err(400, "invalid");
  if (user.role === "owner" && !h.db.one(`SELECT 1 FROM user WHERE role='owner' AND active=1 AND id<>?`, user.id)) throw new Err(409, "last_owner", "Make somebody else an owner first, or delete the space");
  h.commit({ user }, (c) => { c.db.patch("user", c.db.get("user", user.id)!, { active: false }); });
  h.db.run(`DELETE FROM session WHERE userId=?`, user.id);
  h.db.run(`DELETE FROM token WHERE createdBy=?`, user.id);
  h.kick((s) => s.u === user.id);
  return json({ ok: true });
}
/** Gone at once for everybody. The bytes are taken away right after, by the alarm, a part at a time. */
export async function close(h: Hub, req: Request, user: User): Promise<Response> {
  if (h.space === MAIN || user.role !== "owner") throw new Err(403, "forbidden", "Only an owner can do that");
  const a = await readJson(req);
  if (String(a.name ?? "").trim() !== h.db.get("workspace", "ws")!.name) throw new Err(400, "wrong_name", "Type the name of the space exactly");
  h.db.setMeta("closing", String(Date.now()));
  h.db.run(`DELETE FROM session`); h.db.run(`DELETE FROM token`);
  h.kick(() => true);
  await h.ctxAlarm(Date.now() + 1500);
  return json({ ok: true });
}
/** One part of taking everything away. True when nothing is left. */
export async function wipe(h: Hub): Promise<boolean> {
  const { db } = h, l = [...db.all<{ id: string }>(`SELECT id FROM file LIMIT 200`).map((f) => ["file", f.id, f.id]), ...db.all<{ id: string }>(`SELECT id FROM backup LIMIT 40`).map((b) => ["backup", b.id, "backup-" + b.id])];
  for (const [table, id, name] of l) { await h.store(name).wipe(); db.run(`DELETE FROM ${table} WHERE id=?`, id); }
  if (l.length) return false;
  await h.main().strike(h.space);
  return true;
}

// ==== the first group: the list of all, and what they use together ======================================================
export function enroll(h: Hub, id: string, by: string): { error?: string } {
  const n = h.db.one<{ n: number; mine: number }>(`SELECT COUNT(*) n, COALESCE(SUM(by_=?),0) mine FROM space`, by)!;
  if (n.n >= ALL_MOST) return { error: `This server has room for ${ALL_MOST} spaces` };
  if (n.mine >= MINE_MOST) return { error: `You have made ${MINE_MOST} spaces already. Delete one first` };
  h.db.run(`INSERT INTO space VALUES (?,?,?,0,'',0)`, id, by, Date.now());
  return {};
}
export const strike = (h: Hub, id: string) => h.db.run(`DELETE FROM space WHERE id=?`, id);
/** A space tells what it uses and hears what all others use: bytes of files, and bundles of calls today. */
export function tally(h: Hub, id: string, used: number, day: string, passed: number): { used: number; passed: number } {
  if (id !== MAIN) h.db.run(`UPDATE space SET used=?, day=?, passed=? WHERE id=?`, used, day, passed, id);
  const o = h.db.one<{ u: number; p: number }>(`SELECT COALESCE(SUM(used),0) u, COALESCE(SUM(CASE WHEN day=? THEN passed ELSE 0 END),0) p FROM space WHERE id<>?`, day, id)!;
  return id === MAIN ? { used: o.u, passed: o.p } : { used: o.u + h.used(), passed: o.p + h.passedHere() };
}
export const known = (h: Hub) => h.db.all<{ id: string }>(`SELECT id FROM space`).map((x) => x.id);
