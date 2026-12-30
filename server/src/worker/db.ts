import type { Change, Delta, ModelName, Models } from "../shared/model";

/** Column kinds: t text, i number, b boolean, j JSON. "?" allows null. */
type Kind = "t" | "i" | "b" | "j" | "t?" | "i?" | "j?";
type Cols<M> = { [K in Exclude<keyof M, "id">]-?: Kind };
export const TABLES: { [M in ModelName]: Cols<Models[M]> } = {
  workspace: { name: "t", key: "t", tz: "t", cycleWeeks: "i", cycleAuto: "b", createdAt: "i" },
  user: { handle: "t", name: "t", role: "t", color: "t", avatarId: "t?", active: "b", createdAt: "i" },
  status: { name: "t", type: "t", color: "t", sort: "t" },
  label: { name: "t", color: "t", description: "t", isGroup: "b", groupId: "t?" },
  project: { name: "t", summary: "t", icon: "t", color: "t", status: "t", leadId: "t?", startDate: "t?", targetDate: "t?", sort: "t", health: "t?", createdAt: "i", archivedAt: "i?" },
  milestone: { projectId: "t", name: "t", description: "t", targetDate: "t?", sort: "t" },
  cycle: { number: "i", name: "t", goal: "t", startDate: "t", endDate: "t", completedAt: "i?", stats: "j?" },
  issue: {
    number: "i", title: "t", statusId: "t", priority: "i", assigneeId: "t?", labelIds: "j", projectId: "t?", milestoneId: "t?", cycleId: "t?",
    parentId: "t?", estimate: "i?", dueDate: "t?", sort: "t", createdBy: "t?", createdAt: "i", updatedAt: "i", startedAt: "i?", completedAt: "i?",
    canceledAt: "i?", trashedAt: "i?", cycleAddedAt: "i?", subscriberIds: "j", hasDesc: "b", commentCount: "i", fileCount: "i", reactions: "j",
  },
  relation: { issueId: "t", relatedId: "t", type: "t" },
  view: { name: "t", icon: "t", ownerId: "t", shared: "b", config: "j", sort: "t" },
  favorite: { userId: "t", kind: "t", targetId: "t", sort: "t" },
  notification: { userId: "t", actorId: "t?", issueId: "t", kind: "t", data: "j", at: "i", readAt: "i?" },
  template: { name: "t", title: "t", body: "j?", props: "j", sort: "t" },
  comment: { issueId: "t", userId: "t?", parentId: "t?", body: "j", createdAt: "i", editedAt: "i?", reactions: "j", via: "t?", closedAt: "i?", closedBy: "t?" },
  activity: { issueId: "t", userId: "t?", kind: "t", data: "j", at: "i" },
  file: {
    issueId: "t?", name: "t", mime: "t", size: "i", kind: "t", width: "i?", height: "i?", duration: "i?", hash: "t?", thumbId: "t?",
    createdBy: "t", createdAt: "i", ready: "b", deletedAt: "i?", originalSize: "i?",
  },
  link: { issueId: "t", url: "t", title: "t", description: "t", site: "t", hasImage: "b", source: "t", state: "t?", createdBy: "t?", createdAt: "i" },
  projectUpdate: { projectId: "t", userId: "t", health: "t", body: "j", at: "i" },
  emoji: { name: "t", fileId: "t", createdBy: "t?", createdAt: "i" },
  page: {
    kind: "t", title: "t", icon: "t", projectId: "t?", parentId: "t?", sort: "t", createdBy: "t?", createdAt: "i", updatedBy: "t?", updatedAt: "i", trashedAt: "i?", refs: "j",
  },
  tile: { pageId: "t", n: "i", items: "j" },
  room: { kind: "t", name: "t", icon: "t", topic: "t", projectId: "t?", memberIds: "j?", createdBy: "t?", createdAt: "i", archivedAt: "i?", n: "i", lastAt: "i", last: "j?", pins: "j" },
  message: {
    roomId: "t", n: "i", userId: "t?", body: "j", replyTo: "t?", quote: "j?", files: "j", poll: "j?", fwd: "t?", createdAt: "i", editedAt: "i?", deletedAt: "i?", reactions: "j", via: "t?", call: "j?",
  },
  seat: { roomId: "t", userId: "t", read: "i", level: "t", star: "b" },
  description: { doc: "j?", version: "i", userId: "t?", at: "i" },
};
export const ALL_MODELS = Object.keys(TABLES) as ModelName[];

