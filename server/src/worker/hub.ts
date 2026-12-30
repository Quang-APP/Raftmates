import { DurableObject } from "cloudflare:workers";
import type { FileMeta, ModelName, Role, User } from "../shared/model";
import { BASE_MODELS, CALL_MOST, CHUNK, DROP_MAX, ID_RE, MAX_EMOJI, MAX_FILE, MIN_PASSWORD, PALETTE, RANK, STORAGE_CAP, fold, mix, newId } from "../shared/model";
import { docText } from "../shared/doc";
import { Db, type Touched, hide } from "./db";
import { measure, sniff } from "./files";
import { fail, type Env } from "./index";
import { Err, bearer, hmacHex, json, randomToken, readJson, sameSecret, sha } from "./util";
import { itemsOf, wordsOf } from "./board";
import { enter, indexChat, logged, pageOf, words as chatWords } from "./chat";
import { type Ctx, type Event, daily, indexPages, runOps, seed, setSearch } from "./ops";
import { bare, brought, cap, follow, publicUrl, unfurl, type Preview } from "./unfurl";
import { github } from "./github";
import { discordText, validDiscord } from "./discord";
import { type Agent, Pace, act, mcp } from "./mcp";
import { SNAPSHOT_MODELS, readSnapshot } from "./snapshot";
import * as spaces from "./spaces";
import { MAIN, type From, type Glance, type Let, type Persona } from "./spaces";

const HOUR = 3_600_000, DAY = 86_400_000, SESSION_DAYS = 60, NEVER = 253_402_300_799_000;
const HANDLE = /^[a-z0-9][a-z0-9._-]{1,23}$/;
const COMMON = new Set(["password12", "password123", "1234567890", "12345678910", "qwertyuiop", "qwerty12345", "matkhau123", "matkhau1234", "0123456789", "0987654321", "iloveyou123", "abcdefghij", "1111111111", "0000000000", "passwordpassword"]);
/** What one member may have handed on: the size of a bundle, how many in a second, and bytes in a second. */
const PASS_SIZE = 300_000, PASS_PACE = 40, PASS_SPEED = 600_000;
interface Sock { u: string; s: string; issue: string | null; edit: boolean; call?: Seated | null }
/** Somebody's place in a call. All who sit in it know when it began, who began it and who was there and left, so nothing has to be written down. */
interface Seated { room: string; leg: string; f: string; at: number; by: string; past: string[]; since: number }
interface Me { user: User; sid: string }
interface Used { read: number; written: number; requests: number; passed: number }
/** Another object of this class, asked from afar. */
type Later<T> = T extends (...a: infer A) => infer R ? (...a: A) => Promise<Awaited<R>> : never;
export type Far = { [K in "tally" | "enroll" | "strike" | "glance" | "begin" | "arrive" | "welcome" | "left" | "act" | "usageHere" | "usageAll" | "keyUsed"]: Later<Hub[K]> };

/**
 * A whole group lives in one such object: accounts, issues, live connections. Because one thread handles every
 * change in order, two people can never overwrite each other half-way, and everyone sees changes at once.
 * There is one for the first group and one for each space, see spaces.ts.
 */
