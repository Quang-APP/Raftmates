import { z } from "zod";
import { cleanDoc, docIds, docNumbers, docText, isEmptyDoc, safeUrl } from "../shared/doc";
import { merge } from "../shared/merge";
import type { Cycle, Doc, Issue, Label, ModelName, NotificationKind, Page, Role, Status, StatusType, User, ViewConfig } from "../shared/model";
import { EMOJI_NAME, ID_RE, MAX_DOC, MAX_EMOJIS, MAX_ITEMS, MAX_PAGES, MAX_TITLE, PALETTE, RANK, isEmoji, addDays, dateIn, daysBetween, fold, isDate, isOpen, newId } from "../shared/model";
import { ITEM, type Set as Laid, edit, itemsOf, wordsOf } from "./board";
import type { Db } from "./db";
import { Err } from "./util";

/** user is null for work done by the app itself (daily jobs, GitHub). */
export interface Event { kind: "created" | "done" | "comment"; issueId: string; text?: string }
export interface Ctx { db: Db; user: User | null; now: number; via?: string; events?: Event[]; /** Nobody is told who did this. */ hush?: boolean }
export type Op = { min: Role; schema: z.ZodType<any>; run: (c: Ctx, a: any) => void };

export const id = z.string().regex(ID_RE);
export const idN = id.nullable();
export const name = (max = 80) => z.string().trim().min(1).max(max);
export const text = (max: number) => z.string().max(max);
const color = z.string().regex(/^#[0-9a-f]{6}$/i);
const date = z.string().refine(isDate, "Not a date").nullable();
const sort = z.string().regex(/^[0-9A-Za-z]{1,200}$/);
export const doc = z.unknown().transform((v, x) => {
  const d = cleanDoc(v);
  if (d === null) { x.addIssue({ code: "custom", message: "This text can't be saved (too long or not valid)" }); return z.NEVER; }
  return d;
});
const statusType = z.enum(["triage", "backlog", "todo", "started", "done", "canceled"]);
export const obj = z.strictObject;

export const need = <M extends ModelName>(c: Ctx, m: M, i: string | null | undefined) => {
  const v = c.db.get(m, i);
  if (!v) throw new Err(404, "gone", `${m} not found`);
  return v;
};
export const fresh = (c: Ctx, m: ModelName, i: string) => { if (c.db.get(m, i)) throw new Err(409, "exists", `${m} already exists`); };
export const atLeast = (c: Ctx, r: Role) => !c.user || RANK[c.user.role] >= RANK[r];

// ---- side effects -----------------------------------------------------------------------------------
export function log(c: Ctx, issueId: string, kind: string, data: Record<string, unknown>) {
  const { db, now } = c, userId = c.user?.id ?? null;
  // Changing the same thing twice within three minutes reads as one step.
  if ("from" in data && "to" in data) {
    const last = db.list("activity", `WHERE issueId=? ORDER BY at DESC, id DESC LIMIT 1`, issueId)[0];
    if (last && last.kind === kind && last.userId === userId && last.data.via === c.via && now - last.at < 180_000 && "from" in last.data) {
      if (JSON.stringify(last.data.from) === JSON.stringify(data.to)) db.del("activity", last);
      else db.patch("activity", last, { data: { ...last.data, to: data.to, toName: data.toName }, at: now });
      return;
    }
  }
  db.put("activity", { id: newId(now), issueId, userId, kind, data: c.via ? { ...data, via: c.via } : data, at: now });
}
export function notify(c: Ctx, userId: string | null, issueId: string, kind: NotificationKind, data: Record<string, unknown> = {}) {
  if (!userId || userId === c.user?.id) return;
  const u = c.db.get("user", userId);
  if (!u?.active) return;
  // One unread line per issue and kind keeps the inbox short.
  const old = c.db.list("notification", `WHERE userId=? AND issueId=? AND kind=? AND readAt IS NULL ORDER BY at DESC LIMIT 1`, userId, issueId, kind)[0];
  const actorId = c.user?.id ?? null;
  if (old) c.db.patch("notification", old, { at: c.now, actorId, data: { ...data, count: ((old.data.count as number) ?? 1) + 1 } });
  else c.db.put("notification", { id: newId(c.now), userId, actorId, issueId, kind, data, at: c.now, readAt: null });
}
export function setSearch(db: Db, key: string, issueId: string, body: string | null) {
  const rid = db.one<{ rid: number }>(`SELECT rid FROM searchKey WHERE key=?`, key)?.rid;
  if (rid !== undefined) db.run(`DELETE FROM search WHERE rowid=?`, rid);
  if (body === null) { if (rid !== undefined) db.run(`DELETE FROM searchKey WHERE key=?`, key); return; }
  db.run(`INSERT INTO search (key, issueId, text) VALUES (?,?,?)`, key, issueId, fold(body).slice(0, 100_000));
  db.run(`INSERT OR REPLACE INTO searchKey VALUES (?, last_insert_rowid())`, key);
}
const indexIssue = (db: Db, i: Issue, d?: Doc | null) =>
  setSearch(db, "i:" + i.id, i.id, i.title + "\n" + docText(d === undefined ? db.get("description", i.id)?.doc : d));

const subscribe = (c: Ctx, i: Issue, ids: (string | null | undefined)[]) => {
  const next = [...new Set([...i.subscriberIds, ...ids.filter((x): x is string => !!x)])];
  if (next.length !== i.subscriberIds.length) c.db.patch("issue", i, { subscriberIds: next });
};
const firstStatus = (db: Db, ...types: StatusType[]): Status => {
  const all = db.list("status").sort((a, b) => (a.sort < b.sort ? -1 : 1));
  for (const t of types) { const s = all.find((x) => x.type === t); if (s) return s; }
  return all[0];
};
/** Files named in a text belong to that issue or page. A file already on another one stays there. */
function claimFiles(c: Ctx, issueId: string, d: Doc | null) {
  for (const f of docIds(d, "media")) {
    const m = c.db.get("file", f);
    if (m && m.issueId === null && m.kind !== "avatar" && m.kind !== "thumb" && m.kind !== "emoji" && (!c.user || m.createdBy === c.user.id)) attach(c, m.id, issueId);
  }
}
function attach(c: Ctx, fileId: string, issueId: string) {
  const f = need(c, "file", fileId), i = c.db.get("page", issueId) ? null : need(c, "issue", issueId);
  if (f.issueId === issueId) return;
  c.db.patch("file", f, { issueId });
  const t = c.db.get("file", f.thumbId);
  if (t) c.db.patch("file", t, { issueId });
  if (i) c.db.patch("issue", i, { fileCount: i.fileCount + 1 });
}
export const checkUser = (c: Ctx, u: string | null | undefined) => { if (u && !c.db.get("user", u)?.active) throw new Err(400, "bad_user", "That person is no longer in the group"); };

function cleanLabels(c: Ctx, ids: string[]): string[] {
  const out: Label[] = [];
  for (const x of new Set(ids)) {
    const l = c.db.get("label", x);
    if (!l || l.isGroup) continue;
    // A group works like a single choice: the newest one wins.
    if (l.groupId) { const k = out.findIndex((o) => o.groupId === l.groupId); if (k >= 0) out.splice(k, 1); }
    out.push(l);
  }
  return out.map((l) => l.id);
}

const issueFields = {
  title: z.string().trim().min(1).max(MAX_TITLE), statusId: id, priority: z.number().int().min(0).max(4), assigneeId: idN, labelIds: z.array(id).max(30),
  projectId: idN, milestoneId: idN, cycleId: idN, parentId: idN, estimate: z.number().int().min(0).max(100).nullable(), dueDate: date, sort,
};
const TRACKED = ["title", "statusId", "priority", "assigneeId", "labelIds", "projectId", "milestoneId", "cycleId", "parentId", "estimate", "dueDate"] as const;

function nameOf(db: Db, k: string, v: any): unknown {
  if (v === null || v === undefined) return null;
  switch (k) {
    case "statusId": return db.get("status", v)?.name;
    case "assigneeId": return db.get("user", v)?.name;
    case "projectId": return db.get("project", v)?.name;
    case "milestoneId": return db.get("milestone", v)?.name;
    case "cycleId": { const c = db.get("cycle", v); return c && (c.name || `#${c.number}`); }
    case "parentId": { const p = db.get("issue", v); return p && `${db.get("workspace", "ws")!.key}-${p.number}`; }
    case "labelIds": return (v as string[]).map((x) => db.get("label", x)?.name).filter(Boolean);
    default: return undefined;
  }
}

export function updateIssue(c: Ctx, i: Issue, p: Partial<Issue>, quiet = false) {
  const { db, now } = c, before = structuredClone(i), next: Partial<Issue> = { ...p };
  if (next.statusId && next.statusId !== i.statusId) {
    const s = need(c, "status", next.statusId);
    next.startedAt = i.startedAt ?? (s.type === "started" || s.type === "done" ? now : null);
    next.completedAt = s.type === "done" ? (i.completedAt ?? now) : null;
    next.canceledAt = s.type === "canceled" ? (i.canceledAt ?? now) : null;
  }
  if (next.assigneeId !== undefined && next.assigneeId !== i.assigneeId) checkUser(c, next.assigneeId);
  if (next.labelIds) next.labelIds = cleanLabels(c, next.labelIds);
  if (next.projectId !== undefined && next.projectId !== i.projectId) {
    if (next.projectId) need(c, "project", next.projectId);
    if (next.milestoneId === undefined) next.milestoneId = null;
  }
  if (next.milestoneId) {
    const m = need(c, "milestone", next.milestoneId), proj = next.projectId === undefined ? i.projectId : next.projectId;
    if (m.projectId !== proj) next.projectId = m.projectId;
  }
  if (next.cycleId !== undefined && next.cycleId !== i.cycleId) {
    if (next.cycleId) need(c, "cycle", next.cycleId);
    next.cycleAddedAt = next.cycleId ? now : null;
  }
  if (next.parentId !== undefined && next.parentId !== i.parentId && next.parentId) {
    let p2: Issue | null = need(c, "issue", next.parentId);
    if (p2.trashedAt) throw new Err(400, "bad_parent", "That issue is in the trash");
    for (let n = 0; p2; n++) {
      if (p2.id === i.id || n > 8) throw new Err(400, "loop", "An issue can't sit under itself");
      p2 = db.get("issue", p2.parentId);
    }
  }
  const changed = TRACKED.filter((k) => next[k] !== undefined && JSON.stringify(next[k]) !== JSON.stringify(before[k]));
  if (changed.length) next.updatedAt = now;
  db.patch("issue", i, next);
  if (!changed.length) return;
  if (changed.includes("title")) indexIssue(db, i);
  for (const k of changed) log(c, i.id, k, { from: before[k], to: i[k], fromName: nameOf(db, k, before[k]), toName: nameOf(db, k, i[k]) });
  if (quiet) return;
  if (changed.includes("assigneeId") && i.assigneeId) {
    subscribe(c, i, [i.assigneeId]);
    notify(c, i.assigneeId, i.id, "assigned");
  }
  if (changed.includes("statusId")) {
    const s = db.get("status", i.statusId)!, was = db.get("status", before.statusId);
    if (!was || isOpen(s.type) !== isOpen(was.type)) for (const u of i.subscriberIds) notify(c, u, i.id, "status", { statusId: s.id, name: s.name, type: s.type });
    if (s.type === "done" && was?.type !== "done") c.events?.push({ kind: "done", issueId: i.id });
    if (!isOpen(s.type)) for (const r of db.list("relation", `WHERE issueId=? AND type='blocks'`, i.id)) {
      const t = db.get("issue", r.relatedId);
      if (!t || t.trashedAt || !isOpen(db.get("status", t.statusId)!.type)) continue;
      const still = db.list("relation", `WHERE relatedId=? AND type='blocks'`, t.id).some((x) => {
        const b = db.get("issue", x.issueId);
        return b && !b.trashedAt && isOpen(db.get("status", b.statusId)!.type);
      });
      if (!still) notify(c, t.assigneeId ?? t.createdBy, t.id, "blocked", { by: i.id });
    }
  }
}

function setDescription(c: Ctx, i: Issue, d: Doc | null, base: number | undefined, force = false) {
  const { db, now } = c, clean = isEmptyDoc(d) ? null : d, cur = db.get("description", i.id);
  if (cur && !force && base !== undefined && base !== cur.version && cur.userId !== c.user?.id)
    throw new Err(409, "conflict", "Someone else changed this text", { version: cur.version, userId: cur.userId });
  if (JSON.stringify(cur?.doc ?? null) === JSON.stringify(clean)) return;
  const who = c.user?.id ?? null;
  // Keep the previous text when the writer changes or ten minutes have passed, newest 30.
  if (cur?.doc) {
    const last = db.one<{ at: number; userId: string | null }>(`SELECT at,userId FROM descHistory WHERE issueId=? ORDER BY version DESC LIMIT 1`, i.id);
    if (!last || last.userId !== cur.userId || cur.userId !== who || now - last.at > 600_000 || force) {
      db.run(`INSERT OR REPLACE INTO descHistory VALUES (?,?,?,?,?)`, i.id, cur.version, JSON.stringify(cur.doc), cur.userId, cur.at);
      db.run(`DELETE FROM descHistory WHERE issueId=? AND version NOT IN (SELECT version FROM descHistory WHERE issueId=? ORDER BY version DESC LIMIT 30)`, i.id, i.id);
    }
  }
  const before = docIds(cur?.doc, "mention");
  db.put("description", { id: i.id, doc: clean, version: (cur?.version ?? 0) + 1, userId: who, at: now });
  db.patch("issue", i, { hasDesc: !!clean, updatedAt: now });
  claimFiles(c, i.id, clean);
  indexIssue(db, i, clean);
  const mentioned = docIds(clean, "mention").filter((u) => !before.includes(u));
  subscribe(c, i, mentioned.filter((u) => db.get("user", u)?.active));
  for (const u of mentioned) notify(c, u, i.id, "mention", { where: "description" });
}

// ---- pages --------------------------------------------------------------------------------------------
/** A page and all that lies in it. */
export function under(db: Db, p: Page): Page[] {
  const all = db.list("page"), out = [p];
  for (let i = 0; i < out.length; i++) out.push(...all.filter((x) => x.parentId === out[i].id && !out.some((o) => o.id === x.id)));
  return out;
}
/** Lays what someone wrote over what is there now. `was` is the text they started from, so nobody's words get lost. */
export function writePage(c: Ctx, p: Page, text: string | null, base?: number, was?: string | null) {
  // An app older than canvases takes one for an empty text. What is typed there would never be seen again.
  if (p.kind === "board" && text) throw new Err(400, "not_a_text", "Trang này là canvas. Hãy cập nhật app để mở (this is a canvas: update the app to open it)");
  const { db, now } = c, cur = db.get("description", p.id), who = c.user?.id ?? null, old = cur?.doc ?? "";
  let next = text ?? "";
  if (cur && base !== undefined && base !== cur.version) {
    if (was === undefined) throw new Err(409, "conflict", "Someone else changed this text", { version: cur.version, userId: cur.userId });
    next = merge(was ?? "", old, next).trimEnd();
    if (next.length > MAX_DOC) throw new Err(400, "invalid", "This text can't be saved (too long or not valid)");
  }
  const clean = isEmptyDoc(next) ? null : next;
  if ((clean ?? "") === old) return;
  // Written in small steps all the time, so an earlier version is kept every ten minutes, and always before a large part goes.
  if (cur?.doc) {
    const last = db.one<{ at: number }>(`SELECT at FROM descHistory WHERE issueId=? ORDER BY version DESC LIMIT 1`, p.id);
    if (now - (last?.at ?? p.createdAt) > 600_000 || old.length - next.length > 400) {
      db.run(`INSERT OR REPLACE INTO descHistory VALUES (?,?,?,?,?)`, p.id, cur.version, JSON.stringify(cur.doc), cur.userId, now);
      db.run(`DELETE FROM descHistory WHERE issueId=? AND version NOT IN (SELECT version FROM descHistory WHERE issueId=? ORDER BY version DESC LIMIT 40)`, p.id, p.id);
    }
  }
  const before = docIds(cur?.doc, "mention");
  db.put("description", { id: p.id, doc: clean, version: (cur?.version ?? 0) + 1, userId: who, at: now });
  claimFiles(c, p.id, clean);
  const key = db.get("workspace", "ws")?.key ?? "", refs = [...docIds(clean, "issue"), ...docIds(clean, "page")];
  for (const n of key ? docNumbers(clean, key) : []) { const i = db.one<{ id: string }>(`SELECT id FROM issue WHERE number=?`, n)?.id; if (i) refs.push(i); }
  const now2 = [...new Set(refs)].filter((x) => x !== p.id).slice(0, 200).sort();
  // The row itself changes at most once a minute, because everybody is told each time.
  if (JSON.stringify(now2) !== JSON.stringify(p.refs) || now - p.updatedAt > 60_000 || p.updatedBy !== who && now - p.updatedAt > 5_000) db.patch("page", p, { refs: now2, updatedAt: now, updatedBy: who });
  for (const u of docIds(clean, "mention")) if (!before.includes(u)) notify(c, u, p.id, "mention", { where: "page" });
}
/** Changes on a canvas, with what follows from them for the page. */
export function writeBoard(c: Ctx, p: Page, set: Laid[], del: string[]) {
  const { db, now } = c, who = c.user?.id ?? null;
  if (p.kind !== "board") throw new Err(400, "not_a_board", "This document is not a canvas");
  const touched = edit(db, p, set, del);
  for (const x of touched) if (x.f) { const f = db.get("file", x.f); if (f && f.issueId === null && !["avatar", "thumb", "emoji"].includes(f.kind) && (!c.user || f.createdBy === c.user.id)) attach(c, f.id, p.id); }
  // The issues and pages shown on it. Looked at again only when a card came or something went.
  const refs = del.length || touched.some((x) => x.r) ? [...new Set(itemsOf(db, p.id).flatMap((x) => (x.r && x.r !== p.id ? [x.r] : [])))].slice(0, 200).sort() : p.refs;
  if (JSON.stringify(refs) !== JSON.stringify(p.refs) || now - p.updatedAt > 60_000) db.patch("page", p, { refs, updatedAt: now, updatedBy: who });
}
export function purgePage(c: Ctx, p: Page) {
  const { db } = c;
  for (const f of db.list("file", `WHERE issueId=?`, p.id)) db.patch("file", f, { deletedAt: f.deletedAt ?? c.now, issueId: null });
  for (const f of db.list("favorite", `WHERE targetId=?`, p.id)) db.del("favorite", f);
  for (const n of db.list("notification", `WHERE issueId=?`, p.id)) db.del("notification", n);
  for (const k of db.list("page", `WHERE parentId=?`, p.id)) db.patch("page", k, { parentId: null });
  const d = db.get("description", p.id);
  if (d) db.del("description", d);
  for (const t of db.list("tile", `WHERE pageId=?`, p.id)) db.del("tile", t);
  db.run(`DELETE FROM descHistory WHERE issueId=?`, p.id);
  db.run(`DELETE FROM pageText WHERE id=?`, p.id);
  setSearch(db, "p:" + p.id, p.id, null);
  db.del("page", p);
}
/** The search learns a page when somebody searches, and not at every key that is pressed in it. */
export function indexPages(db: Db) {
  // A canvas has no text of its own, so there the time of its last change says whether it is known.
  const v = `CASE WHEN p.kind='board' THEN p.updatedAt ELSE COALESCE(d.version,0) END`;
  const l = db.all<{ id: string; title: string; kind: string; version: number }>(`SELECT p.id, p.title, p.kind, ${v} version FROM page p LEFT JOIN description d ON d.id=p.id LEFT JOIN pageText t ON t.id=p.id WHERE t.id IS NULL OR t.version<>${v} OR t.title<>p.title`);
  for (const x of l) { setSearch(db, "p:" + x.id, x.id, x.title + "\n" + (x.kind === "board" ? wordsOf(itemsOf(db, x.id)) : docText(db.get("description", x.id)?.doc))); db.run(`INSERT OR REPLACE INTO pageText VALUES (?,?,?)`, x.id, x.version, x.title); }
}

export function createIssue(c: Ctx, a: any): Issue {
  const { db, now } = c;
  fresh(c, "issue", a.id);
  const number = Number(db.meta("nextNumber") ?? 1);
  const status = a.statusId ? need(c, "status", a.statusId) : firstStatus(db, "backlog", "todo", "triage");
  const base: Issue = {
    id: a.id, number, title: a.title, statusId: status.id, priority: 0, assigneeId: null, labelIds: [], projectId: null, milestoneId: null, cycleId: null,
    parentId: null, estimate: null, dueDate: null, sort: a.sort ?? "a0", createdBy: c.user?.id ?? null, createdAt: now, updatedAt: now,
    startedAt: status.type === "started" || status.type === "done" ? now : null, completedAt: status.type === "done" ? now : null,
    canceledAt: status.type === "canceled" ? now : null, trashedAt: null, cycleAddedAt: a.cycleId ? now : null,
    subscriberIds: c.user ? [c.user.id] : [], hasDesc: false, commentCount: 0, fileCount: 0, reactions: {},
  };
  checkUser(c, a.assigneeId);
  for (const [m, k] of [["project", "projectId"], ["cycle", "cycleId"], ["issue", "parentId"]] as const) if (a[k]) need(c, m, a[k]);
  let projectId = a.projectId ?? null;
  if (a.milestoneId) projectId = need(c, "milestone", a.milestoneId).projectId;
  const i = db.put("issue", {
    ...base, priority: a.priority ?? 0, assigneeId: a.assigneeId ?? null, labelIds: cleanLabels(c, a.labelIds ?? []), projectId, milestoneId: a.milestoneId ?? null,
    cycleId: a.cycleId ?? null, parentId: a.parentId ?? null, estimate: a.estimate ?? null, dueDate: a.dueDate ?? null,
  });
  db.setMeta("nextNumber", String(number + 1));
  log(c, i.id, "created", {});
  c.events?.push({ kind: "created", issueId: i.id });
  if (a.desc && !isEmptyDoc(a.desc)) setDescription(c, i, a.desc, undefined);
  else indexIssue(db, i, null);
  for (const f of a.fileIds ?? []) if (db.get("file", f)?.createdBy === c.user?.id) attach(c, f, i.id);
  if (i.assigneeId) { subscribe(c, i, [i.assigneeId]); notify(c, i.assigneeId, i.id, "assigned"); }
  return i;
}

/** Really removes an issue and everything that hangs on it. */
export function purgeIssue(c: Ctx, i: Issue) {
  const { db } = c;
  for (const m of ["comment", "activity", "link", "notification"] as const)
    for (const x of db.list(m, `WHERE issueId=?`, i.id)) { if (m === "comment") setSearch(db, "c:" + x.id, i.id, null); db.del(m, x as any); }
  for (const f of db.list("file", `WHERE issueId=?`, i.id)) db.patch("file", f, { deletedAt: f.deletedAt ?? c.now, issueId: null });
  for (const r of db.list("relation", `WHERE issueId=? OR relatedId=?`, i.id, i.id)) db.del("relation", r);
  for (const f of db.list("favorite", `WHERE kind='issue' AND targetId=?`, i.id)) db.del("favorite", f);
  for (const k of db.list("issue", `WHERE parentId=?`, i.id)) db.patch("issue", k, { parentId: null });
  const d = db.get("description", i.id);
  if (d) db.del("description", d);
  db.run(`DELETE FROM descHistory WHERE issueId=?`, i.id);
  setSearch(db, "i:" + i.id, i.id, null);
  db.del("issue", i);
}

export function completeCycle(c: Ctx, cy: Cycle, to: string | "next" | null) {
  const { db, now } = c;
  if (cy.completedAt) throw new Err(400, "already", "This cycle is already finished");
  const items = db.list("issue", `WHERE cycleId=? AND trashedAt IS NULL`, cy.id);
  const types = new Map(db.list("status").map((s) => [s.id, s.type]));
  const open = items.filter((i) => isOpen(types.get(i.statusId)!)), done = items.filter((i) => types.get(i.statusId) === "done");
  let target: string | null = null;
  if (to === "next") {
    const nx = db.list("cycle", `WHERE completedAt IS NULL AND id<>? ORDER BY startDate LIMIT 1`, cy.id)[0];
    target = nx?.id ?? newCycle(c, newId(now), addDays(cy.endDate, 1)).id;
  } else if (to) {
    const t = need(c, "cycle", to);
    if (t.completedAt || t.id === cy.id) throw new Err(400, "bad_cycle", "Pick a cycle that is still open");
    target = t.id;
  }
  db.patch("cycle", cy, { completedAt: now, stats: { total: items.length, done: done.length } });
  for (const i of open) updateIssue(c, i, { cycleId: target }, true);
}
export function newCycle(c: Ctx, cid: string, start: string, end?: string, nm = "", goal = ""): Cycle {
  const { db } = c, ws = db.get("workspace", "ws")!;
  const endDate = end ?? addDays(start, ws.cycleWeeks * 7 - 1);
  if (endDate < start) throw new Err(400, "dates", "The end date is before the start date");
  if (daysBetween(start, endDate) > 366) throw new Err(400, "dates", "A cycle can last a year at most");
  clash(c, cid, start, endDate);
  const number = (db.one<{ n: number | null }>(`SELECT MAX(number) n FROM cycle`)?.n ?? 0) + 1;
  return db.put("cycle", { id: cid, number, name: nm, goal, startDate: start, endDate, completedAt: null, stats: null });
}
const clash = (c: Ctx, cid: string, s: string, e: string) => {
  const x = c.db.list("cycle", `WHERE id<>? AND completedAt IS NULL AND startDate<=? AND endDate>=? LIMIT 1`, cid, e, s)[0];
  if (x) throw new Err(409, "overlap", `These dates overlap with cycle ${x.number}`, { number: x.number });
};

const FIELDS = ["status", "statusType", "assignee", "priority", "label", "project", "milestone", "cycle", "creator", "due", "text", "relation"] as const;
const viewConfig = obj({
  layout: z.enum(["list", "board"]), groupBy: z.enum(["status", "assignee", "priority", "project", "milestone", "cycle", "label", "none"]),
  sortBy: z.enum(["manual", "priority", "updated", "created", "due", "title"]),
  filters: z.array(obj({ field: z.enum(FIELDS), not: z.boolean().optional(), values: z.array(z.string().max(200)).max(50) })).max(20),
  showDone: z.enum(["all", "recent", "none"]), showSub: z.boolean(), showEmpty: z.boolean(),
}) satisfies z.ZodType<ViewConfig>;

export const op = <S extends z.ZodType>(min: Role, schema: S, run: (c: Ctx, a: z.infer<S>) => void): Op => ({ min, schema, run: run as any });

/** Any emoji, or `:id:` for one of the group's own. */
export function react(c: Ctx, now: Record<string, string[]>, emoji: string, on: boolean): Record<string, string[]> {
  const own = emoji.startsWith(":") && emoji.endsWith(":");
  // Taking one back must work even after the emoji was deleted.
  if (on && !(own ? c.db.get("emoji", emoji.slice(1, -1)) : isEmoji(emoji))) throw new Err(400, "invalid");
  const me = c.user!.id, r = structuredClone(now), l = (r[emoji] ?? []).filter((u) => u !== me);
  if (on) l.push(me);
  if (l.length) r[emoji] = l; else delete r[emoji];
  if (Object.keys(r).length > 24) throw new Err(409, "too_many", "There are enough different reactions here");
  return r;
}
export const OPS: Record<string, Op> = {
  // ---- workspace, people --------------------------------------------------------------------------
  "workspace.update": op("admin", obj({
    name: name(60), key: z.string().regex(/^[A-Z][A-Z0-9]{0,5}$/), tz: z.string().max(60).refine((t) => { try { new Intl.DateTimeFormat("en", { timeZone: t }); return true; } catch { return false; } }),
    cycleWeeks: z.number().int().min(1).max(8), cycleAuto: z.boolean(),
  }).partial(), (c, a) => c.db.patch("workspace", need(c, "workspace", "ws"), a)),
  "user.updateMe": op("viewer", obj({ name: name(60), color, avatarId: idN }).partial(), (c, a) => {
    if (a.avatarId) { const f = need(c, "file", a.avatarId); if (f.kind !== "avatar" || f.createdBy !== c.user!.id || !f.ready) throw new Err(400, "bad_file"); }
    const u = need(c, "user", c.user!.id);
    if (a.avatarId !== undefined && u.avatarId && u.avatarId !== a.avatarId) { const o = c.db.get("file", u.avatarId); if (o) c.db.patch("file", o, { deletedAt: c.now }); }
    c.db.patch("user", u, a);
  }),
  "user.setRole": op("admin", obj({ id, role: z.enum(["owner", "admin", "member", "viewer"]) }), (c, a) => {
    const u = need(c, "user", a.id);
    if ((u.role === "owner" || a.role === "owner") && c.user!.role !== "owner") throw new Err(403, "forbidden", "Only an owner can do that");
    if (u.role === "owner" && a.role !== "owner") lastOwner(c, u);
    c.db.patch("user", u, { role: a.role });
  }),
  "user.setActive": op("admin", obj({ id, active: z.boolean() }), (c, a) => {
    const u = need(c, "user", a.id);
    if (u.id === c.user!.id) throw new Err(400, "self", "You can't remove yourself");
    if (u.role === "owner" && c.user!.role !== "owner") throw new Err(403, "forbidden", "Only an owner can do that");
    if (u.role === "owner" && !a.active) lastOwner(c, u);
    c.db.patch("user", u, { active: a.active });
    if (!a.active) {
      c.db.run(`DELETE FROM session WHERE userId=?`, u.id);
      c.db.run(`DELETE FROM token WHERE kind='reset' AND data=?`, u.id);
      c.db.run(`DELETE FROM token WHERE kind='agent' AND createdBy=?`, u.id);
    }
  }),

  // ---- statuses, labels ---------------------------------------------------------------------------
  "status.create": op("admin", obj({ id, name: name(40), type: statusType, color, sort }), (c, a) => { fresh(c, "status", a.id); c.db.put("status", a); }),
  "status.update": op("admin", obj({ id, name: name(40).optional(), color: color.optional(), sort: sort.optional() }), (c, { id, ...p }) => c.db.patch("status", need(c, "status", id), p)),
  "status.delete": op("admin", obj({ id, moveTo: id }), (c, a) => {
    const s = need(c, "status", a.id), to = need(c, "status", a.moveTo);
    if (s.id === to.id) throw new Err(400, "same", "Pick another status");
    const same = c.db.list("status", `WHERE type=?`, s.type);
    if (same.length === 1 && ["todo", "started", "done", "canceled"].includes(s.type)) throw new Err(400, "last", "Keep at least one status of this kind");
    for (const i of c.db.list("issue", `WHERE statusId=?`, s.id)) updateIssue(c, i, { statusId: to.id }, true);
    c.db.del("status", s);
  }),
  "label.create": op("member", obj({ id, name: name(50), color, description: text(200).default(""), isGroup: z.boolean().default(false), groupId: idN.default(null) }), (c, a) => {
    fresh(c, "label", a.id); labelName(c, a.name, a.id, a.groupId);
    if (a.groupId && !need(c, "label", a.groupId).isGroup) throw new Err(400, "bad_group");
    c.db.put("label", { ...a, groupId: a.isGroup ? null : a.groupId });
  }),
  "label.update": op("member", obj({ id, name: name(50).optional(), color: color.optional(), description: text(200).optional(), groupId: idN.optional() }), (c, { id, ...p }) => {
    const l = need(c, "label", id);
    if (p.groupId && (l.isGroup || !need(c, "label", p.groupId).isGroup)) throw new Err(400, "bad_group");
    if (p.name) labelName(c, p.name, id, p.groupId === undefined ? l.groupId : p.groupId);
    const moved = p.groupId !== undefined && p.groupId !== l.groupId && p.groupId;
    c.db.patch("label", l, p);
    if (moved) for (const i of c.db.list("issue", `WHERE labelIds LIKE ?`, `%"${id}"%`)) { const n = cleanLabels(c, i.labelIds); if (n.length !== i.labelIds.length) c.db.patch("issue", i, { labelIds: n }); }
  }),
  "label.delete": op("member", obj({ id }), (c, a) => {
    const l = need(c, "label", a.id);
    for (const k of c.db.list("label", `WHERE groupId=?`, l.id)) c.db.patch("label", k, { groupId: null });
    for (const i of c.db.list("issue", `WHERE labelIds LIKE ?`, `%"${l.id}"%`)) c.db.patch("issue", i, { labelIds: i.labelIds.filter((x) => x !== l.id) });
    c.db.del("label", l);
  }),

  // ---- projects -----------------------------------------------------------------------------------
  "project.create": op("member", obj({
    id, name: name(100), summary: text(500).default(""), icon: text(60).default("🚣"), color: color.default(PALETTE[0]), status: z.enum(["planned", "active", "paused", "done", "canceled"]).default("planned"),
    leadId: idN.default(null), startDate: date.default(null), targetDate: date.default(null), sort,
  }), (c, a) => { fresh(c, "project", a.id); checkUser(c, a.leadId); range(a.startDate, a.targetDate); c.db.put("project", { ...a, health: null, createdAt: c.now, archivedAt: null }); }),
  "project.update": op("member", obj({
    id, name: name(100).optional(), summary: text(500).optional(), icon: text(60).optional(), color: color.optional(), status: z.enum(["planned", "active", "paused", "done", "canceled"]).optional(),
    leadId: idN.optional(), startDate: date.optional(), targetDate: date.optional(), sort: sort.optional(), archived: z.boolean().optional(),
  }), (c, { id, archived, ...p }) => {
    const x = need(c, "project", id);
    if (p.leadId && p.leadId !== x.leadId) checkUser(c, p.leadId);
    range(p.startDate === undefined ? x.startDate : p.startDate, p.targetDate === undefined ? x.targetDate : p.targetDate);
    c.db.patch("project", x, { ...p, ...(archived === undefined ? {} : { archivedAt: archived ? c.now : null }) });
  }),
  "project.delete": op("admin", obj({ id }), (c, a) => {
    const p = need(c, "project", a.id);
    for (const i of c.db.list("issue", `WHERE projectId=?`, p.id)) c.db.patch("issue", i, { projectId: null, milestoneId: null });
    for (const x of c.db.list("page", `WHERE projectId=?`, p.id)) c.db.patch("page", x, { projectId: null });
    for (const x of c.db.list("room", `WHERE projectId=?`, p.id)) c.db.patch("room", x, { projectId: null });
    for (const m of c.db.list("milestone", `WHERE projectId=?`, p.id)) c.db.del("milestone", m);
    for (const u of c.db.list("projectUpdate", `WHERE projectId=?`, p.id)) c.db.del("projectUpdate", u);
    for (const f of c.db.list("favorite", `WHERE targetId=?`, p.id)) c.db.del("favorite", f);
    c.db.del("project", p);
  }),
  "projectUpdate.create": op("member", obj({ id, projectId: id, health: z.enum(["on", "risk", "off"]), body: doc }), (c, a) => {
    fresh(c, "projectUpdate", a.id);
    const p = need(c, "project", a.projectId);
    c.db.put("projectUpdate", { ...a, userId: c.user!.id, at: c.now });
    c.db.patch("project", p, { health: a.health });
  }),
  "projectUpdate.delete": op("member", obj({ id }), (c, a) => {
    const u = need(c, "projectUpdate", a.id);
    if (u.userId !== c.user!.id && !atLeast(c, "admin")) throw new Err(403, "forbidden");
    c.db.del("projectUpdate", u);
    const last = c.db.list("projectUpdate", `WHERE projectId=? ORDER BY at DESC LIMIT 1`, u.projectId)[0], p = c.db.get("project", u.projectId);
    if (p) c.db.patch("project", p, { health: last?.health ?? null });
  }),
  "milestone.create": op("member", obj({ id, projectId: id, name: name(100), description: text(500).default(""), targetDate: date.default(null), sort }), (c, a) => { fresh(c, "milestone", a.id); need(c, "project", a.projectId); c.db.put("milestone", a); }),
  "milestone.update": op("member", obj({ id, name: name(100).optional(), description: text(500).optional(), targetDate: date.optional(), sort: sort.optional() }), (c, { id, ...p }) => c.db.patch("milestone", need(c, "milestone", id), p)),
  "milestone.delete": op("member", obj({ id }), (c, a) => {
    const m = need(c, "milestone", a.id);
    for (const i of c.db.list("issue", `WHERE milestoneId=?`, m.id)) c.db.patch("issue", i, { milestoneId: null });
    c.db.del("milestone", m);
  }),

  // ---- pages --------------------------------------------------------------------------------------
  "page.create": op("member", obj({ id, kind: z.enum(["doc", "board"]).default("doc"), title: text(MAX_TITLE).default(""), icon: text(60).default(""), projectId: idN.default(null), parentId: idN.default(null), sort, doc: doc.nullable().optional() }), (c, { doc: d, ...a }) => {
    fresh(c, "page", a.id); fresh(c, "issue", a.id);
    if (c.db.one<{ n: number }>(`SELECT COUNT(*) n FROM page`)!.n >= MAX_PAGES) throw new Err(409, "too_many", "The group has 2000 documents already");
    const up = a.parentId ? need(c, "page", a.parentId) : null;
    if (up?.trashedAt) throw new Err(400, "bad_parent", "That document is in the trash");
    const projectId = up ? up.projectId : a.projectId;
    if (projectId) need(c, "project", projectId);
    const p = c.db.put("page", { ...a, title: a.title.trim(), projectId, createdBy: c.user?.id ?? null, createdAt: c.now, updatedBy: c.user?.id ?? null, updatedAt: c.now, trashedAt: null, refs: [] });
    if (d && !isEmptyDoc(d as string)) writePage(c, p, d as string);
  }),
  "page.update": op("member", obj({ id, title: text(MAX_TITLE).optional(), icon: text(60).optional(), projectId: idN.optional(), parentId: idN.optional(), sort: sort.optional() }), (c, { id, ...a }) => {
    const p = need(c, "page", id);
    if (p.trashedAt) throw new Err(409, "trashed", "This document is in the trash");
    if (a.title !== undefined) a.title = a.title.trim();
    if (a.parentId) {
      const up = need(c, "page", a.parentId);
      if (up.trashedAt) throw new Err(400, "bad_parent", "That document is in the trash");
      if (under(c.db, p).some((x) => x.id === up.id)) throw new Err(400, "loop", "A document can't lie in itself");
      a.projectId = up.projectId;
    } else if (a.projectId !== undefined && a.projectId !== p.projectId && a.parentId === undefined) a.parentId = null;
    if (a.projectId) need(c, "project", a.projectId);
    const words = a.title !== undefined && a.title !== p.title || a.icon !== undefined && a.icon !== p.icon;
    c.db.patch("page", p, { ...a, ...(words ? { updatedAt: c.now, updatedBy: c.user?.id ?? null } : {}) });
    // What lies in it goes along.
    if (a.projectId !== undefined) for (const x of under(c.db, p)) c.db.patch("page", x, { projectId: a.projectId });
  }),
  "page.write": op("member", obj({ id, doc: doc.nullable(), base: z.number().int().optional(), was: doc.nullable().optional() }), (c, a) => {
    const p = need(c, "page", a.id);
    if (p.trashedAt) throw new Err(409, "trashed", "This document is in the trash");
    writePage(c, p, a.doc as string | null, a.base, a.was as string | null | undefined);
  }),
  "board.edit": op("member", obj({ id, set: z.array(ITEM).max(MAX_ITEMS).default([]), del: z.array(text(22)).max(MAX_ITEMS).default([]) }), (c, a) => {
    const p = need(c, "page", a.id);
    if (p.trashedAt) throw new Err(409, "trashed", "This document is in the trash");
    writeBoard(c, p, a.set, a.del);
  }),
  "page.trash": op("member", obj({ id }), (c, a) => { for (const p of under(c.db, need(c, "page", a.id))) if (!p.trashedAt) c.db.patch("page", p, { trashedAt: c.now }); }),
  "page.restore": op("member", obj({ id }), (c, a) => {
    const p = need(c, "page", a.id), at = p.trashedAt;
    if (!at) return;
    // Only what went with it: a page thrown away before that stays where it is.
    const l = under(c.db, p).filter((x) => x.trashedAt === at), up = c.db.get("page", p.parentId);
    for (const x of l) c.db.patch("page", x, { trashedAt: null, projectId: c.db.get("project", x.projectId) ? x.projectId : null, ...(x.id === p.id && (!up || up.trashedAt) ? { parentId: null } : {}) });
  }),
  "page.purge": op("admin", obj({ id }), (c, a) => { const p = need(c, "page", a.id); if (!p.trashedAt) throw new Err(400, "not_trashed", "Move it to the trash first"); for (const x of under(c.db, p).reverse()) if (x.trashedAt) purgePage(c, x); }),

  // ---- cycles -------------------------------------------------------------------------------------
  "cycle.create": op("member", obj({ id, startDate: z.string().refine(isDate), endDate: z.string().refine(isDate).optional(), name: text(60).default(""), goal: text(300).default("") }), (c, a) => { fresh(c, "cycle", a.id); newCycle(c, a.id, a.startDate, a.endDate, a.name, a.goal); }),
  "cycle.update": op("member", obj({ id, name: text(60).optional(), goal: text(300).optional(), startDate: z.string().refine(isDate).optional(), endDate: z.string().refine(isDate).optional() }), (c, { id, ...p }) => {
    const x = need(c, "cycle", id), s = p.startDate ?? x.startDate, e = p.endDate ?? x.endDate;
    if (e < s) throw new Err(400, "dates", "The end date is before the start date");
    if ((p.startDate || p.endDate) && !x.completedAt) clash(c, id, s, e);
    c.db.patch("cycle", x, p);
  }),
  "cycle.complete": op("member", obj({ id, moveTo: z.union([id, z.literal("next")]).nullable() }), (c, a) => completeCycle(c, need(c, "cycle", a.id), a.moveTo)),
  "cycle.reopen": op("admin", obj({ id }), (c, a) => { const x = need(c, "cycle", a.id); clash(c, x.id, x.startDate, x.endDate); c.db.patch("cycle", x, { completedAt: null, stats: null }); }),
  "cycle.delete": op("admin", obj({ id }), (c, a) => {
    const x = need(c, "cycle", a.id);
    for (const i of c.db.list("issue", `WHERE cycleId=?`, x.id)) c.db.patch("issue", i, { cycleId: null, cycleAddedAt: null });
    for (const f of c.db.list("favorite", `WHERE targetId=?`, x.id)) c.db.del("favorite", f);
    c.db.del("cycle", x);
  }),

  // ---- issues -------------------------------------------------------------------------------------
  "issue.create": op("member", obj({ id, ...z.object(issueFields).partial().required({ title: true }).shape, desc: doc.optional(), fileIds: z.array(id).max(50).optional() }), (c, a) => void createIssue(c, a)),
  /** Brings an issue over from another tool, keeping its number and dates. */
  "issue.import": op("admin", obj({
    id, ...z.object(issueFields).partial().required({ title: true }).shape, desc: doc.optional(), number: z.number().int().min(1).max(1_000_000).optional(),
    createdAt: z.number().int().optional(), completedAt: z.number().int().nullable().optional(), createdBy: idN.optional(),
  }), (c, { number, createdAt, completedAt, createdBy, ...a }) => {
    const { db } = c, next = Number(db.meta("nextNumber") ?? 1);
    const free = number && !db.one(`SELECT 1 FROM issue WHERE number=?`, number) ? number : next;
    db.setMeta("nextNumber", String(free));
    const i = createIssue({ ...c, events: undefined }, a);
    db.setMeta("nextNumber", String(Math.max(next, free + 1)));
    const t = (x: number | null | undefined) => (x && x > 0 && x <= c.now ? x : undefined);
    db.patch("issue", i, {
      ...(t(createdAt) ? { createdAt: t(createdAt)! } : {}), ...(i.completedAt && t(completedAt) ? { completedAt: t(completedAt)! } : {}),
      ...(createdBy !== undefined ? { createdBy: createdBy && db.get("user", createdBy) ? createdBy : null } : {}),
    });
  }),
  "issue.update": op("member", obj({ id, ...z.object(issueFields).partial().shape }), (c, { id, ...p }) => {
    const i = need(c, "issue", id);
    if (i.trashedAt) throw new Err(409, "trashed", "This issue is in the trash");
    updateIssue(c, i, p as Partial<Issue>);
  }),
  "issue.describe": op("member", obj({ id, doc: doc.nullable(), base: z.number().int().optional(), force: z.boolean().optional() }), (c, a) => setDescription(c, need(c, "issue", a.id), a.doc as Doc | null, a.base, a.force)),
  "issue.trash": op("member", obj({ id }), (c, a) => { const i = need(c, "issue", a.id); if (!i.trashedAt) { c.db.patch("issue", i, { trashedAt: c.now }); log(c, i.id, "trashed", {}); } }),
  "issue.restore": op("member", obj({ id }), (c, a) => {
    const i = need(c, "issue", a.id);
    if (!i.trashedAt) return;
    c.db.patch("issue", i, { trashedAt: null, statusId: c.db.get("status", i.statusId) ? i.statusId : firstStatus(c.db, "backlog", "todo").id });
    log(c, i.id, "restored", {});
  }),
  "issue.purge": op("admin", obj({ id }), (c, a) => { const i = need(c, "issue", a.id); if (!i.trashedAt) throw new Err(400, "not_trashed", "Move it to the trash first"); purgeIssue(c, i); }),
  "issue.subscribe": op("viewer", obj({ id, on: z.boolean() }), (c, a) => {
    const i = need(c, "issue", a.id), me = c.user!.id;
    c.db.patch("issue", i, { subscriberIds: a.on ? [...new Set([...i.subscriberIds, me])] : i.subscriberIds.filter((x) => x !== me) });
  }),
  "relation.create": op("member", obj({ id, issueId: id, relatedId: id, type: z.enum(["blocks", "related", "duplicate"]) }), (c, a) => {
    if (a.issueId === a.relatedId) throw new Err(400, "self", "An issue can't relate to itself");
    const i = need(c, "issue", a.issueId); need(c, "issue", a.relatedId); fresh(c, "relation", a.id);
    const pair = c.db.list("relation", `WHERE (issueId=? AND relatedId=?) OR (issueId=? AND relatedId=?)`, a.issueId, a.relatedId, a.relatedId, a.issueId);
    for (const r of pair) c.db.del("relation", r);
    c.db.put("relation", a);
    log(c, a.issueId, "relation", { type: a.type, id: a.relatedId });
    if (a.type === "duplicate" && isOpen(need(c, "status", i.statusId).type)) updateIssue(c, i, { statusId: firstStatus(c.db, "canceled").id });
  }),
  "relation.delete": op("member", obj({ id }), (c, a) => c.db.del("relation", need(c, "relation", a.id))),

  // ---- comments -----------------------------------------------------------------------------------
  "comment.create": op("viewer", obj({ id, issueId: id, parentId: idN.default(null), body: doc, fileIds: z.array(id).max(50).optional() }), (c, a) => {
    if (isEmptyDoc(a.body)) throw new Err(400, "empty", "Write something first");
    const i = need(c, "issue", a.issueId);
    fresh(c, "comment", a.id);
    if (a.parentId) { const p = need(c, "comment", a.parentId); if (p.issueId !== i.id) throw new Err(400, "bad_parent"); a.parentId = p.parentId ?? p.id; }
    c.db.put("comment", { id: a.id, issueId: i.id, userId: c.user!.id, parentId: a.parentId, body: a.body, createdAt: c.now, editedAt: null, reactions: {}, via: c.via ?? null, closedAt: null, closedBy: null });
    // An answer opens a settled talk again.
    if (a.parentId) { const p = need(c, "comment", a.parentId); if (p.closedAt) c.db.patch("comment", p, { closedAt: null, closedBy: null }); }
    c.db.patch("issue", i, { commentCount: i.commentCount + 1, updatedAt: c.now });
    claimFiles(c, i.id, a.body);
    setSearch(c.db, "c:" + a.id, i.id, docText(a.body));
    const m = docIds(a.body, "mention").filter((u) => c.db.get("user", u)?.active), snippet = docText(a.body).slice(0, 140);
    for (const u of m) notify(c, u, i.id, "mention", { commentId: a.id, snippet });
    for (const u of i.subscriberIds) if (!m.includes(u)) notify(c, u, i.id, "comment", { commentId: a.id, snippet });
    subscribe(c, i, [c.user!.id, ...m]);
    c.events?.push({ kind: "comment", issueId: i.id, text: snippet });
  }),
  "comment.update": op("viewer", obj({ id, body: doc }), (c, a) => {
    const x = need(c, "comment", a.id);
    if (x.userId !== c.user!.id) throw new Err(403, "forbidden", "Only the writer can edit a comment");
    if (isEmptyDoc(a.body)) throw new Err(400, "empty", "Write something first");
    const before = docIds(x.body, "mention");
    c.db.patch("comment", x, { body: a.body, editedAt: c.now });
    claimFiles(c, x.issueId, a.body);
    setSearch(c.db, "c:" + x.id, x.issueId, docText(a.body));
    for (const u of docIds(a.body, "mention")) if (!before.includes(u)) notify(c, u, x.issueId, "mention", { commentId: x.id, snippet: docText(a.body).slice(0, 140) });
  }),
  "comment.delete": op("viewer", obj({ id }), (c, a) => {
    const x = need(c, "comment", a.id);
    if (x.userId !== c.user!.id && !atLeast(c, "admin")) throw new Err(403, "forbidden", "Only the writer or an admin can delete a comment");
    const kids = c.db.list("comment", `WHERE issueId=? AND parentId=?`, x.issueId, x.id);
    for (const k of [x, ...kids]) { c.db.del("comment", k); setSearch(c.db, "c:" + k.id, x.issueId, null); }
    const i = c.db.get("issue", x.issueId);
    if (i) c.db.patch("issue", i, { commentCount: Math.max(0, i.commentCount - 1 - kids.length) });
  }),
  "comment.close": op("viewer", obj({ id, on: z.boolean() }), (c, a) => {
    const x = need(c, "comment", a.id);
    if (x.parentId) throw new Err(400, "bad_parent", "Only a whole talk can be settled");
    if (a.on !== !!x.closedAt) c.db.patch("comment", x, a.on ? { closedAt: c.now, closedBy: c.user!.id } : { closedAt: null, closedBy: null });
  }),
  "comment.react": op("viewer", obj({ id, emoji: z.string().max(40), on: z.boolean() }), (c, a) => { const x = need(c, "comment", a.id); c.db.patch("comment", x, { reactions: react(c, x.reactions, a.emoji, a.on) }); }),
  "issue.react": op("viewer", obj({ id, emoji: z.string().max(40), on: z.boolean() }), (c, a) => { const x = need(c, "issue", a.id); c.db.patch("issue", x, { reactions: react(c, x.reactions, a.emoji, a.on) }); }),

  // ---- the group's own emoji ------------------------------------------------------------------------
  "emoji.create": op("member", obj({ id, name: z.string().regex(EMOJI_NAME), fileId: id }), (c, a) => {
    fresh(c, "emoji", a.id);
    const f = need(c, "file", a.fileId);
    if (f.kind !== "emoji" || !f.ready || f.deletedAt || f.createdBy !== c.user!.id) throw new Err(400, "bad_file");
    const all = c.db.list("emoji");
    if (all.length >= MAX_EMOJIS) throw new Err(409, "too_many", "The group has 300 emoji already");
    if (all.some((e) => e.name === a.name)) throw new Err(409, "emoji_taken", "There is already an emoji with this name");
    c.db.put("emoji", { ...a, createdBy: c.user!.id, createdAt: c.now });
  }),
  "emoji.update": op("member", obj({ id, name: z.string().regex(EMOJI_NAME) }), (c, a) => {
    const e = need(c, "emoji", a.id);
    if (e.createdBy !== c.user!.id && !atLeast(c, "admin")) throw new Err(403, "forbidden");
    if (c.db.list("emoji").some((x) => x.id !== e.id && x.name === a.name)) throw new Err(409, "emoji_taken", "There is already an emoji with this name");
    c.db.patch("emoji", e, { name: a.name });
  }),
  "emoji.delete": op("member", obj({ id }), (c, a) => {
    const e = need(c, "emoji", a.id), f = c.db.get("file", e.fileId);
    if (e.createdBy !== c.user!.id && !atLeast(c, "admin")) throw new Err(403, "forbidden");
    c.db.del("emoji", e);
    if (f) c.db.patch("file", f, { deletedAt: c.now });
  }),

  // ---- files, links -------------------------------------------------------------------------------
  "file.attach": op("member", obj({ id, issueId: id }), (c, a) => { const f = need(c, "file", a.id); if (f.createdBy !== c.user!.id || f.issueId) throw new Err(403, "forbidden"); attach(c, a.id, a.issueId); }),
  "file.delete": op("member", obj({ id }), (c, a) => {
    const f = need(c, "file", a.id);
    if (f.createdBy !== c.user!.id && !atLeast(c, "admin")) throw new Err(403, "forbidden", "Only the uploader or an admin can delete a file");
    if (f.deletedAt) return;
    c.db.patch("file", f, { deletedAt: c.now });
    const t = c.db.get("file", f.thumbId);
    if (t) c.db.patch("file", t, { deletedAt: c.now });
    const i = c.db.get("issue", f.issueId);
    if (i) c.db.patch("issue", i, { fileCount: Math.max(0, i.fileCount - 1) });
  }),
  "file.restore": op("member", obj({ id }), (c, a) => {
    const f = need(c, "file", a.id);
    if (f.createdBy !== c.user!.id && !atLeast(c, "admin")) throw new Err(403, "forbidden");
    if (!f.deletedAt) return;
    c.db.patch("file", f, { deletedAt: null });
    const t = c.db.get("file", f.thumbId), i = c.db.get("issue", f.issueId);
    if (t) c.db.patch("file", t, { deletedAt: null });
    if (i) c.db.patch("issue", i, { fileCount: i.fileCount + 1 });
  }),
  "link.create": op("member", obj({ id, issueId: id, url: z.string().refine((u) => /^https?:/i.test(safeUrl(u) ?? ""), "Not a web address"), title: text(300).default("") }), (c, a) => {
    fresh(c, "link", a.id); need(c, "issue", a.issueId);
    if (c.db.list("link", `WHERE issueId=? AND url=?`, a.issueId, a.url).length) return;
    const seen = c.db.one<{ data: string }>(`SELECT data FROM card WHERE url=?`, a.url), p = seen && JSON.parse(seen.data), host = new URL(a.url).hostname.replace(/^www\./, "");
    c.db.put("link", { id: a.id, issueId: a.issueId, url: a.url, title: a.title || p?.title || host, description: p?.description ?? "", site: p?.site || host, hasImage: !!p?.image, source: "user", state: null, createdBy: c.user!.id, createdAt: c.now });
  }),
  "link.delete": op("member", obj({ id }), (c, a) => c.db.del("link", need(c, "link", a.id))),

  // ---- personal -----------------------------------------------------------------------------------
  "view.create": op("viewer", obj({ id, name: name(60), icon: text(60).default("🔭"), shared: z.boolean().default(false), config: viewConfig, sort }), (c, a) => {
    fresh(c, "view", a.id);
    if (a.shared && !atLeast(c, "member")) throw new Err(403, "forbidden");
    c.db.put("view", { ...a, ownerId: c.user!.id });
  }),
  "view.update": op("viewer", obj({ id, name: name(60).optional(), icon: text(60).optional(), shared: z.boolean().optional(), config: viewConfig.optional(), sort: sort.optional() }), (c, { id, ...p }) => {
    const v = need(c, "view", id);
    if (v.ownerId !== c.user!.id && !(v.shared && atLeast(c, "admin"))) throw new Err(403, "forbidden", "Only its owner can change this view");
    if (p.shared && !atLeast(c, "member")) throw new Err(403, "forbidden");
    c.db.patch("view", v, p);
    if (p.shared !== undefined) c.db.announce("view", id);
  }),
  "view.delete": op("viewer", obj({ id }), (c, a) => {
    const v = need(c, "view", a.id);
    if (v.ownerId !== c.user!.id && !(v.shared && atLeast(c, "admin"))) throw new Err(403, "forbidden", "Only its owner can delete this view");
    for (const f of c.db.list("favorite", `WHERE targetId=?`, v.id)) c.db.del("favorite", f);
    c.db.del("view", v);
  }),
  "favorite.set": op("viewer", obj({ id, kind: z.enum(["issue", "project", "view", "cycle", "page"]), targetId: id, on: z.boolean(), sort }), (c, a) => {
    const me = c.user!.id, old = c.db.list("favorite", `WHERE userId=? AND targetId=?`, me, a.targetId);
    if (!a.on) return old.forEach((f) => c.db.del("favorite", f));
    if (old.length) return;
    fresh(c, "favorite", a.id);
    const t = need(c, a.kind, a.targetId);
    if (!c.db.visible(a.kind, t, me)) throw new Err(404, "gone");
    c.db.put("favorite", { id: a.id, userId: me, kind: a.kind, targetId: a.targetId, sort: a.sort });
  }),
  "notification.read": op("viewer", obj({ ids: z.array(id).max(500), read: z.boolean() }), (c, a) => {
    for (const x of a.ids) { const n = c.db.get("notification", x); if (n && n.userId === c.user!.id) c.db.patch("notification", n, { readAt: a.read ? (n.readAt ?? c.now) : null }); }
  }),
  "notification.clear": op("viewer", obj({ ids: z.array(id).max(500) }), (c, a) => {
    for (const x of a.ids) { const n = c.db.get("notification", x); if (n && n.userId === c.user!.id) c.db.del("notification", n); }
  }),
  "template.save": op("member", obj({ id, name: name(60), title: text(MAX_TITLE).default(""), body: doc.nullable().default(null), props: z.object(issueFields).omit({ title: true, sort: true, parentId: true }).partial().strict().default({}), sort }), (c, a) => c.db.put("template", a as any)),
  "template.delete": op("member", obj({ id }), (c, a) => c.db.del("template", need(c, "template", a.id))),
  // What chat can do is added in chat.ts.
};

function lastOwner(c: Ctx, u: User) {
  if (!c.db.list("user", `WHERE role='owner' AND active=1`).some((x) => x.id !== u.id)) throw new Err(400, "last_owner", "Make someone else an owner first");
}
function labelName(c: Ctx, n: string, self: string, groupId: string | null) {
  if (c.db.list("label").some((l) => l.id !== self && l.groupId === groupId && fold(l.name) === fold(n))) throw new Err(409, "name_taken", "There is already a label with this name");
}
function range(s: string | null, e: string | null) { if (s && e && e < s) throw new Err(400, "dates", "The end date is before the start date"); }

export function runOps(c: Ctx, ops: { op: string; args: unknown }[]) {
  for (const { op: n, args } of ops) {
    const o = Object.hasOwn(OPS, n) ? OPS[n] : undefined;
    if (!o) throw new Err(400, "unknown_op", `Unknown operation ${String(n).slice(0, 40)}`);
    if (!atLeast(c, o.min)) throw new Err(403, "forbidden", "You don't have permission to do that");
    const p = o.schema.safeParse(args);
    if (!p.success) {
      const i = p.error.issues[0];
      throw new Err(400, "invalid", `${n}: ${i.path.join(".") || "input"} ${i.message}`, { field: String(i.path[0] ?? "") });
    }
    o.run(c, p.data);
  }
}

/** A sensible starting point, so the first screen is usable without any setup. */
export function seed(db: Db, vi: boolean) {
  const t = (en: string, v: string) => (vi ? v : en);
  const st: [string, StatusType, string][] = [
    [t("Backlog", "Để dành"), "backlog", "#8b9a97"], [t("To do", "Cần làm"), "todo", "#6f7d7b"], [t("In progress", "Đang làm"), "started", "#e0900c"],
    [t("In review", "Chờ xem lại"), "started", "#2f8be6"], [t("Done", "Xong"), "done", "#1d9a6c"], [t("Canceled", "Bỏ qua"), "canceled", "#a3aeac"],
  ];
  st.forEach(([name, type, color], i) => db.put("status", { id: newId(), name, type, color, sort: "a" + i }));
  const lb: [string, string][] = [[t("Bug", "Lỗi"), "#e5484d"], [t("Feature", "Tính năng"), "#6a6ff0"], [t("Improvement", "Cải tiến"), "#12a5b0"], [t("Question", "Câu hỏi"), "#d99b0c"]];
  for (const [name, color] of lb) db.put("label", { id: newId(), name, color, description: "", isGroup: false, groupId: null });
}

/** Once a day: due reminders, cycle hand-over, old rubbish. */
export function daily(c: Ctx) {
  const { db, now } = c, ws = db.get("workspace", "ws");
  if (!ws) return;
  const today = dateIn(ws.tz, now), DAY = 86400_000;
  const types = new Map(db.list("status").map((s) => [s.id, s.type]));
  for (const i of db.list("issue", `WHERE dueDate IS NOT NULL AND dueDate<=? AND dueDate>=? AND trashedAt IS NULL AND completedAt IS NULL AND canceledAt IS NULL`, addDays(today, 1), addDays(today, -1)))
    if (isOpen(types.get(i.statusId)!)) notify(c, i.assigneeId ?? i.createdBy, i.id, "due", { dueDate: i.dueDate });
  if (ws.cycleAuto) {
    for (let n = 0; n < 60; n++) {
      const open = db.list("cycle", `WHERE completedAt IS NULL ORDER BY startDate`);
      const over = open.find((x) => x.endDate < today);
      if (over) completeCycle(c, over, "next");
      else {
        // Keep one cycle ahead, so work can be planned into it.
        const cur = open.find((x) => x.startDate <= today);
        if (cur && !open.some((x) => x.startDate > today)) newCycle(c, newId(now), addDays(cur.endDate, 1));
        break;
      }
    }
  }
  for (const i of db.list("issue", `WHERE trashedAt IS NOT NULL AND trashedAt<?`, now - 30 * DAY)) purgeIssue(c, i);
  for (const p of db.list("page", `WHERE trashedAt IS NOT NULL AND trashedAt<?`, now - 30 * DAY)) purgePage(c, p);
  for (const n of db.list("notification", `WHERE at<? AND readAt IS NOT NULL`, now - 60 * DAY)) db.del("notification", n);
}