const INDEXES = [
  "CREATE INDEX IF NOT EXISTS comment_issue ON comment(issueId)",
  "CREATE INDEX IF NOT EXISTS activity_issue ON activity(issueId, at)",
  "CREATE INDEX IF NOT EXISTS file_issue ON file(issueId)",
  "CREATE INDEX IF NOT EXISTS link_issue ON link(issueId)",
  "CREATE INDEX IF NOT EXISTS notification_user ON notification(userId, at)",
  "CREATE UNIQUE INDEX IF NOT EXISTS issue_number ON issue(number)",
  "CREATE UNIQUE INDEX IF NOT EXISTS user_handle ON user(handle)",
];

/**
 * Each entry runs once, in order, inside a transaction. Never edit an old entry: add a new one.
 * New columns also go into TABLES above.
 */
const create = (sql: SqlStorage, m: ModelName) => {
  const cols = Object.entries(TABLES[m]).map(([c, k]) => {
    const type = k[0] === "i" || k[0] === "b" ? "INTEGER" : "TEXT";
    return `"${c}" ${type}${(k as string).endsWith("?") ? "" : " NOT NULL"}`;
  });
  sql.exec(`CREATE TABLE IF NOT EXISTS "${m}" (id TEXT PRIMARY KEY, ${cols.join(", ")}) WITHOUT ROWID`);
};
const MIGRATIONS: ((sql: SqlStorage) => void)[] = [
  (sql) => {
    for (const m of ALL_MODELS) create(sql, m);
    for (const i of INDEXES) sql.exec(i);
    // Every change gets a number. Clients that were away ask for everything after the last number they saw.
    sql.exec(`CREATE TABLE sync (seq INTEGER PRIMARY KEY AUTOINCREMENT, m TEXT NOT NULL, id TEXT NOT NULL, owner TEXT, at INTEGER NOT NULL)`);
    sql.exec(`CREATE TABLE meta (k TEXT PRIMARY KEY, v TEXT NOT NULL) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE mutation (id TEXT PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE cred (userId TEXT PRIMARY KEY, salt TEXT NOT NULL, hash TEXT NOT NULL, changedAt INTEGER NOT NULL) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE session (id TEXT PRIMARY KEY, userId TEXT NOT NULL, createdAt INTEGER NOT NULL, seenAt INTEGER NOT NULL, ua TEXT NOT NULL) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE token (hash TEXT PRIMARY KEY, id TEXT NOT NULL, kind TEXT NOT NULL, data TEXT NOT NULL, createdBy TEXT, createdAt INTEGER NOT NULL, expiresAt INTEGER NOT NULL, usedAt INTEGER) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE attempt (k TEXT NOT NULL, at INTEGER NOT NULL)`);
    sql.exec(`CREATE INDEX attempt_k ON attempt(k, at)`);
    sql.exec(`CREATE TABLE descHistory (issueId TEXT NOT NULL, version INTEGER NOT NULL, doc TEXT, userId TEXT, at INTEGER NOT NULL, PRIMARY KEY(issueId, version)) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE preview (url TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT NOT NULL, site TEXT NOT NULL, image TEXT, at INTEGER NOT NULL) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE backup (id TEXT PRIMARY KEY, at INTEGER NOT NULL, size INTEGER NOT NULL, kind TEXT NOT NULL, issues INTEGER NOT NULL) WITHOUT ROWID`);
    sql.exec(`CREATE VIRTUAL TABLE search USING fts5(key UNINDEXED, issueId UNINDEXED, text, tokenize='unicode61 remove_diacritics 2', prefix='2 3')`);
    sql.exec(`CREATE TABLE searchKey (key TEXT PRIMARY KEY, rid INTEGER NOT NULL) WITHOUT ROWID`);
  },
  // 1.1.0. A new group has the column already, because the entry above goes by TABLES.
  (sql) => { if (!sql.exec(`SELECT 1 FROM pragma_table_info('comment') WHERE name='via'`).toArray().length) sql.exec(`ALTER TABLE comment ADD COLUMN "via" TEXT`); },
  // 1.3.0: documents. pageText says which version of a page the search knows.
  (sql) => { create(sql, "page"); sql.exec(`CREATE TABLE IF NOT EXISTS pageText (id TEXT PRIMARY KEY, version INTEGER NOT NULL, title TEXT NOT NULL) WITHOUT ROWID`); },
  // 1.4.0: canvases.
  (sql) => { create(sql, "tile"); sql.exec(`CREATE UNIQUE INDEX IF NOT EXISTS tile_page ON tile(pageId, n)`); },
  // 1.5.0: chat.
  (sql) => {
    for (const m of ["room", "message", "seat"] as const) create(sql, m);
    sql.exec(`CREATE UNIQUE INDEX IF NOT EXISTS message_room ON message(roomId, n)`);
    // These two only cost something for the few messages they are about.
    sql.exec(`CREATE INDEX IF NOT EXISTS message_reply ON message(replyTo) WHERE replyTo IS NOT NULL`);
    sql.exec(`CREATE INDEX IF NOT EXISTS message_files ON message(roomId, n) WHERE files<>'[]'`);
  },
  // 1.6.0: what a link leads to. The old `preview` table stays as it was, empty of news.
  (sql) => { sql.exec(`CREATE TABLE IF NOT EXISTS card (url TEXT PRIMARY KEY, data TEXT NOT NULL, at INTEGER NOT NULL) WITHOUT ROWID`); },
  // 1.7.0: a talk under an issue can be marked as settled.
  (sql) => {
    const has = new Set(sql.exec(`SELECT name FROM pragma_table_info('comment')`).toArray().map((x) => x.name));
    if (!has.has("closedAt")) sql.exec(`ALTER TABLE comment ADD COLUMN "closedAt" INTEGER`);
    if (!has.has("closedBy")) sql.exec(`ALTER TABLE comment ADD COLUMN "closedBy" TEXT`);
  },
  // 1.7.0: a call leaves a line in its room.
  (sql) => { if (!sql.exec(`SELECT name FROM pragma_table_info('message') WHERE name='call'`).toArray().length) sql.exec(`ALTER TABLE message ADD COLUMN "call" TEXT`); },
  // 1.8.0: spaces. tie: where else a person of this group is, and as whom. visit: which sessions here were opened from another home. space: only the first group fills it.
  (sql) => {
    sql.exec(`CREATE TABLE IF NOT EXISTS tie (userId TEXT NOT NULL, space TEXT NOT NULL, uid TEXT NOT NULL, at INTEGER NOT NULL, locked INTEGER NOT NULL, PRIMARY KEY(userId, space)) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE IF NOT EXISTS visit (sid TEXT PRIMARY KEY, home TEXT NOT NULL, uid TEXT NOT NULL, from_ TEXT NOT NULL) WITHOUT ROWID`);
    sql.exec(`CREATE TABLE IF NOT EXISTS space (id TEXT PRIMARY KEY, by_ TEXT NOT NULL, at INTEGER NOT NULL, used INTEGER NOT NULL, day TEXT NOT NULL, passed INTEGER NOT NULL) WITHOUT ROWID`);
  },
  // 1.8.4: exact attachment/thumbnail references. Backfill from the authoritative message rows.
  (sql) => {
    sql.exec(`CREATE TABLE chatFile (fileId TEXT NOT NULL, messageId TEXT NOT NULL, roomId TEXT NOT NULL, PRIMARY KEY(fileId,messageId)) WITHOUT ROWID`);
    sql.exec(`CREATE INDEX chatFile_message ON chatFile(messageId)`);
    sql.exec(`CREATE INDEX chatFile_room ON chatFile(roomId)`);
    const refs = (row: string) => `SELECT json_extract(j.value,'$.id'), ${row}.id, ${row}.roomId FROM json_each(${row}.files) j WHERE ${row}.deletedAt IS NULL AND json_type(j.value,'$.id')='text'
      UNION SELECT json_extract(j.value,'$.thumbId'), ${row}.id, ${row}.roomId FROM json_each(${row}.files) j WHERE ${row}.deletedAt IS NULL AND json_type(j.value,'$.thumbId')='text'`;
    sql.exec(`INSERT OR IGNORE INTO chatFile SELECT json_extract(j.value,'$.id'), m.id,m.roomId FROM message m,json_each(m.files) j WHERE m.deletedAt IS NULL AND json_type(j.value,'$.id')='text'`);
    sql.exec(`INSERT OR IGNORE INTO chatFile SELECT json_extract(j.value,'$.thumbId'), m.id,m.roomId FROM message m,json_each(m.files) j WHERE m.deletedAt IS NULL AND json_type(j.value,'$.thumbId')='text'`);
    sql.exec(`CREATE TRIGGER chatFile_insert AFTER INSERT ON message BEGIN DELETE FROM chatFile WHERE messageId=NEW.id; INSERT OR IGNORE INTO chatFile ${refs("NEW")}; END`);
    sql.exec(`CREATE TRIGGER chatFile_update AFTER UPDATE OF files,deletedAt,roomId ON message BEGIN DELETE FROM chatFile WHERE messageId=NEW.id; INSERT OR IGNORE INTO chatFile ${refs("NEW")}; END`);
    sql.exec(`CREATE TRIGGER chatFile_delete AFTER DELETE ON message BEGIN DELETE FROM chatFile WHERE messageId=OLD.id; END`);
  },
];

