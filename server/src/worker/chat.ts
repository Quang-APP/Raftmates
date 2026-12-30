import { z } from "zod";
import { docIds, docText, isEmptyDoc } from "../shared/doc";
import type { CallLog, FileMeta, Glimpse, Message, Poll, Room, Seat } from "../shared/model";
import { EVERYONE, ID_RE, MAX_MESSAGE, MAX_PINS, MAX_ROOMS, fold, mix, newId } from "../shared/model";
import type { Db } from "./db";
import { type Ctx, OPS, atLeast, checkUser, doc, fresh, id, idN, name, need, notify, obj, op, react, setSearch, text } from "./ops";
import { Err } from "./util";

/**
 * Rooms and what is said in them. A message costs about six written rows, and reading one costs one: read marks go over the live connection and
 * only change the seat, they are in no log. The free plan has 100,000 rows a day.
 */
const PEEK = 140, OPTIONS = 20;
const level = z.enum(["all", "mentions", "none"]);
const key = z.string().regex(/^[0-9a-z]{1,8}$/);
const body = doc.refine((s) => (s as string).length <= MAX_MESSAGE, "This message is too long");

const GLIMPSE = z.object({ id: z.string().regex(ID_RE), n: z.number(), u: z.string().nullable(), text: z.string(), at: z.number(), k: z.enum(["poll", "file"]).optional(), by: z.string().nullable().optional() });
const POLL = z.object({
  q: z.string(), opts: z.array(z.object({ id: key, text: z.string(), by: z.string().nullable() })).max(OPTIONS), multi: z.boolean(), anon: z.boolean(), add: z.boolean(), ends: z.number().nullable(), closed: z.number().nullable(),
  votes: z.record(z.string(), z.array(z.string())),
});
const CALL = z.object({ at: z.number(), end: z.number(), who: z.array(z.string()).max(60), missed: z.boolean() });
/** Whether a row of a backup has the right things in its boxes. */
export function wellMade(m: "room" | "message" | "seat", v: any): boolean {
  if (m === "seat") return level.safeParse(v.level).success;
  if (m === "room") return ["room", "dm"].includes(v.kind) && (v.memberIds === null || z.array(z.string()).safeParse(v.memberIds).success) && z.array(GLIMPSE).safeParse(v.pins).success && (v.last === null || GLIMPSE.safeParse(v.last).success);
  return (v.poll === null || POLL.safeParse(v.poll).success) && (v.call == null || CALL.safeParse(v.call).success) && (v.quote === null || GLIMPSE.safeParse(v.quote).success) && Array.isArray(v.files) && v.files.every((f: any) => typeof f?.id === "string");
}

/** A room this person can see. For anyone else it isn't there at all. */
const room = (c: Ctx, i: string): Room => { const r = need(c, "room", i); if (c.user && !c.db.visible("room", r, c.user.id)) throw new Err(404, "gone", "room not found"); return r; };
const said = (c: Ctx, i: string): [Message, Room] => { const m = need(c, "message", i), r = room(c, m.roomId); if (m.deletedAt) throw new Err(404, "gone", "This message was deleted"); return [m, r]; };
const open = (r: Room) => { if (r.archivedAt) throw new Err(409, "archived", "This room is archived"); };
const mine = (c: Ctx, by: string | null) => by === c.user!.id;
const seat = (c: Ctx, r: Room, u: string): Seat => c.db.get("seat", mix(r.id, u)) ?? { id: mix(r.id, u), roomId: r.id, userId: u, read: 0, level: "all", star: false };

