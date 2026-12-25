import { cleanDoc } from "../shared/doc";
import type { ModelName } from "../shared/model";
import { ID_RE } from "../shared/model";
import { ITEM } from "./board";
import { wellMade } from "./chat";
import { TABLES } from "./db";
import { Err } from "./util";

export const SNAPSHOT_MODELS: ModelName[] = [
  "workspace", "user", "status", "label", "project", "milestone", "cycle", "issue", "relation", "view", "favorite", "notification", "template", "projectUpdate", "emoji",
  "comment", "activity", "file", "link", "description", "page", "tile", "room", "message", "seat",
];
/** What a backup from before 1.3.0, 1.4.0 or 1.5.0 lacks. */
const LATER = new Set<ModelName>(["page", "tile", "room", "message", "seat"]);

/** Checks a backup from top to bottom before a single row is replaced. */
export function readSnapshot(x: any): { nextNumber: number; data: Record<string, any[]>; hidden: string[] } {
  const bad = (why: string): never => { throw new Err(400, "bad_backup", `This is not a usable backup: ${why}`); };
  // "be" is what the app was called before 1.0.1.
  if (!["raftmates", "be"].includes(x?.app) || !x.data || typeof x.data !== "object") bad("not made by this app");
  if (x.format !== 1) bad("made by a newer version");
  const data: Record<string, any[]> = {};
  for (const m of SNAPSHOT_MODELS) {
    const rows = x.data[m] ?? (LATER.has(m) ? [] : undefined);
    if (!Array.isArray(rows)) bad(`${m} is missing`);
    const cols = TABLES[m] as Record<string, string>, ids = new Set<string>();
    data[m] = rows.map((r: any, n: number) => {
      const where = `${m} ${n + 1}`;
      if (!r || typeof r.id !== "string" || (m !== "workspace" && !ID_RE.test(r.id)) || ids.has(r.id)) bad(where);
      ids.add(r.id);
      const o: any = { id: r.id };
      for (const c in cols) {
        const k = cols[c], v = r[c];
        if (v === null || v === undefined) { if (!k.endsWith("?")) bad(`${where}, ${c}`); o[c] = null; continue; }
        if (k[0] === "t" ? typeof v !== "string" : k[0] === "i" ? typeof v !== "number" || !Number.isFinite(v) : k[0] === "b" ? typeof v !== "boolean" : c !== "body" && c !== "doc" && typeof v !== "object") bad(`${where}, ${c}`);
        o[c] = v;
      }
      for (const c of ["body", "doc"]) if (o[c]) o[c] = cleanDoc(o[c]) ?? bad(`${where}, text`);
      if (m === "link" && !/^https?:\/\//i.test(o.url)) bad(`${where}, url`);
      return o;
    });
  }
  for (const t of data.tile) if (!Array.isArray(t.items) || !t.items.every((x: unknown) => ITEM.safeParse(x).success)) bad("tile");
  for (const m of ["room", "message", "seat"] as const) if (!data[m].every((v) => wellMade(m, v))) bad(m);
  if (data.workspace.length !== 1 || data.workspace[0].id !== "ws") bad("workspace");
  if (!data.status.length) bad("no statuses");
  const st = new Set(data.status.map((s) => s.id));
  if (data.issue.some((i) => !st.has(i.statusId))) bad("an issue has no status");
  return { nextNumber: Number.isInteger(x.nextNumber) ? x.nextNumber : 1, data, hidden: Array.isArray(x.hidden) ? x.hidden.filter((i: unknown) => typeof i === "string") : [] };
}