/** Takes out what others keep to themselves: who chose what where nobody should know, and how loud somebody wants a room. */
export function hide(m: ModelName, v: any, userId: string): any {
  if (m === "seat" && v.userId !== userId) return { ...v, level: "all", star: false };
  if (m !== "message" || !v.poll?.anon) return v;
  const seen = new Map<string, string>(), alias = (u: string) => { if (u === userId) return u; if (!seen.has(u)) seen.set(u, "someone-" + String(seen.size + 1).padStart(3, "0")); return seen.get(u)!; };
  return { ...v, poll: { ...v.poll, votes: Object.fromEntries(Object.entries(v.poll.votes as Record<string, string[]>).map(([k, l]) => [k, l.map(alias)])) } };
}

const enc = (k: string, v: any) => (v === undefined || v === null ? null : k[0] === "j" ? JSON.stringify(v) : k[0] === "b" ? (v ? 1 : 0) : v);

/** `all` tells also those who can't see it, so it goes away for them. */
export interface Touched { m: ModelName; id: string; owner: string | null; all?: boolean }

export class Db {
  sql: SqlStorage;
  usage = { read: 0, written: 0, requests: 0 };
  private changed = new Map<string, Touched>();
  /** Who is in the rooms that are not for everyone. */
  private closed: Map<string, string[]> | null = null;