/** What a list, a quote or a pin says of a message. */
export function glimpse(m: Message): Glimpse {
  const words = docText(m.body).replace(/\s+/g, " ").trim(), only = m.files.length > 0 && !docText(m.body.replace(/!\[(?:\\.|[^\]\\\n])*\]\(file:[^)]*\)/g, ""));
  return { id: m.id, n: m.n, u: m.userId, text: (m.poll ? m.poll.q : only && m.files.length > 1 ? `${m.files.length}` : words).slice(0, PEEK), at: m.createdAt, ...(m.poll ? { k: "poll" as const } : only ? { k: "file" as const } : {}) };
}
/** Whoever quotes, pins or lists this message shows it as it is now. */
function again(c: Ctx, m: Message, r: Room) {
  const g = glimpse(m), gone = !!m.deletedAt, p: Partial<Room> = {};
  if (r.last?.id === m.id) p.last = g;
  if (r.pins.some((x) => x.id === m.id)) p.pins = gone ? r.pins.filter((x) => x.id !== m.id) : r.pins.map((x) => (x.id === m.id ? { ...g, by: x.by } : x));
  if (Object.keys(p).length) c.db.patch("room", r, p);
  for (const x of c.db.list("message", `WHERE replyTo=?`, m.id)) c.db.patch("message", x, { quote: gone ? null : g });
}
/** Takes along what the text names. A file that is somewhere already stays there too, if this person can see it. */
function files(c: Ctx, r: Room, s: string): FileMeta[] {
  return docIds(s, "media").slice(0, 50).flatMap((i) => {
    const f = c.db.get("file", i);
    if (!f?.ready || f.deletedAt || !["image", "video", "audio", "file"].includes(f.kind) || (f.issueId ? !c.db.visible("file", f, c.user!.id) : f.createdBy !== c.user!.id)) return [];
    // One file, two rooms: then no single message may take it away any more.
    const at = !f.issueId ? r.id : f.issueId === r.id ? r.id : SHARED;
    if (f.issueId !== at && (!f.issueId || c.db.get("room", f.issueId))) for (const x of [f.id, f.thumbId]) if (x) c.db.run(`UPDATE file SET issueId=? WHERE id=?`, at, x);
    return [{ ...f, issueId: at }];
  });
}
export const SHARED = "shared-files";
/** A chat attachment lives as long as any live message references it. Files on issues/pages are independent. */
function unlinked(c: Ctx, ids: string[]) {
  for (const id of new Set(ids)) {
    const f = c.db.get("file", id);
    if (!f || f.deletedAt || !f.issueId || (f.issueId !== SHARED && !c.db.get("room", f.issueId)) || c.db.fileRooms(id).length) continue;
    c.db.run(`UPDATE file SET issueId=NULL, deletedAt=? WHERE id=?`, c.now, id);
  }
}
const attachments = (f: FileMeta[]) => f.flatMap((x) => x.thumbId ? [x.id, x.thumbId] : [x.id]);
function ended(p: Poll, now: number) { return !!p.closed || (!!p.ends && p.ends <= now); }

/** Whom a message calls. */
function call(c: Ctx, r: Room, m: Message, was: string[] = []) {
  const ids = docIds(m.body, "mention"), g = glimpse(m), all = ids.includes(EVERYONE) && !was.includes(EVERYONE);
  const who = new Map<string, string>(), put = (u: string, why: string) => { if (u !== c.user!.id && !who.has(u) && c.db.visible("room", r, u)) who.set(u, why); };
  for (const u of ids) if (!was.includes(u) && u !== EVERYONE) put(u, "mention");
  if (m.quote?.u && !was.length && !m.editedAt) put(m.quote.u, "reply");
  if (all) for (const u of c.db.list("user", `WHERE active=1`)) put(u.id, "everyone");
  for (const [u, why] of who) if (seat(c, r, u).level !== "none") notify(c, u, r.id, "chat", { messageId: m.id, n: m.n, snippet: g.text, k: g.k, why });
}

