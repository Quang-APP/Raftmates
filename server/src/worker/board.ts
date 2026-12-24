import { z } from "zod";
import type { Item, Page, Tile } from "../shared/model";
import { ID_RE, MAX_ITEMS, newId } from "../shared/model";
import type { Db } from "./db";
import { Err } from "./util";

/**
 * A canvas is a page of kind "board". What lies on it is kept in parcels ("tile"): each item belongs to one of 128, by its id.
 * So moving a thousand things writes a hundred and some rows instead of a thousand, and one small change is still one small row.
 */
const PARCELS = 128, MOST = 1_500_000;
export function parcel(i: string): number { let h = 0x811c9dc5; for (let k = 0; k < i.length; k++) h = Math.imul(h ^ i.charCodeAt(k), 0x01000193) >>> 0; return h % PARCELS; }

const n = z.number().min(-1e7).max(1e7), size = z.number().min(0).max(1e6), key = z.string().regex(/^[0-9A-Za-z_-]{4,22}$/), int = (max: number) => z.number().int().min(0).max(max);
const end = z.tuple([key, z.number().min(0).max(1), z.number().min(0).max(1)]);
/** Which fields a thing may have. A change names only what it changes; null takes a field away. */
export const ITEM = z.strictObject({
  i: key, t: z.enum(["note", "text", "shape", "frame", "line", "pen", "pic", "card"]).optional(), k: z.string().max(12).nullable().optional(),
  x: n.optional(), y: n.optional(), w: n.optional(), h: n.optional(), z: n.optional(),
  c: int(31).nullable().optional(), l: int(3).nullable().optional(), s: int(5).nullable().optional(), d: int(3).nullable().optional(),
  txt: z.string().max(5000).nullable().optional(), fs: size.nullable().optional(), al: int(2).nullable().optional(), p: z.string().max(24000).regex(/^[0-9A-Za-z_-]*$/).nullable().optional(),
  a: end.nullable().optional(), b: end.nullable().optional(), e: int(3).nullable().optional(), v: n.nullable().optional(),
  f: z.string().regex(ID_RE).nullable().optional(), r: z.string().regex(ID_RE).nullable().optional(), g: key.nullable().optional(), o: int(1).nullable().optional(), u: z.string().regex(ID_RE).nullable().optional(),
});
export type Set = z.infer<typeof ITEM>;

export const itemsOf = (db: Db, page: string): Item[] => db.list("tile", `WHERE pageId=?`, page).flatMap((t) => t.items);
/** Lays changes on a canvas. Two people may change the same thing at once: each field keeps what was written last. */
export function edit(db: Db, page: Page, set: Set[], del: string[]): Item[] {
  const tiles = new Map<number, Tile>(), dirty = new globalThis.Set<number>(), made = new globalThis.Set<number>();
  // A small change reads only the parcels it is about.
  const want = new globalThis.Set([...set.map((x) => parcel(x.i)), ...del.map(parcel)]), few = want.size <= 24;
  for (const t of few ? [...want].flatMap((k) => db.list("tile", `WHERE pageId=? AND n=?`, page.id, k)) : db.list("tile", `WHERE pageId=?`, page.id)) tiles.set(t.n, t);
  let more = 0;
  for (const i of del) { const t = tiles.get(parcel(i)); if (!t) continue; const l = t.items.filter((x) => x.i !== i); if (l.length !== t.items.length) { more -= 1; t.items = l; dirty.add(t.n); } }
  const touched: Item[] = [];
  for (const s of set) {
    const k = parcel(s.i); let t = tiles.get(k);
    const at = t ? t.items.findIndex((x) => x.i === s.i) : -1;
    if (at < 0) {
      // Changed after somebody else took it away: it stays away.
      if (!s.t) continue;
      if ([s.x, s.y, s.w, s.h].some((v) => v === undefined)) throw new Err(400, "invalid", "A new thing needs a place and a size");
      if (!t) { t = { id: newId(), pageId: page.id, n: k, items: [] }; tiles.set(k, t); made.add(k); }
      const v = clean({ z: 0, ...s }); t.items = [...t.items, v]; touched.push(v); more++;
    } else {
      const { t: _, ...rest } = s, v = clean({ ...t!.items[at], ...rest });
      if (JSON.stringify(v) === JSON.stringify(t!.items[at])) continue;
      t!.items = t!.items.map((x, j) => (j === at ? v : x)); touched.push(v);
    }
    dirty.add(k);
  }
  if (more > 0 && db.one<{ n: number }>(`SELECT COALESCE(SUM(json_array_length(items)),0) n FROM tile WHERE pageId=?`, page.id)!.n + more > MAX_ITEMS) throw new Err(409, "too_many", `A canvas holds ${MAX_ITEMS} things`);
  for (const k of dirty) { const t = tiles.get(k)!; if (JSON.stringify(t.items).length > MOST) throw new Err(413, "too_large", "This part of the canvas is too full"); if (made.has(k)) db.put("tile", t); else db.patch("tile", { ...t, items: null! }, { items: t.items }); }
  return touched;
}
const clean = (x: Record<string, unknown>) => Object.fromEntries(Object.entries(x).filter(([, v]) => v !== null && v !== undefined && v !== "")) as unknown as Item;
/** Its words, for the search and for agents: what is higher comes first. */
export const wordsOf = (l: Item[]) => l.filter((x) => x.txt).sort((a, b) => a.y - b.y || a.x - b.x).map((x) => x.txt).join("\n");