  constructor(private storage: DurableObjectStorage) {
    this.sql = storage.sql;
  }
  /** False for an object that nobody has made a group of yet. Asking leaves no trace in it. */
  exists(): boolean { return this.sql.exec(`SELECT 1 FROM sqlite_master WHERE name='schema'`).toArray().length > 0; }
  migrate() {
    this.sql.exec(`CREATE TABLE IF NOT EXISTS schema (version INTEGER NOT NULL)`);
    const v = (this.sql.exec(`SELECT version FROM schema`).toArray()[0]?.version as number) ?? 0;
    if (v > MIGRATIONS.length) throw new Error("The database is newer than this version of the app. Deploy the newer version again.");
    if (v === MIGRATIONS.length) return;
    this.storage.transactionSync(() => {
      for (let i = v; i < MIGRATIONS.length; i++) MIGRATIONS[i](this.sql);
      this.sql.exec(`DELETE FROM schema`);
      this.sql.exec(`INSERT INTO schema VALUES (?)`, MIGRATIONS.length);
    });
  }
  all<T = Record<string, any>>(q: string, ...a: any[]): T[] {
    const c = this.sql.exec(q, ...a);
    const rows = c.toArray() as T[];
    this.usage.read += c.rowsRead;
    this.usage.written += c.rowsWritten;
    return rows;
  }
  one<T = Record<string, any>>(q: string, ...a: any[]): T | undefined { return this.all<T>(q, ...a)[0]; }
  run(q: string, ...a: any[]) { this.all(q, ...a); }