export class Hub extends DurableObject<Env> {
  db: Db;
  private flushed = Date.now();
  private pace = new Pace();
  /** How long a broken line may take to come back before its call counts as over. */
  callWait = 20_000;
  /**
   * How many bundles of calls may pass here in a day. Cloudflare's free plan stops everything for the day after 100,000 requests. It says that
   * twenty messages count as one, but not clearly whether for the free plan too, so this takes them as whole ones and leaves the rest to the app.
   */
  passMost = 60_000;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.db = new Db(ctx.storage);
    // An object nobody made a group of stays empty, so that made-up addresses cost no storage.
    if (this.db.exists()) this.db.migrate();
    // Answered by Cloudflare itself, without waking the object.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  async fetch(req: Request): Promise<Response> {
    if (!this.made) {
      if (spaces.split(new URL(req.url).pathname)[0] !== MAIN || spaces.spaceOfKey(bearer(req)) !== MAIN) return json({ error: "gone", message: "This space is no longer there" }, 404);
      this.db.migrate();
    }
    if (this.closing) return json({ error: "gone", message: "This space is no longer there" }, 404);
    this.db.usage.requests++;
    try {
      const r = await this.route(req, new URL(req.url));
      this.flushUsage();
      return r;
    } catch (e) { return fail(e); }
  }

  private async route(req: Request, url: URL): Promise<Response> {
    if (url.pathname === "/mcp") return this.agent(req);
    const { db } = this, p = spaces.split(url.pathname)[1].slice(5), k = `${req.method} ${p}`;
    if (k === "POST hooks/github") return github(this, req);
    // ---- without signing in ---------------------------------------------------------------------------
    switch (k) {
      case "GET state": {
        const me = await this.who(req);
        return json({ setup: !!db.meta("ready"), me: me?.user.id ?? null, build: this.env.BUILD ?? "dev" });
      }
      case "POST setup": return this.setup(req);
      case "POST login": return this.login(req);
      case "POST recover": return this.recover(req);
      case "POST token/check": {
        const { token, kind } = await readJson(req);
        await this.limit(req, "token", 30);
        const t = await this.token(token, kind);
        if (kind === "reset") return json({ handle: db.get("user", t.data)?.handle });
        const by = db.get("user", t.createdBy);
        return json({ workspace: db.get("workspace", "ws")!.name, by: by?.name ?? "", role: JSON.parse(t.data).role });
      }
      case "POST join": return this.join(req);
      case "POST reset": return this.reset(req);
    }
    // ---- everything below needs a session ---------------------------------------------------------------
    const me = await this.who(req);
    if (!me) throw new Err(401, "signed_out", "Please sign in");
    const { user } = me, admin = RANK[user.role] >= RANK.admin, member = RANK[user.role] >= RANK.member;
    const only = (ok: boolean) => { if (!ok) throw new Err(403, "forbidden", "You don't have permission to do that"); };
    const m = p.match(/^([a-z]+)\/([0-9A-Za-z_-]{14,1400})(?:\/([a-z]+))?$/), kk = m ? `${req.method} ${m[1]}/:id${m[3] ? "/" + m[3] : ""}` : k;

    switch (kk) {
      case "GET ws": return this.openSocket(req, me);
      case "GET bootstrap": return this.bootstrap(url, user);
      case "POST m": return this.mutate(req, me);
      case "GET issue/:id": {
        const i = db.get("issue", m![2]);
        if (!i) throw new Err(404, "gone");
        const ch = (["comment", "file", "link"] as const).flatMap((x) => db.list(x as ModelName, `WHERE issueId=?`, i.id).map((v) => ({ m: x, id: v.id, v })));
        const act = db.list("activity", `WHERE issueId=? ORDER BY at DESC LIMIT 300`, i.id).map((v) => ({ m: "activity", id: v.id, v }));
        const d = db.get("description", i.id) ?? { id: i.id, doc: null, version: 0, userId: null, at: 0 };
        return json({ seq: db.seq(), changes: [...ch, ...act, { m: "description", id: i.id, v: d }] });
      }
      case "GET page/:id": {
        if (!db.get("page", m![2])) throw new Err(404, "gone");
        const d = db.get("description", m![2]) ?? { id: m![2], doc: null, version: 0, userId: null, at: 0 };
        return json({ seq: db.seq(), changes: [...db.list("file", `WHERE issueId=?`, m![2]).map((v) => ({ m: "file", id: v.id, v })), { m: "description", id: m![2], v: d }, ...db.list("tile", `WHERE pageId=?`, m![2]).map((v) => ({ m: "tile", id: v.id, v }))] });
      }
      case "GET history/:id":
        return json(db.all(`SELECT version,doc,userId,at FROM descHistory WHERE issueId=? ORDER BY version DESC`, m![2]).map((r) => ({ ...r, doc: r.doc && JSON.parse(r.doc) })));
      case "GET room/:id": {
        const r = db.get("room", m![2]);
        if (!r || !db.visible("room", r, user.id)) throw new Err(404, "gone");
        const { messages, ...ends } = pageOf(db, r, url.searchParams);
        return json({ seq: db.seq(), ...ends, changes: messages.map((v) => ({ m: "message", id: v.id, v: hide("message", v, user.id) })) });
      }
      case "GET room/:id/files": {
        if (!db.get("room", m![2]) || !db.inRoom(m![2], user.id)) throw new Err(404, "gone");
        return json(db.list("message", `WHERE roomId=? AND files<>'[]' ORDER BY n DESC LIMIT 200`, m![2]).map((v) => ({ id: v.id, n: v.n, u: v.userId, at: v.createdAt, files: v.files })));
      }
      case "GET search": {
        const p2 = url.searchParams, q = p2.get("q") ?? "", room = p2.get("room");
        return json(room ? this.talk(q, user.id, room) : [...this.search(q, p2.has("pages")), ...(p2.has("chat") ? this.talk(q, user.id).slice(0, 12) : [])]);
      }
      case "POST logout":
        db.run(`DELETE FROM session WHERE id=?`, me.sid);
        this.kick((s) => s.s === me.sid);
        await spaces.followed(this, user.id, { sid: me.sid });
        return json({ ok: true });

      // spaces
      case "GET spaces": return spaces.list(this, user);
      case "POST spaces": return spaces.create(this, req, user, me.sid);
      case "POST spaces/open": return spaces.open(this, req, user, me.sid);
      case "POST spaces/join": return spaces.join(this, req, user, me.sid);
      case "POST leave": return spaces.leave(this, user);
      case "POST close": return spaces.close(this, req, user);

      // account
      case "GET account": return json({
        sessions: db.all(`SELECT id,createdAt,seenAt,ua FROM session WHERE userId=? ORDER BY seenAt DESC`, user.id).map((s) => ({ ...s, id: s.id.slice(0, 16), current: s.id === me.sid })),
      });
      case "DELETE session/:id": {
        const s = db.all<{ id: string }>(`SELECT id FROM session WHERE userId=?`, user.id).find((x) => x.id.slice(0, 16) === m![2]);
        if (s) { db.run(`DELETE FROM session WHERE id=?`, s.id); this.kick((x) => x.s === s.id); await spaces.followed(this, user.id, { sid: s.id }); }
        return json({ ok: true });
      }
      case "POST password": {
        const { current, next } = await readJson(req);
        await this.limit(req, "pw:" + user.id, 10);
        if (!(await this.checkPassword(user.id, String(current ?? "")))) throw new Err(400, "wrong_password", "The current password is not right");
        await this.setPassword(user, next, me.sid);
        return json({ ok: true });
      }

      // keys for AI agents
      case "GET agents": return json(this.keys(user.id));
      case "POST agents": {
        const { name, read } = await readJson(req), n = String(name ?? "").replace(/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/g, "").trim();
        if (!n || n.length > 40) throw new Err(400, "bad_name", "Give the key a name of up to 40 characters");
        if (this.keys(user.id).length >= 20) throw new Err(409, "too_many", "You have 20 keys already. Remove one first");
        const t = spaces.keyFor(this.space, randomToken(24)), id = newId();
        db.run(`INSERT INTO token VALUES (?,?,'agent',?,?,?,?,NULL)`, await sha(t), id, JSON.stringify({ name: n, read: read === true }), user.id, Date.now(), NEVER);
        return json({ id, token: t });
      }
      case "DELETE agents/:id": db.run(`DELETE FROM token WHERE kind='agent' AND id=? AND createdBy=?`, m![2], user.id); return json({ ok: true });

      // people
      case "GET invites": only(admin);
        return json(db.all(`SELECT id,data,createdBy,createdAt,expiresAt FROM token WHERE kind='invite' AND expiresAt>? ORDER BY createdAt DESC`, Date.now()).map((t) => ({ ...t, ...JSON.parse(t.data), data: undefined })).filter((t: any) => t.uses > 0));
      case "POST invites": {
        only(admin);
        const { role = "member", uses = 1, days = 7 } = await readJson(req);
        if (!["admin", "member", "viewer"].includes(role) || !(uses >= 1 && uses <= 20) || !(days >= 1 && days <= 30)) throw new Err(400, "invalid");
        if (role === "admin") only(user.role === "owner");
        return json({ token: await this.issueToken("invite", JSON.stringify({ role, uses: Math.floor(uses) }), user.id, days * DAY) });
      }
      case "DELETE invites/:id": only(admin); db.run(`DELETE FROM token WHERE kind='invite' AND id=?`, m![2]); return json({ ok: true });
      case "POST resets": {
        only(admin);
        const u = db.get("user", (await readJson(req)).userId);
        if (!u?.active) throw new Err(404, "gone");
        // An admin must not be able to take over someone above them.
        if (u.id !== user.id && RANK[u.role] >= RANK[user.role] && user.role !== "owner") throw new Err(403, "forbidden", "Only an owner can do that");
        db.run(`DELETE FROM token WHERE kind='reset' AND data=?`, u.id);
        return json({ token: await this.issueToken("reset", u.id, user.id, DAY) });
      }

      // files
      case "POST files": only(member || true); return this.fileInit(req, me, url);
      case "POST files/:id/done": return this.fileDone(m![2], user);
      case "GET files/:id/parts": {
        const f = db.get("file", m![2]);
        if (!f || f.createdBy !== user.id) throw new Err(404, "gone");
        const store = this.store(f.id);
        if (url.searchParams.has("hashes")) return json({ ready: f.ready, hashes: await store.checksums() });
        return json({ ready: f.ready, parts: f.ready ? [] : await store.sizes() });
      }
      case "GET storage": return json(await this.storageInfo(admin ? user.id : null));
      case "POST storage/purge": only(admin); return json(await this.purgeFiles(true));

      // links
      case "GET preview": {
        const u = url.searchParams.get("u") ?? "";
        const v = await this.preview(u, url.host, user.id, url.searchParams.has("fresh"));
        return json(v ?? { title: "" }, 200, { "cache-control": "private, no-store" });
      }
      // The app asked where the site had turned this server away. Only a card that is still open for it takes the answer.
      case "POST preview": {
        const b = await readJson(req, 256 * 1024), u = typeof b?.u === "string" ? b.u : "", old = this.card(u);
        if (!old?.ask || old.title) return json(old ?? { title: "" });
        const p = brought(u, b.j);
        if (p) db.run(`INSERT OR REPLACE INTO card VALUES (?,?,?)`, u, JSON.stringify(p), Date.now());
        return json(this.card(u));
      }
      case "GET preview/image": {
        const v = this.card(url.searchParams.get("u") ?? ""), from = url.searchParams.has("icon") ? v?.icon : v?.image;
        if (!from) throw new Err(404, "gone");
        const img = await follow(from, "image/webp,image/png,image/jpeg,image/*;q=0.5", this.net, url.host).catch(() => null);
        const type = (img?.headers.get("content-type") ?? "").split(";")[0].trim();
        if (!img?.body || !/^image\/(png|jpeg|gif|webp|avif|x-icon|vnd\.microsoft\.icon)$/.test(type) || Number(img.headers.get("content-length") ?? 0) > 5e6) { await img?.body?.cancel(); throw new Err(404, "gone"); }
        return new Response(img.body.pipeThrough(cap(5e6, true)), { headers: { "content-type": type, "x-content-type-options": "nosniff", "content-security-policy": "default-src 'none'; sandbox", "cache-control": "private, max-age=2592000, immutable" } });
      }

      // integrations
      case "GET integrations": only(admin); return json({ discord: db.meta("discord"), github: db.meta("github") });
      case "POST integrations": {
        only(admin);
        const b = await readJson(req);
        if ("discord" in b) {
          if (b.discord && !validDiscord(b.discord)) throw new Err(400, "invalid", "That is not a Discord webhook address");
          db.setMeta("discord", b.discord || null);
        }
        if ("github" in b) db.setMeta("github", b.github ? randomToken(24) : null);
        return json({ discord: db.meta("discord"), github: db.meta("github") });
      }
      case "POST integrations/discord/test": case "POST integrations/test": {
        only(admin);
        const u = db.meta("discord");
        if (!u) throw new Err(400, "invalid");
        const ok = await this.sendDiscord(u, `✅ ${db.get("workspace", "ws")!.name}`);
        return json({ ok });
      }

      // backups
      case "GET export": only(member); return new Response(JSON.stringify(this.snapshot(admin ? null : user.id, user.id)), { headers: { "content-type": "application/json", "cache-control": "no-store" } });
      case "GET backups": only(admin); return json(db.all(`SELECT * FROM backup ORDER BY at DESC`));
      case "POST backups": only(admin); return json(await this.backup("manual"));
      case "POST backups/:id/restore": {
        only(user.role === "owner");
        if (!db.one(`SELECT id FROM backup WHERE id=?`, m![2])) throw new Err(404, "gone");
        return this.restore(await this.readBackup(m![2]));
      }
      case "POST restore": only(user.role === "owner"); return this.restore(await readJson(req, 90_000_000));
    }
    throw new Err(404, "not_found");
  }

  // ==== AI agents ============================================================================================
  private keys(userId: string) {
    return this.db.all(`SELECT id,data,createdAt,usedAt FROM token WHERE kind='agent' AND createdBy=? ORDER BY createdAt DESC`, userId).map((t) => { const d = JSON.parse(t.data); return { id: t.id, name: d.name, read: d.read, createdAt: t.createdAt, usedAt: t.usedAt }; });
  }
  /** A key opens this one door and nothing else: it is no session, so the rest of the server doesn't know it. */
  private async agent(req: Request): Promise<Response> {
    const { db } = this, key = bearer(req), now = Date.now(), today = Math.floor(now / DAY);
    const t = /^rms?_/.test(key ?? "") ? db.one(`SELECT id,data,createdBy,usedAt FROM token WHERE hash=? AND kind='agent'`, await sha(key!)) : undefined, user = t && db.get("user", t.createdBy);
    if (!t || !user?.active) {
      if (key) await this.limit(req, "agent", 60);
      return json({ error: "signed_out", message: "Send a key made in Raftmates, under Settings > AI agent, as Authorization: Bearer rm_…" }, 401, { "www-authenticate": "Bearer" });
    }
    const slow = this.pace.call(t.id);
    if (slow) return slow;
    if (now - (t.usedAt ?? 0) > 600_000) db.run(`UPDATE token SET usedAt=? WHERE id=?`, now, t.id);
    const d = JSON.parse(t.data), a: Agent = { id: t.id, name: d.name, read: !!d.read, user };
    return mcp(this, req, a, () => {
      const x = JSON.parse(db.one<{ data: string }>(`SELECT data FROM token WHERE id=?`, t.id)?.data ?? "{}"), n = x.day === today ? x.n : 0;
      this.pace.write(t.id, n);
      db.run(`UPDATE token SET data=? WHERE id=?`, JSON.stringify({ ...x, day: today, n: n + 1 }), t.id);
    });
  }

  // ==== sessions and accounts ================================================================================
  async who(req: Request): Promise<Me | null> { return this.session(bearer(req)); }
  private async session(token: string | null): Promise<Me | null> {
    if (!this.made || this.closing || !token || token.length > 100) return null;
    const { db } = this, sid = await sha(token), s = db.one(`SELECT userId, seenAt FROM session WHERE id=?`, sid), now = Date.now();
    if (!s) return null;
    if (now - s.seenAt > SESSION_DAYS * DAY) { db.run(`DELETE FROM session WHERE id=?`, sid); return null; }
    const user = db.get("user", s.userId);
    if (!user?.active) return null;
    if (now - s.seenAt > 6 * 3600_000) db.run(`UPDATE session SET seenAt=? WHERE id=?`, now, sid);
    return { user, sid };
  }
  private async signIn(req: Request, userId: string): Promise<Response> { return json({ ok: true, me: userId, token: (await this.openSession(userId, req.headers.get("user-agent") ?? "")).token }); }
  async openSession(userId: string, ua: string): Promise<{ token: string; sid: string }> {
    const t = randomToken(), sid = await sha(t), now = Date.now(), { db } = this;
    db.run(`INSERT INTO session VALUES (?,?,?,?,?)`, sid, userId, now, now, ua.slice(0, 300));
    db.run(`DELETE FROM session WHERE userId=? AND id NOT IN (SELECT id FROM session WHERE userId=? ORDER BY seenAt DESC LIMIT 20)`, userId, userId);
    return { token: t, sid };
  }
  private vault() { return this.env.VAULT.getByName("vault"); }
  async checkPassword(userId: string | null, pw: string): Promise<boolean> {
    const c = userId ? this.db.one(`SELECT salt,hash FROM cred WHERE userId=?`, userId) : undefined;
    // An unknown name takes as long as a known one, so names can't be guessed from the timing.
    const ok = await this.vault().verify(pw.slice(0, 200), c?.salt ?? "AAAAAAAAAAAAAAAAAAAAAA", c?.hash ?? "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    return !!c && ok;
  }
  private goodPassword(pw: unknown, handle: string): string {
    if (typeof pw !== "string" || pw.length < MIN_PASSWORD) throw new Err(400, "weak_password", `Use at least ${MIN_PASSWORD} characters`);
    if (pw.length > 200) throw new Err(400, "weak_password", "Use at most 200 characters");
    const l = pw.toLowerCase();
    if (COMMON.has(l) || new Set(l).size < 4 || l.includes(handle) && l.length < handle.length + 6) throw new Err(400, "weak_password", "This password is too easy to guess");
    return pw;
  }
  /** `given`: somebody else opened the way to this new password, so it opens nothing outside this group. */
  private async setPassword(user: User, pw: unknown, keep: string | null, given = false) {
    const h = await this.vault().hash(this.goodPassword(pw, user.handle)), { db } = this;
    db.run(`INSERT OR REPLACE INTO cred VALUES (?,?,?,?)`, user.id, h.salt, h.hash, Date.now());
    db.run(`DELETE FROM session WHERE userId=? AND id<>?`, user.id, keep ?? "");
    this.kick((s) => s.u === user.id && s.s !== keep);
    await spaces.followed(this, user.id, { cred: true, lock: given, keep });
  }
  private ip(req: Request) { return req.headers.get("cf-connecting-ip") ?? "local"; }
  /** At most `max` tries per address in 15 minutes. */
  private async limit(req: Request, what: string, max: number) { this.hit(`${what}|${this.ip(req)}`, max); }
  hit(key: string, max: number) {
    const now = Date.now(), { db } = this;
    const n = db.one<{ n: number }>(`SELECT COUNT(*) n FROM attempt WHERE k=? AND at>?`, key, now - 900_000)!.n;
    if (n >= max) throw new Err(429, "slow_down", "Too many tries. Wait 15 minutes and try again.");
    db.run(`INSERT INTO attempt VALUES (?,?)`, key, now);
  }
  private newUser(a: any, role: Role): User {
    const { db } = this, handle = String(a.handle ?? "").trim().toLowerCase(), name = String(a.name ?? "").trim();
    if (!HANDLE.test(handle)) throw new Err(400, "bad_handle", "Use 2 to 24 letters, digits, dots or dashes for the username");
    if (!name || name.length > 60) throw new Err(400, "bad_name", "Enter a name of up to 60 characters");
    if (db.one(`SELECT id FROM user WHERE handle=?`, handle)) throw new Err(409, "handle_taken", "Someone already uses this username");
    const n = db.one<{ n: number }>(`SELECT COUNT(*) n FROM user`)!.n;
    return { id: newId(), handle, name, role, color: PALETTE[(n * 5) % PALETTE.length], avatarId: null, active: true, createdAt: Date.now() };
  }
  private async setup(req: Request): Promise<Response> {
    const { db } = this, a = await readJson(req);
    if (db.meta("ready")) throw new Err(409, "ready", "This app is already set up");
    await this.limit(req, "setup", 20);
    if (!(await this.rightKey(a.key))) throw new Err(403, "bad_key", "This setup link is not right");
    const user = this.newUser(a, "owner"), key = String(a.issueKey ?? "").toUpperCase(), wsName = String(a.workspace ?? "").trim();
    if (!wsName || wsName.length > 60) throw new Err(400, "bad_name", "Enter a name for the group");
    if (!/^[A-Z][A-Z0-9]{0,5}$/.test(key)) throw new Err(400, "bad_key_prefix", "The issue code is 1 to 6 letters or digits");
    const h = await this.vault().hash(this.goodPassword(a.password, user.handle));
    let tz = "Asia/Ho_Chi_Minh";
    try { new Intl.DateTimeFormat("en", { timeZone: a.tz }); tz = String(a.tz || tz).slice(0, 60); } catch { /* keep the default */ }
    if (db.meta("ready")) throw new Err(409, "ready", "This app is already set up");
    db.tx(() => {
      db.put("workspace", { id: "ws", name: wsName, key, tz, cycleWeeks: 2, cycleAuto: false, createdAt: Date.now() });
      db.put("user", user);
      db.run(`INSERT INTO cred VALUES (?,?,?,?)`, user.id, h.salt, h.hash, Date.now());
      seed(db, a.lang !== "en");
      db.setMeta("ready", "1");
    });
    await this.burnKey();
    await this.schedule();
    return this.signIn(req, user.id);
  }
  /** A setup link works once, so an old one in a chat log is worthless. */
  private async burnKey() { await this.keyUsed(true); }
  /** One key for the whole server, so the first group remembers for all whether it was used. */
  async keyUsed(burn: boolean): Promise<boolean> {
    if (this.space !== MAIN) return this.main().keyUsed(burn);
    if (burn) this.db.setMeta("usedKey", this.env.SETUP_HASH!);
    return this.env.SETUP_HASH === this.db.meta("usedKey");
  }
  /** Only the fingerprint of the key was deployed, so compare fingerprints. */
  private async rightKey(k: unknown) { return !!this.env.SETUP_HASH && sameSecret(await sha(String(k ?? "")), this.env.SETUP_HASH); }
  private async recover(req: Request): Promise<Response> {
    const { db } = this, a = await readJson(req);
    await this.limit(req, "recover", 10);
    if (!db.meta("ready")) throw new Err(400, "not_ready");
    if (!(await this.rightKey(a.key)) || (await this.keyUsed(false))) throw new Err(403, "bad_key", "This link is not right or was already used");
    const owners = db.list("user", `WHERE role='owner' AND active=1`);
    if (a.password === undefined) return json({ owners: owners.map((o) => ({ handle: o.handle, name: o.name })) });
    const u = owners.find((o) => o.handle === a.handle);
    if (!u) throw new Err(404, "gone");
    await this.setPassword(u, a.password, null);
    await this.burnKey();
    return this.signIn(req, u.id);
  }
  private async login(req: Request): Promise<Response> {
    const a = await readJson(req), { db } = this, handle = String(a.handle ?? "").trim().toLowerCase().replace(/^@/, "").slice(0, 40);
    await this.limit(req, "login", 30);
    if (!db.meta("ready")) throw new Err(409, "not_ready", "This group has not been set up yet");
    this.hit(`h:${handle}|${this.ip(req)}`, 10);
    this.hit(`h:${handle}`, 100);
    const u = db.list("user", `WHERE handle=? AND active=1`, handle)[0];
    if (!(await this.checkPassword(u?.id ?? null, String(a.password ?? "")))) throw new Err(401, "wrong_login", "Wrong username or password");
    db.run(`DELETE FROM attempt WHERE k IN (?,?)`, `h:${handle}|${this.ip(req)}`, `h:${handle}`);
    return this.signIn(req, u.id);
  }
  private async issueToken(kind: string, data: string, by: string, ttl: number): Promise<string> {
    const t = randomToken(24), now = Date.now();
    this.db.run(`INSERT INTO token VALUES (?,?,?,?,?,?,?,NULL)`, await sha(t), newId(), kind, data, by, now, now + ttl);
    return t;
  }
  async token(t: unknown, kind: string): Promise<Record<string, any>> {
    const r = typeof t === "string" ? this.db.one(`SELECT * FROM token WHERE hash=? AND kind=? AND expiresAt>?`, await sha(t), String(kind), Date.now()) : undefined;
    if (!r || !["invite", "reset"].includes(kind) || (kind === "invite" && JSON.parse(r.data).uses < 1)) throw new Err(404, "bad_link", "This link has expired or was already used");
    return r;
  }
  private async join(req: Request): Promise<Response> {
    const a = await readJson(req), { db } = this;
    await this.limit(req, "join", 20);
    const role = JSON.parse((await this.token(a.token, "invite")).data).role as Role;
    this.newUser(a, role);
    const h = await this.vault().hash(this.goodPassword(a.password, String(a.handle).trim().toLowerCase()));
    // The hash took time. Look again, so a one-person link never lets two people in.
    const t = await this.token(a.token, "invite"), user = this.newUser(a, role), d = JSON.parse(t.data);
    const r = db.tx(() => {
      db.run(`UPDATE token SET data=? WHERE hash=?`, JSON.stringify({ ...d, uses: d.uses - 1 }), t.hash);
      db.put("user", user);
      db.run(`INSERT INTO cred VALUES (?,?,?,?)`, user.id, h.salt, h.hash, Date.now());
      for (const x of db.list("room", `WHERE memberIds IS NULL`)) enter(db, x, user.id);
    });
    this.broadcast(r.changes, r.seq, user.id);
    return this.signIn(req, user.id);
  }
  private async reset(req: Request): Promise<Response> {
    const a = await readJson(req), { db } = this;
    await this.limit(req, "reset", 20);
    const t = await this.token(a.token, "reset"), u = db.get("user", t.data);
    if (!u?.active) throw new Err(404, "bad_link");
    await this.setPassword(u, a.password, null, t.createdBy !== u.id);
    db.run(`DELETE FROM token WHERE hash=?`, t.hash);
    return this.signIn(req, u.id);
  }

  // ==== data ====================================================================================================
  private bootstrap(url: URL, user: User): Response {
    const home = spaces.base(url.origin, this.space);
    if (this.db.meta("origin") !== home) this.db.setMeta("origin", home);
    const { db } = this, s = url.searchParams.get("since");
    if (s !== null && /^\d+$/.test(s)) { const d = db.since(Number(s), user.id); if (d) { d.changes.push(...this.seats(user.id)); return json({ me: user.id, delta: d }); } }
    const full: Record<string, unknown[]> = {};
    this.keepMarks();
    for (const m of BASE_MODELS) {
      if (m === "notification") full[m] = db.list(m, `WHERE userId=? ORDER BY at DESC LIMIT 300`, user.id);
      else if (m === "projectUpdate") full[m] = db.list(m, `ORDER BY at DESC LIMIT 200`);
      else full[m] = db.list(m).filter((v) => db.visible(m, v, user.id)).map((v) => hide(m, v, user.id));
    }
    return json({ me: user.id, seq: db.seq(), full });
  }

  private async mutate(req: Request, me: Me): Promise<Response> {
    const b = await readJson(req, 3_000_000);
    if (!b || typeof b.id !== "string" || !ID_RE.test(b.id) || !Array.isArray(b.ops) || !b.ops.length || b.ops.length > 500) throw new Err(400, "invalid");
    const { db } = this, mid = `${me.user.id}:${b.id}`;
    // A phone that lost the answer sends the same change again. It must count once.
    if (db.one(`SELECT 1 FROM mutation WHERE id=?`, mid)) return json({ seq: db.seq(), changes: [], repeat: true });
    // A seat that is changed now must not be overtaken by an older mark.
    if (b.ops.some((o: any) => o?.op === "seat.set")) this.keepMarks();
    return json(this.commit({ user: me.user }, (c) => { runOps(c, b.ops); db.run(`INSERT INTO mutation VALUES (?,?)`, mid, c.now); }, b.id));
  }
  commit(who: Pick<Ctx, "user" | "via">, f: (c: Ctx) => void, mid?: string) {
    const { db } = this, events: Event[] = [], c: Ctx = { db, user: who.user, via: who.via, now: Date.now(), events };
    const r = db.tx(() => f(c));
    const uid = who.user?.id ?? null;
    this.broadcast(r.changes, r.seq, uid, mid, c.hush);
    if (r.changes.some((x) => x.m === "user")) this.dropInactive();
    // A room may be gone now, or closed to somebody who sits in its call.
    if (r.changes.some((x) => x.m === "room" && x.all) && this.seated().length) this.tellCalls();
    if (events.length) this.announce(events, who.user);
    return { seq: r.seq || db.seq(), changes: uid ? db.news(r.changes, uid) : [] };
  }
  broadcast(changes: Touched[], seq: number, actor: string | null, mid?: string, hush = false) {
    if (!changes.length) return;
    const socks = this.ctx.getWebSockets(), cache = new Map<string, string>();
    for (const ws of socks) {
      const a = ws.deserializeAttachment() as Sock | null;
      if (!a) continue;
      let msg = cache.get(a.u);
      if (!msg) {
        msg = JSON.stringify({ t: "delta", seq, changes: this.db.news(changes, a.u), actor: hush && a.u !== actor ? null : actor, mid: a.u === actor ? mid : undefined });
        cache.set(a.u, msg);
      }
      try { ws.send(msg); } catch { /* it is closing; it will catch up when it returns */ }
    }
  }
  /** Where the words stand, best first. What was said in chat is looked for apart, see talk. */
  found(q: string, max: number) {
    const words = fold(q.normalize("NFC")).split(/[^\p{L}\p{N}]+/u).filter(Boolean).slice(0, 8);
    return { words, rows: words.length ? this.db.all<{ key: string; issueId: string }>(`SELECT key, issueId FROM search WHERE search MATCH ? AND (key<'m:' OR key>='m;') ORDER BY rank LIMIT ?`, words.map((w) => `text:"${w}"*`).join(" AND "), max) : [] };
  }
  private search(q: string, pages: boolean) {
    const { db } = this;
    if (pages) indexPages(db);
    const { words, rows } = this.found(q, 60);
    const seen = new Set<string>(), out: { issueId?: string; pageId?: string; commentId?: string; snippet: string }[] = [];
    for (const r of rows) {
      if (seen.has(r.issueId) || out.length >= 30) continue;
      const id = r.key.slice(2), page = r.key[0] === "p";
      if (page ? !pages || db.get("page", id)?.trashedAt !== null : !db.get("issue", r.issueId)) continue;
      const src = (r.key[0] === "c" ? docText(db.get("comment", id)?.body) : page && db.get("page", id)?.kind === "board" ? wordsOf(itemsOf(db, id)) : docText(db.get("description", id)?.doc)).normalize("NFC").replace(/\s+/g, " ");
      const at = fold(src).indexOf(words[0]);
      seen.add(r.issueId);
      out.push({ ...(page ? { pageId: id } : { issueId: r.issueId }), commentId: r.key[0] === "c" ? id : undefined, snippet: at < 0 ? "" : (at > 40 ? "…" : "") + src.slice(Math.max(0, at - 40), at + 100) });
    }
    return out;
  }

  /** What was said about it, the latest first, in one room or in all this person can see. */
  private talk(q: string, userId: string, room?: string) {
    const { db } = this, first = fold(q.normalize("NFC")).split(/[^\p{L}\p{N}]+/u).filter(Boolean)[0];
    indexChat(db);
    return this.talkRows(q, room).filter((m) => db.visible("message", m, userId)).slice(0, 60).map((m) => {
      const src = chatWords(m).normalize("NFC").replace(/\s+/g, " "), at = fold(src).indexOf(first);
      return { roomId: m.roomId, messageId: m.id, n: m.n, userId: m.userId, at: m.createdAt, snippet: (at > 40 ? "…" : "") + src.slice(at > 40 ? at - 40 : 0, Math.max(at, 0) + 110) };
    });
  }
  /** The latest messages with these words, whoever may see them: whoever asks has to look at that. */
  talkRows(q: string, room?: string) {
    const { db } = this, words = fold(q.normalize("NFC")).split(/[^\p{L}\p{N}]+/u).filter(Boolean).slice(0, 8);
    if (!words.length) return [];
    const rows = db.all<{ key: string }>(`SELECT key FROM search WHERE search MATCH ? AND key>='m:' AND key<'m;'${room ? " AND issueId=?" : ""} ORDER BY rowid DESC LIMIT 200`, words.map((w) => `text:"${w}"*`).join(" AND "), ...(room ? [room] : []));
    return rows.flatMap((r) => { const m = db.get("message", r.key.slice(2)); return m && !m.deletedAt ? [m] : []; });
  }
  private marks = new Map<string, { room: string; user: string; n: number }>();
  private keepMarks() {
    const { db } = this, l = [...this.marks];
    this.marks.clear();
    for (const [i, x] of l) {
      const s = db.get("seat", i);
      if (s && s.read < x.n) db.run(`UPDATE seat SET read=? WHERE id=?`, x.n, i); else if (!s && db.get("room", x.room)) db.put("seat", { id: i, roomId: x.room, userId: x.user, read: x.n, level: "all", star: false }, false);
    }
  }
  /** Read marks are in no log, so whoever comes back gets them all: a handful for each room. */
  private seats(userId: string) { this.keepMarks(); return this.db.list("seat").filter((v) => this.db.visible("seat", v, userId)).map((v) => ({ m: "seat" as const, id: v.id, v: hide("seat", v, userId) })); }

  // ==== live connections =========================================================================================
  private openSocket(req: Request, me: Me): Response {
    if (req.headers.get("upgrade") !== "websocket") throw new Err(426, "bad_request");
    const mine = this.ctx.getWebSockets(me.user.id);
    if (mine.length >= 12) mine[0].close(4000, "too many connections");
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server, [me.user.id]);
    server.serializeAttachment({ u: me.user.id, s: me.sid, issue: null, edit: false } satisfies Sock);
    return new Response(null, { status: 101, webSocket: client });
  }
  async webSocketMessage(ws: WebSocket, data: string | ArrayBuffer) {
    if (typeof data !== "string") return this.pass(ws, new Uint8Array(data));
    if (data.length > 16_000) return ws.close(1009, "too large");
    let m: any;
    try { m = JSON.parse(data); } catch { /* answered below */ }
    if (data.length > 2000 && m?.t !== "sig") return ws.close(1009, "too large");
    if (!m) return;
    const a = ws.deserializeAttachment() as Sock;
    if (m?.t === "hello") {
      const d = Number.isInteger(m.seq) ? this.db.since(m.seq, a.u) : null;
      d?.changes.push(...this.seats(a.u));
      ws.send(JSON.stringify(d ? { t: "delta", ...d, hello: true, build: this.env.BUILD ?? "dev" } : { t: "resync", build: this.env.BUILD ?? "dev" }));
      this.presence();
      this.tellCalls([ws]);
    } else if (m?.t === "at") {
      const issue = typeof m.issue === "string" && ID_RE.test(m.issue) ? m.issue : null, edit = m.edit === true && !!issue;
      if (a.issue === issue && a.edit === edit) return;
      ws.serializeAttachment({ ...a, issue, edit });
      this.presence();
    } else if (m?.t === "read" && typeof m.room === "string" && Number.isInteger(m.n)) {
      const r = this.db.get("room", m.room), n = Math.min(m.n, r?.n ?? 0);
      if (!r || !this.db.visible("room", r, a.u)) return;
      const i = mix(r.id, a.u);
      if (n <= (this.marks.get(i)?.n ?? this.db.get("seat", i)?.read ?? 0)) return;
      // The others see it now, but it is written down a little later: in a lively talk that is once for many messages.
      if (!this.marks.size) setTimeout(() => this.keepMarks(), 6000);
      this.marks.set(i, { room: r.id, user: a.u, n });
      const msg = JSON.stringify({ t: "read", u: a.u, room: r.id, n });
      for (const w of this.ctx.getWebSockets()) { const b = w.deserializeAttachment() as Sock | null; if (w !== ws && b && this.db.visible("room", r, b.u)) try { w.send(msg); } catch { /* closing */ } }
    } else if (m?.t === "call") this.sit(ws, a, m);
    else if (m?.t === "sig" && a.call && typeof m.to === "string" && typeof m.d === "string") {
      // How two machines find each other. What they say afterwards goes straight from one to the other.
      const to = this.seated().find((x) => x.a.call.leg === m.to && x.a.call.room === a.call!.room);
      if (to) try { to.ws.send(JSON.stringify({ t: "sig", from: a.call.leg, u: a.u, d: m.d })); } catch { /* closing */ }
    } else if (m?.t === "nay" && typeof m.room === "string") {
      const r = this.db.get("room", m.room);
      if (!r || !this.db.visible("room", r, a.u)) return;
      const msg = JSON.stringify({ t: "nay", room: r.id, u: a.u });
      for (const w of this.ctx.getWebSockets()) { const b = w.deserializeAttachment() as Sock | null; if (w !== ws && b && (b.u === a.u || b.call?.room === r.id)) try { w.send(msg); } catch { /* closing */ } }
    } else if (m?.t === "cur" && a.issue && [m.x, m.y].every((v) => typeof v === "number" && Number.isFinite(v))) {
      // Where somebody points on a canvas. Told to the others on it and never kept.
      const msg = JSON.stringify({ t: "cur", u: a.u, page: a.issue, x: Math.round(m.x), y: Math.round(m.y) });
      for (const w of this.ctx.getWebSockets()) if (w !== ws && (w.deserializeAttachment() as Sock | null)?.issue === a.issue) try { w.send(msg); } catch { /* closing */ }
    }
  }
  async webSocketClose(ws: WebSocket, code: number) { try { ws.close(code === 1005 || code === 1006 ? 1000 : code); } catch { /* already closed */ } this.gone(ws); }
  async webSocketError(ws: WebSocket) { this.gone(ws); }
  private gone(ws: WebSocket) {
    this.presence(ws);
    const a = ws.deserializeAttachment() as Sock | null;
    if (a?.call) { this.rise(ws, a, false); this.tellCalls(); }
  }

  // ==== calls ======================================================================================================
  // The server only knows who sits where. Voices and pictures go from machine to machine, so a call costs nothing here. Only where two
  // networks keep their machines apart are packets handed on, see pass().
  private seated(but?: WebSocket) { return this.ctx.getWebSockets().flatMap((ws) => { const a = ws !== but && ws.readyState === 1 ? (ws.deserializeAttachment() as Sock | null) : null; return a?.call ? [{ ws, a: a as Sock & { call: Seated } }] : []; }); }
  private sit(ws: WebSocket, a: Sock, m: any) {
    if (m.room === null) { if (a.call) { this.rise(ws, a, true); this.tellCalls(); } return; }
    if (typeof m.room !== "string" || typeof m.leg !== "string" || !/^[A-Za-z0-9_-]{4,40}$/.test(m.leg)) return;
    const r = this.db.get("room", m.room), f = typeof m.f === "string" ? m.f.replace(/[^mdsch]/g, "").slice(0, 8) : "";
    if (!r || r.archivedAt || !this.db.visible("room", r, a.u)) return ws.send(JSON.stringify({ t: "no", room: m.room, why: "gone" }));
    if (a.call?.room === r.id && a.call.leg === m.leg) {
      if (a.call.f === f) return;
      ws.serializeAttachment({ ...a, call: { ...a.call, f } } satisfies Sock);
      return this.tellCalls();
    }
    let past: string[] = [], at = 0, by = "", since = Date.now();
    for (const x of this.seated()) {
      if (x.a.u !== a.u) continue;
      // One person sits in one place. The same leg is only the same app on a new line.
      if (x.a.call.leg === m.leg) { ({ past, at, by, since } = x.a.call); x.ws.serializeAttachment({ ...x.a, call: null } satisfies Sock); continue; }
      const same = x.a.call.room === r.id && this.seated().filter((y) => y.a.call.room === r.id).length === 1;
      if (same) ({ past, at, by } = x.a.call);
      this.rise(x.ws, x.a, true, same);
      if (x.ws !== ws) try { x.ws.send(JSON.stringify({ t: "moved" })); } catch { /* closing */ }
    }
    a = ws.deserializeAttachment() as Sock;
    this.ctx.waitUntil(this.together().catch(() => {}));
    const here = this.seated().filter((x) => x.a.call.room === r.id), now = Date.now();
    if (here.length >= CALL_MOST) { this.tellCalls(); return ws.send(JSON.stringify({ t: "no", room: r.id, why: "full" })); }
    if (here.length) ({ past, at, by } = here[0].a.call);
    // After a restart of this server the first one back knows best how long it has been going on.
    if (!at) { at = Number.isInteger(m.at) && m.at <= now && m.at > now - DAY ? m.at : now; by = typeof m.by === "string" && this.db.get("user", m.by)?.active ? m.by : a.u; }
    ws.serializeAttachment({ ...a, call: { room: r.id, leg: m.leg, f, at, by, past, since } } satisfies Sock);
    this.tellCalls();
  }
  /** Somebody gets up. The last one out leaves a line in the room. */
  private rise(ws: WebSocket, a: Sock, meant: boolean, hush = false) {
    const c = a.call!, here = this.seated(ws).filter((x) => x.a.call.room === c.room);
    try { ws.serializeAttachment({ ...a, call: null } satisfies Sock); } catch { /* it is closed */ }
    if (hush) return;
    for (const x of here) if (!x.a.call.past.includes(a.u)) x.ws.serializeAttachment({ ...x.a, call: { ...x.a.call, past: [...x.a.call.past, a.u].slice(-40) } } satisfies Sock);
    if (here.length) return;
    const end = Date.now(), over = () => { if (!this.seated().some((x) => x.a.call.room === c.room)) this.logCall(c, [...new Set([c.by, ...c.past, a.u])], end); };
    // A line that broke may be back in a moment.
    if (meant) over(); else setTimeout(over, this.callWait);
  }
  private logCall(c: Seated, who: string[], end: number) {
    const r = this.db.get("room", c.room), by = this.db.get("user", c.by), missed = who.length < 2;
    if (!r || r.archivedAt || !by?.active || (missed ? r.kind !== "dm" || (r.memberIds?.length ?? 0) < 2 : end - c.at < 5000)) return;
    this.commit({ user: by }, (x) => logged(x, r, { at: c.at, end, who, missed }));
  }
  private tellCalls(to?: WebSocket[]) {
    const calls = new Map<string, { room: string; at: number; by: string; who: { u: string; leg: string; f: string }[] }>();
    for (const { ws, a } of this.seated().sort((x, y) => x.a.call.since - y.a.call.since)) {
      const r = this.db.get("room", a.call.room);
      if (!r || !this.db.visible("room", r, a.u)) { ws.serializeAttachment({ ...a, call: null } satisfies Sock); try { ws.send(JSON.stringify({ t: "no", room: a.call.room, why: "gone" })); } catch { /* closing */ } continue; }
      const c = calls.get(r.id) ?? { room: r.id, at: a.call.at, by: a.call.by, who: [] };
      c.at = Math.min(c.at, a.call.at);
      c.who.push({ u: a.u, leg: a.call.leg, f: a.call.f });
      calls.set(r.id, c);
    }
    const seen = new Map<string, string>(), pass = this.passLeft() > 0;
    for (const w of to ?? this.ctx.getWebSockets()) {
      const b = w.deserializeAttachment() as Sock | null;
      if (!b || w.readyState !== 1) continue;
      let msg = seen.get(b.u);
      if (!msg) seen.set(b.u, (msg = JSON.stringify({ t: "calls", pass, calls: [...calls.values()].filter((c) => this.db.visible("room", this.db.get("room", c.room)!, b.u)) })));
      try { w.send(msg); } catch { /* closing */ }
    }
  }
  private passed = 0;
  private spent = { day: "", n: 0 };
  private passes = new WeakMap<WebSocket, { at: number; n: number; size: number }>();
  /** How many more bundles may be handed on today. */
  private passLeft() {
    const day = this.today();
    if (this.spent.day !== day) { if (this.spent.day) this.passed = 0; this.spent = { day, n: JSON.parse(this.db.meta(day) ?? "{}").passed ?? 0 }; }
    return this.passMost - this.spent.n - this.passed - (this.elsewhere.day === day ? this.elsewhere.passed : 0);
  }
  /**
   * Hands packets on between two members whose networks let nothing through between them. The packets are locked for the other end, so
   * nothing can be heard or seen here. A bundle is a 1, then for each member it is for: the length of the leg, the leg, four bytes with the
   * length of what follows, and that. It arrives the same way, with the leg it came from.
   */
  private pass(ws: WebSocket, b: Uint8Array) {
    if (b.length > PASS_SIZE) return ws.close(1009, "too large");
    const a = ws.deserializeAttachment() as Sock;
    if (!a.call || b[0] !== 1) return;
    const now = Date.now();
    let p = this.passes.get(ws);
    if (!p || now - p.at >= 1000) this.passes.set(ws, (p = { at: now, n: 0, size: 0 }));
    // Whoever hasn't heard yet that today's share is used up hears it again.
    if (this.passLeft() <= 0) { if (!p.n++) this.tellCalls([ws]); return; }
    if (++p.n > PASS_PACE || (p.size += b.length) > PASS_SPEED) return;
    this.passed++;
    const left = this.passLeft(), room = a.call.room, me = new TextEncoder().encode(a.call.leg);
    const there = new Map(this.seated().filter((x) => x.a.call.room === room && x.ws !== ws).map((x) => [x.a.call.leg, x.ws]));
    for (let i = 1; i < b.length;) {
      const n = b[i], end = i + 1 + n + 4;
      if (!n || end > b.length) break;
      const size = new DataView(b.buffer, b.byteOffset + i + 1 + n, 4).getUint32(0);
      if (end + size > b.length) break;
      const to = there.get(new TextDecoder().decode(b.subarray(i + 1, i + 1 + n)));
      if (to) {
        const m = new Uint8Array(2 + me.length + 4 + size);
        m[0] = 1; m[1] = me.length; m.set(me, 2); m.set(b.subarray(i + 1 + n, end + size), 2 + me.length);
        try { to.send(m); } catch { /* closing */ }
      }
      i = end + size;
    }
    // Written down now and then: this object may be put away and forget.
    if (this.passed >= 500 || left <= 0) { this.keepUsage(); this.ctx.waitUntil(this.together().catch(() => {})); }
    if (left <= 0) this.tellCalls();
  }
  private presence(gone?: WebSocket) {
    const socks = this.ctx.getWebSockets().filter((w) => w !== gone && w.readyState === 1);
    const people = new Map<string, { u: string; issues: { id: string; edit: boolean }[] }>();
    for (const w of socks) {
      const a = w.deserializeAttachment() as Sock | null;
      if (!a) continue;
      const p = people.get(a.u) ?? { u: a.u, issues: [] };
      if (a.issue) { const x = p.issues.find((i) => i.id === a.issue); if (x) x.edit ||= a.edit; else p.issues.push({ id: a.issue, edit: a.edit }); }
      people.set(a.u, p);
    }
    const msg = JSON.stringify({ t: "presence", people: [...people.values()] });
    for (const w of socks) try { w.send(msg); } catch { /* closing */ }
  }
  kick(f: (s: Sock) => boolean) {
    for (const w of this.ctx.getWebSockets()) { const a = w.deserializeAttachment() as Sock | null; if (a && f(a)) try { w.close(4001, "signed out"); } catch { /* closing */ } }
  }
  private dropInactive() { this.kick((s) => !this.db.get("user", s.u)?.active); }

  // ==== files =======================================================================================================
  async fileFor(token: string | null, id: string): Promise<{ error?: string; status?: number } & Partial<FileMeta> & { name: string; mime: string; size: number }> {
    this.db.usage.requests++;
    const none = { name: "", mime: "", size: 0 };
    const me = await this.session(token);
    if (!me) return { ...none, error: "signed_out", status: 401 };
    const f = this.db.get("file", id);
    if (!f?.ready || f.deletedAt || !this.db.fileVisible(f, me.user.id, false, true)) return { ...none, error: "gone", status: 404 };
    return f;
  }
  async uploadFor(token: string | null, id: string): Promise<{ error?: string; status?: number; size: number }> {
    this.db.usage.requests++;
    const me = await this.session(token), f = me && this.db.get("file", id);
    if (!me) return { error: "signed_out", status: 401, size: 0 };
    if (!f || f.createdBy !== me.user.id) return { error: "gone", status: 404, size: 0 };
    if (f.ready) return { error: "already", status: 409, size: 0 };
    return { size: f.size };
  }
  // ---- files from agents
  private static BUSY = "This upload address is used up. Ask upload_file for a new one";
  /** A place to send one file to, for a quarter of an hour. */
  async dropMake(user: User, via: string, name: string, issueId: string | null): Promise<string> {
    await this.together();
    if (this.used() + 1 > this.cap()) throw new Err(507, "storage_full", "The group's free storage is full");
    return this.issueToken("drop", JSON.stringify({ name, issueId, via, file: newId() }), user.id, 900_000);
  }
  private async drop(ticket: string) {
    if (!this.made || this.closing) return null;
    const t = this.db.one(`SELECT * FROM token WHERE hash=? AND kind='drop' AND expiresAt>?`, await sha(ticket), Date.now()), user = t && this.db.get("user", t.createdBy);
    return t && user?.active && RANK[user.role] >= RANK.member ? { hash: t.hash as string, used: t.usedAt != null, user, ...(JSON.parse(t.data) as { name: string; issueId: string | null; via: string; file: string }) } : null;
  }
  async dropFor(ticket: string, declared = 0): Promise<{ error?: string; message?: string; status?: number; id: string; max: number }> {
    this.db.usage.requests++;
    const d = await this.drop(ticket);
    // Claim synchronously in this hub before granting access to the file store. No second request can write or wipe it.
    const claim = d && this.db.one(`SELECT usedAt FROM token WHERE hash=?`, d.hash);
    if (!d || d.used || !claim || claim.usedAt != null) return { error: "gone", message: Hub.BUSY, status: 404, id: "", max: 0 };
    const max = Math.min(DROP_MAX, this.cap() - this.used());
    if (max <= 0) return { error: "storage_full", message: "The group's free storage is full", status: 507, id: "", max: 0 };
    if (Number.isFinite(declared) && declared > max) return { error: "too_large", message: `At most ${Math.floor(max / 1048576)} MB fit`, status: 413, id: "", max: 0 };
    // Reserve both this ticket and quota in one transaction. A crashed request leaves an incomplete file that purgeFiles can reclaim.
    this.db.tx(() => {
      this.db.run(`UPDATE token SET usedAt=? WHERE hash=? AND usedAt IS NULL`, Date.now(), d.hash);
      this.db.put("file", { id: d.file, issueId: null, name: d.name, mime: "application/octet-stream", size: max, kind: "file", width: null, height: null, duration: null, hash: null, thumbId: null,
        createdBy: d.user.id, createdAt: Date.now(), ready: false, deletedAt: null, originalSize: null }, false);
    });
    return { id: d.file, max };
  }
  async dropped(ticket: string, size: number, head: Uint8Array): Promise<{ error?: string; message?: string; status?: number; file: string; type: string; markdown: string; attached_to?: string }> {
    const { db } = this, d = await this.drop(ticket), none = { file: "", type: "", markdown: "" };
    const reserved = d && db.get("file", d.file);
    if (!d || !d.used || !reserved || reserved.ready || reserved.createdBy !== d.user.id || size <= 0 || size > reserved.size) return { ...none, error: "gone", message: Hub.BUSY, status: 404 };
    const type = sniff(head) ?? "application/octet-stream", mime = type === "video/quicktime" ? "video/mp4" : type, family = mime.split("/")[0], [width, height] = measure(head) ?? [null, null];
    const i = db.get("issue", d.issueId);
    this.commit({ user: d.user, via: d.via }, (c) => {
      db.put("file", { ...reserved, mime, size, kind: family === "image" || family === "video" || family === "audio" ? family : "file", width, height, ready: true }, false);
      db.run(`DELETE FROM token WHERE hash=?`, d.hash);
      if (i && !i.trashedAt) runOps(c, [{ op: "file.attach", args: { id: d.file, issueId: i.id } }]);
    });
    return { file: d.file, type: mime, markdown: `![${d.name.replace(/([\\[\]])/g, "\\$1")}](file:${d.file})`, ...(i && !i.trashedAt ? { attached_to: `${db.get("workspace", "ws")!.key}-${i.number}` } : {}) };
  }
  /** Only an incomplete reservation may be cleaned up. A committed upload is never wiped on a lost reply. */
  async dropAbort(ticket: string, id: string) {
    const hash = await sha(ticket), t = this.db.one(`SELECT data FROM token WHERE hash=? AND kind='drop' AND usedAt IS NOT NULL`, hash);
    const f = this.db.get("file", id);
    if (!t || JSON.parse(t.data).file !== id || !f || f.ready) return;
    // Remove the claim before any asynchronous wipe. A finalize racing a lost RPC response
    // either won already (no token, ready row), or can no longer commit after this point.
    this.db.run(`DELETE FROM token WHERE hash=?`, hash);
    await this.store(id).wipe();
    this.db.run(`DELETE FROM file WHERE id=? AND ready=0`, id);
  }
  /** The bytes of a small file, for an agent that wants to look at it. */
  async bytesOf(f: FileMeta): Promise<Uint8Array> { return new Uint8Array(await new Response(await this.store(f.id).read(0, f.size - 1)).arrayBuffer()); }
  store(id: string) { return this.env.FILES.getByName(spaces.fileName(this.space, id)); }
  /** What this group may hold: all of it, less what the others hold. */
  private cap() { return Math.max(0, STORAGE_CAP - this.elsewhere.used); }
  used(): number {
    return (this.db.one<{ s: number | null }>(`SELECT SUM(size) s FROM file`)!.s ?? 0) + (this.db.one<{ s: number | null }>(`SELECT SUM(size) s FROM backup`)!.s ?? 0);
  }
  private async fileInit(req: Request, me: Me, url: URL): Promise<Response> {
    const a = await readJson(req), { db } = this, kinds = ["image", "video", "audio", "file", "thumb", "avatar", "emoji"];
    const restoring = url.searchParams.has("restore") && me.user.role === "owner";
    if (typeof a.id !== "string" || !/^[0-9a-z]{22}$/.test(a.id) || !kinds.includes(a.kind) || !Number.isInteger(a.size) || a.size < 1) throw new Err(400, "invalid");
    if (a.kind !== "avatar" && RANK[me.user.role] < RANK.member) throw new Err(403, "forbidden", "You don't have permission to do that");
    if (a.size > (a.kind === "avatar" || a.kind === "thumb" ? 1_500_000 : a.kind === "emoji" ? MAX_EMOJI : MAX_FILE)) throw new Err(413, "too_large", "This file is too large");
    const old = db.get("file", a.id);
    if (old && !restoring) { if (old.createdBy === me.user.id && !old.ready && old.size === a.size) return json({ ok: true, resumed: true }); throw new Err(409, "exists"); }
    await this.together();
    if (!restoring || !old) if (this.used() + a.size > this.cap()) throw new Err(507, "storage_full", "The group's free storage is full");
    const num = (v: unknown, max: number) => (typeof v === "number" && v > 0 && v <= max ? v : null);
    const f: FileMeta = {
      id: a.id, issueId: null, name: String(a.name || "file").replace(/[\u0000-\u001f\u202a-\u202e\u2066-\u2069/\\]/g, "_").slice(0, 200), mime: "application/octet-stream", size: a.size, kind: a.kind,
      width: num(a.width, 100000), height: num(a.height, 100000), duration: num(a.duration, 1e6), hash: typeof a.hash === "string" && /^[\w+/=-]{1,80}$/.test(a.hash) ? a.hash : null,
      thumbId: typeof a.thumbId === "string" && db.get("file", a.thumbId)?.createdBy === me.user.id ? a.thumbId : null, createdBy: me.user.id, createdAt: Date.now(), ready: false, deletedAt: null,
      originalSize: num(a.originalSize, 1e11),
    };
    // Somebody may have been quicker while the other groups were asked.
    if (!old && db.get("file", a.id)) throw new Err(409, "exists");
    db.put("file", old ? { ...old, ready: false, size: a.size, createdBy: me.user.id } : f, false);
    return json({ ok: true });
  }
  private async fileDone(id: string, user: User): Promise<Response> {
    const { db } = this, f = db.get("file", id);
    if (!f || f.createdBy !== user.id) throw new Err(404, "gone");
    if (f.ready) return json(f);
    const store = this.store(id), sizes = await store.sizes(), n = Math.ceil(f.size / CHUNK);
    if (sizes.length !== n || sizes.reduce((s, x) => s + x[1], 0) !== f.size) throw new Err(409, "incomplete", "The upload is not complete");
    // Trust the bytes, not the name.
    let mime = sniff(await store.head()) ?? "application/octet-stream";
    if (mime === "video/quicktime") mime = "video/mp4";
    const family = mime.split("/")[0];
    let kind = f.kind;
    if (kind === "image" || kind === "video" || kind === "audio") kind = (family === kind ? kind : family === "image" || family === "video" || family === "audio" ? family : "file") as FileMeta["kind"];
    if ((kind === "thumb" || kind === "avatar" || kind === "emoji") && family !== "image") { await store.wipe(); db.run(`DELETE FROM file WHERE id=?`, id); throw new Err(400, "bad_file", "This picture can't be used"); }
    const next = { ...f, mime, kind, ready: true };
    db.put("file", next, false);
    return json(next);
  }
  private async storageInfo(admin: string | null) {
    const { db } = this;
    await this.together();
    const today = await (this.space === MAIN ? this.usageAll() : this.main().usageAll());
    const by = db.all(`SELECT kind, COUNT(*) n, SUM(size) size FROM file WHERE deletedAt IS NULL GROUP BY kind`);
    const del = db.one(`SELECT COUNT(*) n, COALESCE(SUM(size),0) size FROM file WHERE deletedAt IS NOT NULL`)!;
    return {
      used: this.used(), cap: this.cap(), database: this.ctx.storage.sql.databaseSize, by, deleted: del,
      saved: db.one<{ s: number | null }>(`SELECT SUM(originalSize - size) s FROM file WHERE originalSize > size`)!.s ?? 0,
      largest: admin ? db.list("file", `WHERE deletedAt IS NULL AND ready=1 AND kind NOT IN ('thumb','avatar','emoji') ORDER BY size DESC LIMIT 40`).filter((f) => db.visible("file", f, admin)).slice(0, 12) : [],
      today, passMost: this.passMost,
    };
  }
  /** Removes the bytes of files deleted 35 days ago (longer than any backup lives), or all deleted files when asked. */
  async purgeFiles(all = false): Promise<{ files: number }> {
    const { db } = this, now = Date.now();
    const rows = db.list("file", all ? `WHERE deletedAt IS NOT NULL LIMIT 300` : `WHERE deletedAt<? OR (createdAt<? AND deletedAt IS NULL AND (ready=0 OR (issueId IS NULL AND kind<>'avatar' AND id NOT IN (SELECT fileId FROM emoji)))) LIMIT 300`, ...(all ? [] : [now - 35 * DAY, now - 2 * DAY]));
    for (const f of rows) { await this.store(f.id).wipe(); this.commitQuiet(() => db.del("file", f)); }
    return { files: rows.length };
  }
  private commitQuiet(f: () => void) { const r = this.db.tx(f); this.broadcast(r.changes, r.seq, null); }

  // ==== links ========================================================================================================
  /** The way out, so that a test can stand in for the web. */
  protected net: (u: string, i: RequestInit) => Promise<Response> = (u, i) => fetch(u, i);
  private asking = new Map<string, Promise<unknown>>();
  private silent = new Map<string, number>();
  private card(u: string): (Preview & { url: string; at: number }) | null {
    const r = this.db.one<{ data: string; at: number }>(`SELECT data,at FROM card WHERE url=?`, u);
    return r ? { url: u, at: r.at, ...JSON.parse(r.data) } : null;
  }
  private async preview(u: string, self: string, userId: string, fresh = false) {
    if (u.length > 2000 || !publicUrl(u)) return null;
    const old = this.card(u), now = Date.now();
    // What was closed may have been opened meanwhile, and what says nothing may say something tomorrow.
    if (old && now - old.at < (fresh ? 30_000 : old.ask ? HOUR / 6 : old.closed ? HOUR : old.title && !bare(old, publicUrl(u)!) ? 30 * DAY : HOUR)) return old;
    if (!fresh && (this.silent.get(u) ?? 0) > now) return old;
    // Everybody in the room asks at the same moment; the page is fetched once.
    let job = this.asking.get(u);
    if (!job) {
      this.hit("preview:" + userId, 120);
      job = unfurl(u, this.net, self).catch(() => null).then((p) => {
        if (!p) { if (this.silent.size > 500) this.silent.clear(); this.silent.set(u, Date.now() + 10 * 60_000); return; }
        this.silent.delete(u);
        this.db.run(`INSERT OR REPLACE INTO card VALUES (?,?,?)`, u, JSON.stringify(p), Date.now());
      }).finally(() => this.asking.delete(u));
      this.asking.set(u, job);
    }
    await job;
    return this.card(u);
  }

  // ==== other apps =====================================================================================================
  private announce(events: Event[], user: User | null) {
    const u = this.db.meta("discord");
    if (!u) return;
    const text = discordText(this.db, events, user, this.origin());
    if (text) this.ctx.waitUntil(this.sendDiscord(u, text));
  }
  private origin() { return this.db.meta("origin"); }
  private async sendDiscord(u: string, content: string): Promise<boolean> {
    try {
      const r = await fetch(u, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ content, allowed_mentions: { parse: [] }, flags: 4 }), signal: AbortSignal.timeout(8000) });
      await r.body?.cancel();
      return r.ok;
    } catch { return false; }
  }
  async checkHook(sig: string, body: ArrayBuffer): Promise<boolean> {
    const s = this.db.meta("github");
    return !!s && sameSecret(sig, "sha256=" + (await hmacHex(s, body)));
  }

  // ==== backups and daily work ===========================================================================================
  /** With a userId, leaves out what is private to others. What is said behind closed doors, and who chose what in a secret vote, no `reader` gets, not even an admin: `hidden` names what is missing. */
  snapshot(forUser: string | null, reader: string | null = null) {
    const { db } = this, data: Record<string, unknown[]> = {}, talk = new Set<ModelName>(["room", "message", "seat", "file"]);
    this.keepMarks();
    for (const m of SNAPSHOT_MODELS) data[m] = db.list(m).filter((v) => (!forUser || db.visible(m, v, forUser)) && (!reader || !talk.has(m) || db.visible(m, v, reader))).map((v) => (reader && m === "message" ? hide(m, v, reader) : v));
    const hidden = reader ? db.list("room").filter((r) => !db.visible("room", r, reader)).map((r) => r.id) : [];
    return { app: "raftmates", format: 1, at: Date.now(), nextNumber: Number(db.meta("nextNumber") ?? 1), ...(hidden.length ? { hidden } : {}), data };
  }
  async backup(kind: "auto" | "manual" | "before") {
    const { db } = this, id = newId();
    const z = new Uint8Array(await new Response(new Blob([JSON.stringify(this.snapshot(null))]).stream().pipeThrough(new CompressionStream("gzip"))).arrayBuffer());
    const store = this.store("backup-" + id);
    for (let i = 0; i * CHUNK < z.byteLength; i++) await store.put(i, z.slice(i * CHUNK, (i + 1) * CHUNK).buffer);
    const row = { id, at: Date.now(), size: z.byteLength, kind, issues: db.one<{ n: number }>(`SELECT COUNT(*) n FROM issue`)!.n };
    db.run(`INSERT INTO backup VALUES (?,?,?,?,?)`, row.id, row.at, row.size, row.kind, row.issues);
    // Keep 7 daily ones, one a week for 4 weeks, and the last 5 made by hand or before a restore.
    const all = db.all(`SELECT id,at,kind FROM backup ORDER BY at DESC`), keep = new Set<string>(), weeks = new Set<number>();
    all.filter((b) => b.kind === "auto").forEach((b, i) => { const w = Math.floor(b.at / (7 * DAY)); if (i < 7 || (!weeks.has(w) && Date.now() - b.at < 28 * DAY)) keep.add(b.id); weeks.add(w); });
    all.filter((b) => b.kind !== "auto").slice(0, 5).forEach((b) => keep.add(b.id));
    for (const b of all) if (!keep.has(b.id)) { await this.store("backup-" + b.id).wipe(); db.run(`DELETE FROM backup WHERE id=?`, b.id); }
    return row;
  }
  private async readBackup(id: string): Promise<unknown> {
    const size = this.db.one<{ size: number }>(`SELECT size FROM backup WHERE id=?`, id)!.size;
    const s = await this.store("backup-" + id).read(0, size - 1);
    return new Response(s.pipeThrough(new DecompressionStream("gzip"))).json();
  }
  private async restore(input: unknown): Promise<Response> {
    const snap = readSnapshot(input);
    await this.backup("before");
    const { db } = this;
    db.tx(() => {
      const people = db.list("user"), ids = new Set(snap.data.user.map((u: any) => u.id)), files = db.list("file"), kept = new Set(snap.data.file.map((f: any) => f.id));
      // Rooms this file knows of but doesn't hold: they stay as they are now.
      const has = new Set(snap.data.room.map((r: any) => r.id)), left = snap.hidden.filter((i) => !has.has(i)).flatMap((i) => { const r = db.get("room", i); return r ? [["room", r], ...db.list("message", `WHERE roomId=?`, i).map((v) => ["message", v]), ...db.list("seat", `WHERE roomId=?`, i).map((v) => ["seat", v])] as [ModelName, any][] : []; });
      const leftRooms = new Set(left.filter(([m]) => m === "room").map(([, r]) => r.id));
      for (const f of files) if (!kept.has(f.id) && (f.issueId && leftRooms.has(f.issueId) || db.fileRooms(f.id).some((id) => leftRooms.has(id)))) { snap.data.file.push(f); kept.add(f.id); }
      const now = Date.now();
      for (const m of SNAPSHOT_MODELS) db.run(`DELETE FROM "${m}"`);
      db.run(`DELETE FROM search`); db.run(`DELETE FROM searchKey`); db.run(`DELETE FROM pageText`);
      for (const m of SNAPSHOT_MODELS) for (const v of snap.data[m]) db.put(m, v as any, false);
      for (const [m, v] of left) db.put(m, v, false);
      // Nobody loses their account: people who joined after the backup stay, and today's roles win.
      for (const u of people) {
        if (ids.has(u.id)) db.put("user", { ...(snap.data.user.find((x: any) => x.id === u.id) as User), role: u.role, active: u.active, handle: u.handle }, false);
        else { db.run(`DELETE FROM user WHERE handle=?`, u.handle); db.put("user", u, false); }
      }
      // Files added since then keep their bytes for a while, so they can still be brought back.
      for (const f of files) if (!kept.has(f.id)) db.put("file", { ...f, issueId: null, deletedAt: f.deletedAt ?? now }, false);
      for (const i of db.list("issue")) setSearch(db, "i:" + i.id, i.id, i.title + "\n" + docText(db.get("description", i.id)?.doc));
      for (const c of db.list("comment")) setSearch(db, "c:" + c.id, c.issueId, docText(c.body));
      for (const x of db.list("message", `WHERE deletedAt IS NULL ORDER BY createdAt`)) setSearch(db, "m:" + x.id, x.roomId, chatWords(x));
      db.setMeta("nextNumber", String(Math.max(snap.nextNumber, (db.one<{ n: number | null }>(`SELECT MAX(number) n FROM issue`)!.n ?? 0) + 1)));
      db.run(`INSERT INTO sync (m,id,owner,at) VALUES ('workspace','ws',NULL,?)`, now);
      db.setMeta("syncFloor", String(db.seq())); db.setMeta("chatSeq", String(db.seq()));
    });
    for (const w of this.ctx.getWebSockets()) try { w.send(JSON.stringify({ t: "resync", restored: true })); } catch { /* closing */ }
    this.dropInactive();
    return json({ ok: true, issues: snap.data.issue.length });
  }

  async schedule() {
    // 03:10 in Vietnam is 20:10 UTC: quiet hours, and well inside one day's free allowance.
    const d = new Date(); d.setUTCHours(20, 10, 0, 0);
    if (+d <= Date.now() + 60_000) d.setUTCDate(d.getUTCDate() + 1);
    await this.ctx.storage.setAlarm(+d);
  }
  async alarm() {
    if (!this.made) return;
    if (this.closing) {
      await this.ctx.storage.setAlarm(Date.now() + 5000);
      if (await spaces.wipe(this)) { await this.ctx.storage.deleteAlarm(); await this.ctx.storage.deleteAll(); this.done = false; this.name = undefined; }
      return;
    }
    // Plan the next day first, so one bad night never stops the ones after it.
    await this.schedule();
    const { db } = this, now = Date.now();
    this.commit({ user: null }, (c) => daily(c));
    indexChat(db);
    db.run(`DELETE FROM mutation WHERE at<?`, now - 7 * DAY);
    db.run(`DELETE FROM attempt WHERE at<?`, now - DAY);
    db.run(`DELETE FROM token WHERE expiresAt<?`, now);
    db.run(`DELETE FROM session WHERE seenAt<?`, now - SESSION_DAYS * DAY);
    db.run(`DELETE FROM card WHERE at<?`, now - 120 * DAY);
    const floor = db.one<{ s: number | null }>(`SELECT MAX(seq) s FROM sync WHERE at<? AND seq<(SELECT MAX(seq) FROM sync)`, now - 30 * DAY)?.s;
    if (floor) { db.run(`DELETE FROM sync WHERE seq<=?`, floor); db.setMeta("syncFloor", String(floor)); }
    db.run(`DELETE FROM visit WHERE sid NOT IN (SELECT id FROM session)`);
    await this.purgeFiles();
    await this.together().catch(() => {});
    const seq = String(db.seq());
    if (db.meta("backupSeq") !== seq) { await this.backup("auto"); db.setMeta("backupSeq", seq); }
  }

  // ==== spaces, see spaces.ts ===============================================================================================
  /** Which one this is. The first group has no such note. */
  get space(): string { return (this.name ??= (this.made && this.db.meta("space")) || MAIN); }
  private name: string | undefined;
  get made(): boolean { return (this.done ||= this.db.exists()); }
  private done = false;
  get closing(): boolean { return this.made && !!this.db.meta("closing"); }
  main(): Far { return this.env.HUB.getByName(MAIN) as unknown as Far; }
  other(space: string): Far { return this.env.HUB.getByName(spaces.hubName(space)) as unknown as Far; }
  socketsOf(userId: string) { return this.ctx.getWebSockets(userId); }
  ctxAlarm(at: number) { return this.ctx.storage.setAlarm(at); }
  /** What all other groups on this server use of what is free for all together. */
  private elsewhere = { used: 0, passed: 0, day: "" };
  async together() {
    const day = this.today(), mine: [string, number, string, number] = [this.space, this.used(), day, this.passedHere()];
    this.elsewhere = { ...(this.space === MAIN ? spaces.tally(this, ...mine) : await this.main().tally(...mine)), day };
  }
  passedHere() { return this.passMost - this.passLeft() - (this.elsewhere.day === this.today() ? this.elsewhere.passed : 0); }
  // These are called by other objects of this class, never from outside.
  tally(id: string, used: number, day: string, passed: number): { used: number; passed: number } { return spaces.tally(this, id, used, day, passed); }
  enroll(id: string, by: string): { error?: string } { return spaces.enroll(this, id, by); }
  strike(id: string): void { spaces.strike(this, id); }
  glance(uid: string): Glance { return spaces.glance(this, uid); }
  begin(id: string, a: { name: string; key: string; tz: string; vi: boolean }, p: Persona, f: From): Promise<Let> { return spaces.found(this, id, a, p, f); }
  arrive(uid: string, f: From, password: string | null): Promise<Let> { return spaces.arrive(this, uid, f, password); }
  welcome(token: string, p: Persona, uid: string | null, f: From): Promise<Let> { return spaces.welcome(this, token, p, uid, f); }
  left(uid: string, home: string, homeUid: string, w: { sid?: string; keep: string | null; cred: { salt: string; hash: string } | null }): void { spaces.left(this, uid, home, homeUid, w); }
  /** What an agent does here for somebody whose key is at home. */
  async act(uid: string, a: Omit<Agent, "user">, host: string, tool: string, args: object): ReturnType<typeof act> {
    if (!this.made || this.closing) return { isError: true, content: [{ type: "text", text: "This space is no longer there" }] };
    this.db.usage.requests++;
    try { return await act(this, uid, a, host, tool, args); } finally { this.flushUsage(); }
  }
  usageHere(): Used { return this.made ? this.usageToday() : { read: 0, written: 0, requests: 0, passed: 0 }; }
  /** Today's use of all groups together, since they share one free allowance. */
  async usageAll(): Promise<Used> {
    const l = [this.usageHere(), ...(await Promise.all(spaces.known(this).map((id) => this.other(id).usageHere().catch(() => null))))], sum = { read: 0, written: 0, requests: 0, passed: 0 };
    for (const u of l) if (u) for (const k of Object.keys(sum) as (keyof typeof sum)[]) sum[k] += u[k];
    return sum;
  }

  private today() { return "usage:" + new Date().toISOString().slice(0, 10); }
  private usageToday() {
    const u = this.db.usage, s = JSON.parse(this.db.meta(this.today()) ?? "{}");
    return { read: (s.read ?? 0) + u.read, written: (s.written ?? 0) + u.written, requests: (s.requests ?? 0) + u.requests, passed: (s.passed ?? 0) + this.passed };
  }
  private flushUsage() { if (Date.now() - this.flushed >= 300_000) this.keepUsage(); }
  private keepUsage() {
    this.flushed = Date.now();
    const t = this.usageToday(), k = this.today();
    this.db.usage = { read: 0, written: 0, requests: 0 };
    this.spent = { day: k, n: t.passed };
    this.passed = 0;
    this.db.run(`DELETE FROM meta WHERE k LIKE 'usage:%' AND k<>?`, k);
    this.db.setMeta(k, JSON.stringify(t));
  }
}