/** What a call leaves in its room. The words are for apps that don't know of calls yet, and for the search. */
export function logged(c: Ctx, r: Room, call: CallLog) {
  const min = Math.floor((call.end - call.at) / 60_000), long = min >= 60 ? `${Math.floor(min / 60)} giờ ${min % 60} phút` : min ? `${min} phút` : `${Math.round((call.end - call.at) / 1000)} giây`;
  const m: Message = { id: newId(), roomId: r.id, n: r.n + 1, userId: c.user!.id, body: call.missed ? "📞 Cuộc gọi nhỡ" : `📞 Cuộc gọi ${long}, ${call.who.length} người`, replyTo: null, quote: null, files: [], fwd: null, poll: null, createdAt: c.now, editedAt: null, deletedAt: null, reactions: {}, via: null, call };
  c.db.put("message", m);
  c.db.patch("room", r, { n: m.n, lastAt: c.now, last: glimpse(m) });
  // Whoever was there has nothing new to read.
  for (const u of call.who) { const s = seat(c, r, u); if (s.read === m.n - 1) c.db.put("seat", { ...s, read: m.n }); }
}

const poll = obj({
  q: z.string().trim().min(1).max(300), opts: z.array(obj({ id: key, text: z.string().trim().min(1).max(120) })).min(2).max(OPTIONS), multi: z.boolean().default(false), anon: z.boolean().default(false), add: z.boolean().default(false),
  ends: z.number().int().nullable().default(null),
});
function people(c: Ctx, l: string[]): string[] { const out = [...new Set([c.user!.id, ...l])]; for (const u of out) checkUser(c, u); return out; }
/** Somebody new starts with nothing unread, although all of it is there to be read. */
export const enter = (db: Db, r: Room, u: string) => { if (!db.get("seat", mix(r.id, u))) db.put("seat", { id: mix(r.id, u), roomId: r.id, userId: u, read: r.n, level: "all", star: false }); };

function purge(c: Ctx, r: Room) {
  const { db } = c;
  for (const x of db.all<{ id: string }>(`SELECT id FROM message WHERE roomId=?`, r.id)) setSearch(db, "m:" + x.id, r.id, null);
  // A room goes as a whole, and the apps let go of all in it: no need to tell them of every message.
  const files = db.all<{ fileId: string }>(`SELECT DISTINCT fileId FROM chatFile WHERE roomId=?`, r.id).map((x) => x.fileId);
  db.run(`DELETE FROM message WHERE roomId=?`, r.id); db.run(`DELETE FROM seat WHERE roomId=?`, r.id);
  unlinked(c, files);
  // Legacy orphaned attachments assigned to the room should not survive its deletion.
  db.run(`UPDATE file SET issueId=NULL, deletedAt=COALESCE(deletedAt,?) WHERE issueId=? AND id NOT IN (SELECT fileId FROM chatFile)`, c.now, r.id);
  for (const n of db.list("notification", `WHERE issueId=?`, r.id)) db.del("notification", n);
  db.del("room", r); db.announce("room", r.id);
}

