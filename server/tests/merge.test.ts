import { expect, test } from "vitest";
import { diff, merge } from "../src/shared/merge";
import cases from "./merge.json";

test("both changes stay", () => { for (const c of cases) expect(merge(c.base, c.first, c.then), c.name).toBe(c.out); });
test("a difference rebuilds the other text, whatever the texts are", () => {
  let seed = 7;
  const r = (n: number) => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed % n; }, bits = ["bè", "cá", " ", "\n", "🐟", "neo", "- ", "é", "."], some = (n: number) => Array.from({ length: r(n) }, () => bits[r(bits.length)]).join("");
  for (let i = 0; i < 3000; i++) {
    const a = some(30), chars = [...a], n = r(4);
    for (let k = 0; k < n; k++) chars.splice(r(chars.length + 1), r(4), some(5));
    const b = r(5) ? chars.join("") : some(30);
    let back = "", p = 0;
    for (const e of diff(a, b)) { expect(e.s).toBeGreaterThanOrEqual(p); back += a.slice(p, e.s) + e.t; p = e.e; }
    expect(back + a.slice(p)).toBe(b);
    expect(merge(a, a, b)).toBe(b); expect(merge(a, b, a)).toBe(b); expect(merge(a, b, b)).toBe(b);
    // No half characters, and everything the second person added is still there.
    const c = some(12), m = merge(a, b, a + c);
    expect(m.isWellFormed()).toBe(true);
    if (!b.endsWith(c)) expect(m.length).toBeGreaterThanOrEqual(c.length);
  }
});
test("a long text is merged quickly", () => {
  const base = Array.from({ length: 4000 }, (_, i) => `dòng ${i} của trang tài liệu`).join("\n"), a = base.replace("dòng 5 ", "DÒNG 5 ").replace("dòng 3000 ", "x "), b = base.split("\n").filter((_, i) => i % 90).join("\n"), t = Date.now();
  const m = merge(base, a, b);
  expect(m).toContain("DÒNG 5 "); expect(m).toContain("x của trang"); expect(m).not.toContain("dòng 90 ");
  expect(Date.now() - t).toBeLessThan(600);
});
