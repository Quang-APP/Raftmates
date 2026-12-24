/**
 * Two people write in the same text at once. Each sends what they had and what they made of it; this lays both changes over each other,
 * and never drops a word someone wrote. app/core/src/merge.rs does the same, and tests/merge.json holds both to it.
 */
type Edit = { s: number; e: number; t: string };
const WORD = /[\p{L}\p{N}\p{M}_]+|\r?\n|[\s\S]/gu;

/** The shortest way from a to b as steps over whole pieces, or null when they have too little in common to be worth it. */
function walk(a: string[], b: string[], cap: number): [number, number, number, number][] | null {
  const n = a.length, m = b.length, max = Math.min(n + m, cap), off = max + 1, v = new Int32Array(2 * max + 3), trace: Int32Array[] = [];
  let found = -1;
  for (let d = 0; d <= max && found < 0; d++) {
    trace.push(v.slice(off - d - 1, off + d + 2));
    for (let k = -d; k <= d; k += 2) {
      let x = k === -d || (k !== d && v[off + k - 1] < v[off + k + 1]) ? v[off + k + 1] : v[off + k - 1] + 1, y = x - k;
      while (x < n && y < m && a[x] === b[y]) { x++; y++; }
      v[off + k] = x;
      if (x >= n && y >= m) { found = d; break; }
    }
  }
  if (found < 0) return null;
  const same: [number, number][] = [];
  let x = n, y = m;
  for (let d = found; d >= 0; d--) {
    const t = trace[d], at = (k: number) => t[k + d + 1], k = x - y;
    const pk = d === 0 ? 0 : k === -d || (k !== d && at(k - 1) < at(k + 1)) ? k + 1 : k - 1, px = d === 0 ? 0 : at(pk), py = px - pk;
    while (x > px && y > py && x > 0 && y > 0 && a[x - 1] === b[y - 1]) { same.push([--x, --y]); }
    x = px; y = py;
  }
  same.reverse();
  const out: [number, number, number, number][] = [];
  let i = 0, j = 0;
  for (const [p, q] of [...same, [n, m] as [number, number]]) { if (p > i || q > j) out.push([i, p, j, q]); i = p + 1; j = q + 1; }
  return out;
}
/** Takes off what both begin and end with, never through the middle of a character. */
function trim(a: string, b: string): [number, number] {
  const max = Math.min(a.length, b.length), low = (s: string, i: number) => { const c = s.charCodeAt(i); return c >= 0xdc00 && c < 0xe000; };
  let p = 0, q = 0;
  while (p < max && a[p] === b[p]) p++;
  while (p > 0 && (low(a, p) || low(b, p))) p--;
  while (q < max - p && a[a.length - 1 - q] === b[b.length - 1 - q]) q++;
  while (q > 0 && (low(a, a.length - q) || low(b, b.length - q))) q--;
  return [p, q];
}
export function diff(a: string, b: string): Edit[] {
  const out: Edit[] = [];
  const go = (s: number, x: string, y: string, level: number) => {
    const [p, q] = trim(x, y);
    s += p; x = x.slice(p, x.length - q); y = y.slice(p, y.length - q);
    if (!x && !y) return;
    if (!x || !y || level === 3) { out.push({ s, e: s + x.length, t: y }); return; }
    const cut = (z: string) => (level === 0 ? z.match(/[^\n]*\n|[^\n]+$/g) : level === 1 ? z.match(WORD) : [...z]) ?? [], u = cut(x), v = cut(y), w = walk(u, v, [2000, 600, 300][level]);
    if (!w) { out.push({ s, e: s + x.length, t: y }); return; }
    const at = (l: string[]) => { const r = [0]; for (const z of l) r.push(r[r.length - 1] + z.length); return r; }, pu = at(u), pv = at(v);
    for (const [i, i2, j, j2] of w) go(s + pu[i], x.slice(pu[i], pu[i2]), y.slice(pv[j], pv[j2]), level + 1);
  };
  go(0, a, b, 0);
  return out;
}
const letter = (c: string | undefined) => !!c && /[\p{L}\p{N}]/u.test(c);
/** Where changes meet: what either took out is gone, and what either put in is there, the first one's before the other's. */
function both(base: string, one: Edit[], two: Edit[], s: number, e: number): string {
  const all = [...one, ...two], at = [...new Set([s, e, ...all.flatMap((x) => [x.s, x.e])])].sort((x, y) => x - y);
  let out = "";
  at.forEach((p, n) => {
    const x = one.find((k) => k.s === p && k.t), y = two.find((k) => k.s === p && k.t);
    if (x && y) out += x.t.startsWith(y.t) ? x.t : y.t.startsWith(x.t) ? y.t : x.t + (x.s < x.e && y.s < y.e && letter(x.t.at(-1)) && letter(y.t[0]) ? " " : "") + y.t;
    else out += (x ?? y)?.t ?? "";
    if (n + 1 < at.length && !all.some((k) => k.s <= p && k.e >= at[n + 1])) out += base.slice(p, at[n + 1]);
  });
  return out;
}
/** `first` is what is there already, `then` is what comes on top. */
export function merge(base: string, first: string, then: string): string {
  if (first === base || first === then) return then;
  if (then === base) return first;
  const a = diff(base, first), b = diff(base, then);
  let out = "", pos = 0, i = 0, j = 0;
  const hit = (x: Edit, s: number, e: number) => (x.s < e && s < x.e) || (x.s === s && x.e === e) || (x.s === x.e && x.s > s && x.s < e) || (s === e && s > x.s && s < x.e);
  while (i < a.length || j < b.length) {
    // The one that comes first in the text; at the same place a pure insertion goes before a change.
    const left = j >= b.length || (i < a.length && (a[i].s < b[j].s || (a[i].s === b[j].s && a[i].e <= b[j].e)));
    const [k, l] = [i, j];
    let { s, e } = left ? a[i++] : b[j++];
    for (let more = true; more; ) {
      more = false;
      if (i < a.length && hit(a[i], s, e)) { e = Math.max(e, a[i].e); i++; more = true; }
      if (j < b.length && hit(b[j], s, e)) { e = Math.max(e, b[j].e); j++; more = true; }
    }
    out += base.slice(pos, s);
    const one = a.slice(k, i), two = b.slice(l, j);
    const made = (l: Edit[]) => { let r = "", p = s; for (const x of l) { r += base.slice(p, x.s) + x.t; p = x.e; } return r + base.slice(p, e); };
    const gone = (l: Edit[]) => l.length === 1 && !l[0].t && l[0].s === s && l[0].e === e && (e - s > 24 || base.slice(s, e).includes("\n"));
    // A line that one takes out while the other is writing in it stays.
    if (!one.length || (gone(one) && two.length)) out += made(two); else if (!two.length || gone(two)) out += made(one);
    else out += both(base, one, two, s, e);
    pos = e;
  }
  return out + base.slice(pos);
}