Object.assign(OPS, {
  "room.create": op("member", obj({ id, kind: z.enum(["room", "dm"]).default("room"), name: text(80).default(""), icon: text(60).default(""), topic: text(300).default(""), projectId: idN.default(null), memberIds: z.array(id).max(60).nullable().default(null) }), (c, a) => {
    const me = c.user!.id, dm = a.kind === "dm";
    if (dm) {
      const l = people(c, a.memberIds ?? []);
      if (l.length > 2 || a.id !== mix(me, l[1] ?? me)) throw new Err(400, "invalid", "A direct chat is between two people");
      // The other one may have started it a moment ago.
      if (c.db.get("room", a.id)) return;
      a = { ...a, name: "", icon: "", topic: "", projectId: null, memberIds: l };
    } else if (!a.name.trim()) throw new Err(400, "bad_name", "Give the room a name");
    fresh(c, "room", a.id);
    if (c.db.one<{ n: number }>(`SELECT COUNT(*) n FROM room WHERE kind='room'`)!.n >= MAX_ROOMS) throw new Err(409, "too_many", "The group has 300 rooms already");
    if (a.projectId) need(c, "project", a.projectId);
    c.db.put("room", { ...a, name: a.name.trim(), topic: a.topic.trim(), memberIds: a.memberIds && people(c, a.memberIds), createdBy: me, createdAt: c.now, archivedAt: null, n: 0, lastAt: c.now, last: null, pins: [] });
  }),
  "room.update": op("member", obj({ id, name: name(80).optional(), icon: text(60).optional(), topic: text(300).optional(), projectId: idN.optional(), memberIds: z.array(id).max(60).nullable().optional(), archived: z.boolean().optional() }), (c, { id, archived, memberIds, ...p }) => {
    const r = room(c, id), me = c.user!.id;
    if (r.kind === "dm") throw new Err(400, "invalid", "A direct chat has no settings of its own");
    if (p.projectId) need(c, "project", p.projectId);
    if (p.topic !== undefined) p.topic = p.topic.trim();
    const n: Partial<Room> = { ...p, ...(archived === undefined ? {} : { archivedAt: archived ? (r.archivedAt ?? c.now) : null }) };
    if (memberIds !== undefined && JSON.stringify(memberIds) !== JSON.stringify(r.memberIds)) {
      const boss = r.createdBy === me || atLeast(c, "admin"), was = r.memberIds, now = memberIds && [...new Set(memberIds)];
      // Anyone inside may bring a friend or walk out. Opening the door, closing it, or sending somebody away is for who made the room, and for admins.
      const added = now?.filter((u) => !was?.includes(u)) ?? [], left = was?.filter((u) => !now?.includes(u)) ?? [];
      if (!boss && (!now || !was || left.some((u) => u !== me))) throw new Err(403, "forbidden", "Only the person who made this room or an admin can do that");
      if (was || now) for (const u of added) checkUser(c, u);
      if (now && !was && !now.includes(me)) now.push(me);
      if (now && !now.length) return purge(c, r);
      n.memberIds = now;
      if (was) for (const u of added) enter(c.db, r, u);
      if (left.length) for (const x of c.db.list("notification", `WHERE issueId=?`, r.id)) if (left.includes(x.userId)) c.db.del("notification", x);
    }
    c.db.patch("room", r, n);
    if (n.memberIds !== undefined) c.db.announce("room", r.id);
  }),
  "room.delete": op("member", obj({ id }), (c, a) => {
    const r = room(c, a.id);
    if (!mine(c, r.createdBy) && !atLeast(c, "admin") && r.kind !== "dm") throw new Err(403, "forbidden", "Only the person who made this room or an admin can delete it");
    purge(c, r);
  }),
  "seat.set": op("viewer", obj({ roomId: id, level: level.optional(), star: z.boolean().optional(), read: z.number().int().min(0).optional() }), (c, a) => {
    const r = room(c, a.roomId), s = seat(c, r, c.user!.id);
    c.db.put("seat", { ...s, ...(a.level ? { level: a.level } : {}), ...(a.star === undefined ? {} : { star: a.star }), ...(a.read === undefined ? {} : { read: Math.min(a.read, r.n) }) });
  }),

  "message.send": op("viewer", obj({ id, roomId: id, body: body.default(""), replyTo: idN.default(null), fwd: idN.default(null), poll: poll.optional() }), (c, a) => {
    const r = room(c, a.roomId), s = a.body as string;
    open(r); fresh(c, "message", a.id);
    if (isEmptyDoc(s) && !a.poll) throw new Err(400, "empty", "Write something first");
    if (a.poll) {
      if (new Set(a.poll.opts.map((o) => o.id)).size < a.poll.opts.length || new Set(a.poll.opts.map((o) => fold(o.text))).size < a.poll.opts.length) throw new Err(400, "same", "Two choices are the same");
      if (a.poll.ends && a.poll.ends <= c.now) throw new Err(400, "dates", "The poll would be over already");
    }
    const q = a.replyTo ? c.db.get("message", a.replyTo) : null;
    if (q && q.roomId !== r.id) throw new Err(400, "bad_parent");
    const m: Message = {
      id: a.id, roomId: r.id, n: r.n + 1, userId: c.user!.id, body: s, replyTo: q?.id ?? null, quote: q && !q.deletedAt ? glimpse(q) : null, files: files(c, r, s), fwd: a.fwd && c.db.get("user", a.fwd) ? a.fwd : null,
      poll: a.poll ? { ...a.poll, opts: a.poll.opts.map((o) => ({ ...o, by: null })), closed: null, votes: {} } : null, createdAt: c.now, editedAt: null, deletedAt: null, reactions: {}, via: c.via ?? null, call: null,
    };
    c.db.put("message", m);
    c.db.patch("room", r, { n: m.n, lastAt: c.now, last: glimpse(m) });
    call(c, r, m);
  }),
  "message.edit": op("viewer", obj({ id, body }), (c, a) => {
    const [m, r] = said(c, a.id), s = a.body as string;
    if (!mine(c, m.userId) || m.call) throw new Err(403, "forbidden", "Only the writer can edit a message");
    if (isEmptyDoc(s) && !m.poll) throw new Err(400, "empty", "Write something first");
    if (s === m.body) return;
    const was = docIds(m.body, "mention");
    const before = attachments(m.files);
    c.db.patch("message", m, { body: s, editedAt: c.now, files: files(c, r, s) });
    unlinked(c, before);
    again(c, m, r);
    call(c, r, m, was);
  }),
  "message.delete": op("viewer", obj({ id }), (c, a) => {
    const [m, r] = said(c, a.id);
    if (!mine(c, m.userId) && !atLeast(c, "admin")) throw new Err(403, "forbidden", "Only the writer or an admin can delete a message");
    const before = attachments(m.files);
    c.db.patch("message", m, { body: "", deletedAt: c.now, reactions: {}, files: [], poll: null, quote: null, replyTo: null, fwd: null, call: null });
    unlinked(c, before);
    again(c, m, r);
    for (const n of c.db.list("notification", `WHERE issueId=? AND kind='chat'`, r.id)) if (n.data.messageId === m.id) c.db.del("notification", n);
  }),
  "message.react": op("viewer", obj({ id, emoji: z.string().max(40), on: z.boolean() }), (c, a) => { const [m] = said(c, a.id); c.db.patch("message", m, { reactions: react(c, m.reactions, a.emoji, a.on) }); }),
  "message.pin": op("viewer", obj({ id, on: z.boolean() }), (c, a) => {
    const [m, r] = said(c, a.id), l = r.pins.filter((x) => x.id !== m.id);
    if (a.on && l.length >= MAX_PINS) throw new Err(409, "too_many", "There are 50 pinned messages already");
    if (a.on && l.length < r.pins.length) return;
    c.db.patch("room", r, { pins: a.on ? [...l, { ...glimpse(m), by: c.user!.id }] : l });
  }),

  "poll.vote": op("viewer", obj({ id, picks: z.array(key).max(OPTIONS) }), (c, a) => {
    const [m, r] = said(c, a.id), p = m.poll, me = c.user!.id, l = [...new Set(a.picks)];
    if (!p) throw new Err(400, "invalid", "This message is no poll");
    open(r);
    if (ended(p, c.now)) throw new Err(409, "closed", "This poll is over");
    if (!p.multi && l.length > 1) throw new Err(400, "invalid", "Only one choice");
    if (l.some((k) => !p.opts.some((o) => o.id === k))) throw new Err(404, "gone", "That choice is not there");
    const votes = Object.fromEntries(p.opts.map((o) => { const v = p.votes[o.id] ?? []; return [o.id, l.includes(o.id) ? (v.includes(me) ? v : [...v, me]) : v.filter((u) => u !== me)]; }).filter(([, v]) => v.length));
    if (p.anon) c.hush = true;
    c.db.patch("message", m, { poll: { ...p, votes } });
  }),
  "poll.add": op("viewer", obj({ id, option: obj({ id: key, text: z.string().trim().min(1).max(120) }) }), (c, a) => {
    const [m] = said(c, a.id), p = m.poll;
    if (!p || !(p.add || mine(c, m.userId))) throw new Err(403, "forbidden", "Nobody else can add choices to this poll");
    if (ended(p, c.now)) throw new Err(409, "closed", "This poll is over");
    if (p.opts.length >= OPTIONS) throw new Err(409, "too_many", "There are 20 choices already");
    if (p.opts.some((o) => o.id === a.option.id || fold(o.text) === fold(a.option.text))) throw new Err(409, "same", "This choice is there already");
    if (p.anon) c.hush = true;
    c.db.patch("message", m, { poll: { ...p, opts: [...p.opts, { ...a.option, by: p.anon ? null : c.user!.id }] } });
  }),
  "poll.close": op("viewer", obj({ id, closed: z.boolean() }), (c, a) => {
    const [m] = said(c, a.id), p = m.poll;
    if (!p || (!mine(c, m.userId) && !atLeast(c, "admin"))) throw new Err(403, "forbidden", "Only the person who made the poll can close it");
    c.db.patch("message", m, { poll: { ...p, closed: a.closed ? c.now : null, ends: a.closed || !p.ends || p.ends > c.now ? p.ends : null } });
  }),
});