  private dec<M extends ModelName>(m: M, r: any): Models[M] {
    const t = TABLES[m] as Record<string, string>;
    for (const c in t) {
      const k = t[c][0];
      if (k === "j") r[c] = r[c] === null ? null : JSON.parse(r[c]);
      else if (k === "b") r[c] = r[c] === 1;
    }
    return r;
  }
  get<M extends ModelName>(m: M, id: string | null | undefined): Models[M] | null {
    if (!id) return null;
    const r = this.one(`SELECT * FROM "${m}" WHERE id = ?`, id);
    return r ? this.dec(m, r) : null;
  }
  list<M extends ModelName>(m: M, where = "", ...a: any[]): Models[M][] {
    return this.all(`SELECT * FROM "${m}" ${where}`, ...a).map((r) => this.dec(m, r));
  }
  put<M extends ModelName>(m: M, v: Models[M], track = true): Models[M] {
    const t = TABLES[m] as Record<string, string>, cs = Object.keys(t);
    this.run(
      `INSERT OR REPLACE INTO "${m}" (id, ${cs.map((c) => `"${c}"`).join(",")}) VALUES (?${",?".repeat(cs.length)})`,
      v.id, ...cs.map((c) => enc(t[c], (v as any)[c])),
    );
    if (track) this.touch(m, v);
    return v;
  }
  patch<M extends ModelName>(m: M, cur: Models[M], p: Partial<Models[M]>): Models[M] {
    const t = TABLES[m] as Record<string, string>;
    const cs = Object.keys(p).filter((c) => t[c] && JSON.stringify((p as any)[c]) !== JSON.stringify((cur as any)[c]));
    if (cs.length) {
      this.run(`UPDATE "${m}" SET ${cs.map((c) => `"${c}"=?`).join(",")} WHERE id=?`, ...cs.map((c) => enc(t[c], (p as any)[c])), cur.id);
      Object.assign(cur as any, Object.fromEntries(cs.map((c) => [c, (p as any)[c]])));
      this.touch(m, cur);
    }
    return cur;
  }
  del<M extends ModelName>(m: M, v: Models[M]) {
    this.run(`DELETE FROM "${m}" WHERE id=?`, v.id);
    this.touch(m, v);
  }
  /** Private rows carry their owner, so nobody else ever receives them. */
  private touch(m: ModelName, v: any) {
    const owner = m === "favorite" || m === "notification" ? v.userId : m === "view" && !v.shared ? v.ownerId : null;
    const k = m + ":" + v.id;
    const prev = this.changed.get(k);
    if (m === "room") this.closed = null;
    this.changed.set(k, { m, id: v.id, owner: prev && prev.owner !== owner ? null : owner, all: prev?.all });
  }
  /** A view that stops being shared must vanish for the others, so its change is announced to everyone. */
  announce(m: ModelName, id: string) { this.changed.set(m + ":" + id, { m, id, owner: null, all: true }); }

  meta(k: string): string | null { return this.one<{ v: string }>(`SELECT v FROM meta WHERE k=?`, k)?.v ?? null; }
  setMeta(k: string, v: string | null) {
    if (v === null) this.run(`DELETE FROM meta WHERE k=?`, k);
    else this.run(`INSERT OR REPLACE INTO meta VALUES (?,?)`, k, v);
  }
  seq(): number { return this.one<{ s: number | null }>(`SELECT MAX(seq) s FROM sync`)?.s ?? 0; }