/** The search learns of messages when somebody searches, and once a night, not with every line that is said. */
export function indexChat(db: Db) {
  const from = Number(db.meta("chatSeq") ?? 0), to = db.seq();
  if (from >= to) return;
  let n = 0;
  for (const { id } of db.all<{ id: string }>(`SELECT DISTINCT id FROM sync WHERE m='message' AND seq>?`, from)) {
    const m = db.get("message", id), known = !!db.one(`SELECT 1 FROM searchKey WHERE key=?`, "m:" + id);
    // Most of what happens to a message later is a reaction or a vote.
    if (!m || m.deletedAt ? !known : known && !m!.editedAt && !m!.poll) continue;
    setSearch(db, "m:" + id, m?.roomId ?? "", m && !m.deletedAt ? words(m) : null); n++;
  }
  if (n) db.setMeta("chatSeq", String(to));
}
export const words = (m: Message) => docText(m.body) + (m.poll ? "\n" + [m.poll.q, ...m.poll.opts.map((o) => o.text)].join("\n") : "");

/** One page of a room: the latest, those before or after a message, or those around one. */
export function pageOf(db: Db, r: Room, q: URLSearchParams): { messages: Message[]; start: boolean; end: boolean } {
  const size = Math.min(Math.max(Number(q.get("limit")) || 60, 1), 120), num = (k: string) => { const v = q.get(k); return v !== null && /^\d{1,12}$/.test(v) ? Number(v) : null; };
  const get = (w: string, order: string, max: number, ...a: number[]) => db.list("message", `WHERE roomId=? ${w} ORDER BY n ${order} LIMIT ?`, r.id, ...a, max);
  const before = num("before"), after = num("after"), at = num("at");
  let l: Message[];
  if (after !== null) l = get("AND n>?", "ASC", size, after);
  else if (at !== null) l = [...get("AND n<?", "DESC", size / 2 | 0, at).reverse(), ...get("AND n>=?", "ASC", size / 2 | 0, at)];
  else l = get(before !== null ? "AND n<?" : "", "DESC", size, ...(before !== null ? [before] : [])).reverse();
  return { messages: l, start: !l.length ? before !== null || at !== null || r.n === 0 : l[0].n <= 1, end: l.length ? l.at(-1)!.n >= r.n : before === null };
}