  /** Runs f in one transaction and returns what changed. Any throw rolls everything back. */
  tx<T>(f: () => T): { result: T; changes: Touched[]; seq: number } {
    if (this.changed.size) this.changed.clear();
    try {
      return this.storage.transactionSync(() => {
        const result = f();
        const changes = [...this.changed.values()];
        const at = Date.now();
        for (const c of changes) this.run(`INSERT INTO sync (m,id,owner,at) VALUES (?,?,?,?)`, c.m, c.id, c.owner, at);
        return { result, changes, seq: changes.length ? this.seq() : 0 };
      });
    } finally {
      this.changed.clear();
      // What was thrown back may have been about a room.
      this.closed = null;
    }
  }
  visible(m: ModelName, v: any, userId: string): boolean {
    if (m === "favorite" || m === "notification") return v.userId === userId;
    if (m === "view") return v.shared || v.ownerId === userId;
    if (m === "room") return !v.memberIds || v.memberIds.includes(userId);
    if (m === "message" || m === "seat") return this.inRoom(v.roomId, userId);
    if (m === "file") return this.fileVisible(v, userId);
    return true;
  }
  /** The actual messages that still reference a file, including forwarded files and thumbnails. */
  fileRooms(id: string): string[] {
    return this.all<{ roomId: string }>(`SELECT DISTINCT roomId FROM chatFile WHERE fileId=?`, id).map((r) => r.roomId);
  }
  /** Attachment visibility is never inferred from a shared-files marker or an unclaimed draft. */
  fileVisible(f: Models["file"], userId: string, agent = false, bytes = false): boolean {
    const parent = f.issueId && f.issueId !== "shared-files" ? this.get("issue", f.issueId) ?? this.get("page", f.issueId) : null;
    if (parent && (!(agent || bytes) || !parent.trashedAt)) return true;
    if (f.issueId) return this.fileRooms(f.id).some((id) => {
      const room = this.get("room", id);
      return !!room && (!agent || room.kind !== "dm") && this.visible("room", room, userId);
    });
    if (!agent && f.createdBy === userId) return true;
    if (f.kind === "avatar") return !!this.one(`SELECT 1 FROM user WHERE avatarId=? AND active=1 LIMIT 1`, f.id);
    if (f.kind === "emoji") return !!this.one(`SELECT 1 FROM emoji WHERE fileId=? LIMIT 1`, f.id);
    return false;
  }
  /** False only for a room that is closed to this person. */
  inRoom(id: string, userId: string): boolean {
    this.closed ??= new Map(this.all<{ id: string; memberIds: string }>(`SELECT id, memberIds FROM room WHERE memberIds IS NOT NULL`).map((r) => [r.id, JSON.parse(r.memberIds)]));
    return this.closed.get(id)?.includes(userId) ?? true;
  }
  /** What changed, as this person may know it. Of what happens behind a closed door, they hear nothing. */
  news(changes: Touched[], userId: string): Change[] {
    return changes.filter((c) => !c.owner || c.owner === userId).flatMap((c) => { const x = this.load(c.m, c.id, userId); return x.v === null && !c.all && this.behind(c.m, c.id) ? [] : [x]; });
  }
  private behind(m: ModelName, id: string) { return (m === "room" || m === "message" || m === "seat" || m === "file") && !!this.one(`SELECT 1 FROM "${m}" WHERE id=?`, id); }
  /** Everything after `since` that this person may see; null when the log no longer reaches back that far. */
  since(since: number, userId: string): Delta | null {
    const seq = this.seq();
    if (since === seq) return { seq, changes: [] };
    const min = Number(this.meta("syncFloor") ?? 0);
    if (since < min || since > seq) return null;
    const rows = this.all<{ m: ModelName; id: string }>(
      `SELECT m, id FROM sync WHERE seq > ? AND (owner IS NULL OR owner = ?) GROUP BY m, id LIMIT 3001`, since, userId);
    if (rows.length > 3000) return null;
    return { seq, changes: rows.map((r) => this.load(r.m, r.id, userId)).filter((x) => x.v !== null || x.m === "room" || !this.behind(x.m, x.id)) };
  }
  load(m: ModelName, id: string, userId: string): Change {
    const v = this.get(m, id);
    return { m, id, v: v && this.visible(m, v, userId) ? (hide(m, v, userId) as any) : null };
  }
}
