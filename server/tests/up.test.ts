import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";

/** up.sh for real, with real git, a bare folder in place of GitHub, and stand-ins for gh and cf that note what they were asked to do. */
function place(o: { cf?: "in" | "out" | "refused"; gh?: boolean; secret?: boolean; apps?: boolean } = {}) {
  const top = mkdtempSync(join(tmpdir(), "up-")), root = join(top, "be"), bin = join(top, "bin"), log = join(top, "log"), hub = join(top, "hub.git");
  mkdirSync(join(root, "server/scripts"), { recursive: true }); mkdirSync(bin);
  for (const f of ["up.sh", ".gitignore"]) cpSync(join("..", f), join(root, f));
  cpSync("scripts/up.mjs", join(root, "server/scripts/up.mjs")); writeFileSync(join(root, "server/a.txt"), "a"); writeFileSync(log, "");
  mkdirSync(join(root, "app")); writeFileSync(join(root, "app/Cargo.toml"), 'version = "1.0.0"\n');
  if (o.apps !== false) { mkdirSync(join(root, "server/site/download"), { recursive: true }); for (const [n, d] of apps("1.0.0")) writeFileSync(join(root, "server/site/download", n), d); }
  spawnSync("git", ["init", "-q", "--bare", "-b", "main", hub]);
  const note = `require("fs").appendFileSync(${JSON.stringify(log)}, JSON.stringify([NAME, ...process.argv.slice(2)]) + "\\n");`;
  if (o.gh !== false) writeFileSync(join(bin, "gh"), `#!${process.execPath}\n${note.replace("NAME", '"gh"')} const a = process.argv.slice(2).join(" "), { execFileSync: x } = require("child_process");
if (a.startsWith("api user")) console.log(JSON.stringify({ login: "ban-thu", id: 7, name: "Bạn Thử" }));
if (a.startsWith("repo view")) { if (!a.includes("da-co")) process.exit(1); console.log(JSON.stringify({ url: ${JSON.stringify(hub)}, isPrivate: true })); }
if (a.startsWith("repo create")) { x("git", ["remote", "add", "origin", ${JSON.stringify(hub)}]); x("git", ["push", "-q", "-u", "origin", "main"]); }`), chmodSync(join(bin, "gh"), 0o755);
  writeFileSync(join(top, "cf.cjs"), `${note.replace("NAME", '"cf"')} const a = process.argv.slice(2).join(" "), fs = require("fs"), st = ${JSON.stringify(join(top, "in"))};
if (a === "auth whoami") console.log(JSON.stringify({ authenticated: ${o.cf !== "out"} || fs.existsSync(st) }) + "\\n→ something for agents {x}");
if (a === "auth login") fs.writeFileSync(st, "");
if (a === "deploy") { if (${o.cf === "refused"}) process.exit(1); fs.existsSync("setup-key.txt") || fs.writeFileSync("setup-key.txt", "ghi chú\\n\\nKHOA-BI-MAT-1234\\n"); fs.appendFileSync(process.env.WRANGLER_OUTPUT_FILE_PATH, JSON.stringify({ type: "deploy", targets: ["https://raftmates.nhom.workers.dev"] }) + "\\n"); }`);
  const path = o.gh === false ? bin + ":" + onlyGit(top) : bin + ":" + process.env.PATH;
  const go = (answers: string[], args: string[] = [], from = root) => new Promise<{ code: number; out: string; calls: string[][] }>((ok) => {
    writeFileSync(log, "");
    const c = spawn(process.execPath, [join(from, "server/scripts/up.mjs"), ...args], { cwd: top, env: { PATH: path, HOME: top, RAFTMATES_CF: join(top, "cf.cjs"), GIT_CONFIG_NOSYSTEM: "1" } });
    let out = "", n = 0; const more = (d: Buffer) => { out += d; const asked = (out.match(/(\[C\/k\]|\[c\/K\]|raftmates\):) /g) ?? []).length; while (n < asked) { const a = answers[n++]; if (a === undefined) c.stdin.end(); else c.stdin.write(a + "\n"); } };
    c.stdout.on("data", more); c.stderr.on("data", more);
    c.on("exit", (code) => ok({ code: code ?? -1, out, calls: readFileSync(log, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l)) }));
  });
  return { root, hub, go, files: () => spawnSync("git", ["--git-dir", hub, "ls-tree", "-r", "--name-only", "main"], { encoding: "utf8" }).stdout.split("\n").filter(Boolean) };
}
/** Stand-ins for the two installers of a version and the file that tells of them. */
const apps = (v: string): [string, Buffer][] => { const w = Buffer.from([0x4d, 0x5a, 0, 0xff, 0x0d, 0x0a, ...Buffer.from(v)]), l = Buffer.from([0x1f, 0x8b, 0x0a, 0x80, ...Buffer.from(v + v)]); const entry=(file:string,bytes:Buffer)=>({file,size:bytes.length,...(v==="1.0.0"?{}:{sha256:createHash("sha256").update(bytes).digest("hex")})}); return [["Raftmates-Setup.exe", w], ["raftmates-linux-x86_64.tar.gz", l], ["latest.json", Buffer.from(JSON.stringify({ version: v, windows: entry("Raftmates-Setup.exe",w), linux: entry("raftmates-linux-x86_64.tar.gz",l) }))]]; };
function onlyGit(top: string) { const d = join(top, "git-only"); mkdirSync(d); const g = ["/usr/bin/git", "/usr/local/bin/git", "/opt/homebrew/bin/git"].find((p) => existsSync(p)); writeFileSync(join(d, "git"), `#!/bin/sh\nexec ${g} "$@"\n`); chmodSync(join(d, "git"), 0o755); return d; }

test("everything the first time, then an update", async () => {
  const p = place({ cf: "out" });
  const r = await p.go(["", "", "", ""]);
  expect(r.code, r.out).toBe(0);
  expect(r.calls.find((c) => c[1] === "repo" && c[2] === "create")).toEqual(expect.arrayContaining(["ban-thu/raftmates", "--private"]));
  expect(r.calls.some((c) => c.join(" ") === "cf auth login")).toBe(true);
  expect(r.out).toContain("https://raftmates.nhom.workers.dev/setup#KHOA-BI-MAT-1234");
  expect(p.files()).toContain("server/a.txt");
  // Again: the key is there now, and stays out of the repository.
  writeFileSync(join(p.root, "server/b.txt"), "b"); writeFileSync(join(p.root, "server/.env.local"), "TOKEN=x");
  const again = await p.go(["", "", ""]);
  expect(again.code, again.out).toBe(0);
  expect(again.out).not.toContain("KHOA-BI-MAT"); expect(again.calls.some((c) => c[1] === "repo")).toBe(false);
  expect(p.files()).toContain("server/b.txt"); for (const f of p.files()) expect(f).not.toMatch(/setup-key|\.env/);
}, 60000);
test("nothing leaves the computer without a yes", async () => {
  const p = place();
  const r = await p.go(["c", "", "k", "k"]);
  expect(r.code, r.out).toBe(0); expect(r.calls.some((c) => c[2] === "create" || c[1] === "deploy")).toBe(false); expect(p.files()).toEqual([]);
  const q = await p.go(["k", "k"]); expect(q.code, q.out).toBe(0); expect(q.calls.some((c) => c[0] === "gh" || c[1] === "deploy")).toBe(false);
  const x = await p.go([]); expect(x.code).toBe(130); expect(x.calls).toEqual([]);
}, 60000);
test("without gh it can go on, and a refused deploy says so", async () => {
  const p = place({ gh: false, cf: "refused" });
  const r = await p.go(["", "", ""]);
  expect(r.code).toBe(1); expect(r.out).toContain("cli.github.com"); expect(r.out).toContain("không bị ảnh hưởng"); expect(r.out).not.toContain("setup#");
  const only = place(), o = await only.go([""], ["--no-github"]); expect(o.code, o.out).toBe(0); expect(o.calls.some((c) => c[0] === "gh")).toBe(false); expect(existsSync(join(only.root, ".git"))).toBe(false);
}, 60000);
test("a name can be chosen, and another project is never written over", async () => {
  const p = place(), r = await p.go(["", "ten moi", "ten-moi", "", ""]); expect(r.code, r.out).toBe(0); expect(r.calls.find((c) => c[2] === "create")).toContain("ban-thu/ten-moi");
  const q = place(), other = join(q.root, "../other"), g = (...a: string[]) => spawnSync("git", ["-C", other, "-c", "user.name=x", "-c", "user.email=x@example.invalid", ...a]);
  mkdirSync(other); g("init", "-q", "-b", "main"); writeFileSync(join(other, "khac.txt"), "x"); g("add", "-A"); g("commit", "-qm", "khac"); g("push", "-q", q.hub, "main");
  const x = await q.go(["", "da-co", "", ""]); expect(x.code, x.out).toBe(1); expect(x.out).toContain("dự án khác"); expect(q.files()).toEqual(["khac.txt"]); expect(x.calls.some((c) => c[1] === "deploy")).toBe(false);
}, 60000);
test("a later archive keeps what was changed on GitHub since", async () => {
  const p = place(); let r = await p.go(["", "", "", ""]); expect(r.code, r.out).toBe(0);
  // The next version: the same history with one more commit, in a new folder that knows nothing of GitHub.
  const next = join(p.root, "../be2"), mine = join(p.root, "../mine"), g = (d: string, ...a: string[]) => { const x = spawnSync("git", ["-C", d, "-c", "user.name=x", "-c", "user.email=x@example.invalid", ...a], { encoding: "utf8" }); expect(x.status, a.join(" ") + x.stderr).toBe(0); return x.stdout; };
  g(".", "clone", "-q", p.hub, next); g(next, "remote", "remove", "origin"); writeFileSync(join(next, "server/new.txt"), "bản mới"); writeFileSync(join(next, "server/a.txt"), "a"); g(next, "add", "-A"); g(next, "commit", "-qm", "1.1");
  g(".", "clone", "-q", p.hub, mine); writeFileSync(join(mine, "server/mine.txt"), "của mình"); g(mine, "add", "-A"); g(mine, "commit", "-qm", "mine"); g(mine, "push", "-q", "origin", "main");
  r = await p.go(["", "da-co", "", "", ""], [], next); expect(r.code, r.out).toBe(0);
  expect(p.files()).toEqual(expect.arrayContaining(["server/new.txt", "server/mine.txt"])); expect(existsSync(join(next, "server/mine.txt")), "deployed with it").toBe(true);
  // Both changed the same line: main stays, the new version goes on a branch, and nothing is deployed.
  g(mine, "pull", "-q"); writeFileSync(join(mine, "server/a.txt"), "của mình"); g(mine, "commit", "-qam", "mine 2"); g(mine, "push", "-q", "origin", "main");
  writeFileSync(join(next, "server/a.txt"), "bản mới"); const before = g(mine, "rev-parse", "HEAD");
  r = await p.go(["", "", ""], [], next); expect(r.code, r.out).toBe(1); expect(r.out).toContain("server/a.txt"); expect(r.calls.some((c) => c[1] === "deploy")).toBe(false);
  expect(spawnSync("git", ["--git-dir", p.hub, "rev-parse", "main"], { encoding: "utf8" }).stdout).toBe(before); expect(spawnSync("git", ["--git-dir", p.hub, "branch"], { encoding: "utf8" }).stdout).toContain("ban-moi-");
}, 60000);
test("an update file is found, merged, pushed and deployed", async () => {
  const p = place(), top = join(p.root, ".."); let r = await p.go(["", "", "", ""]); expect(r.code, r.out).toBe(0);
  const g = (d: string, ...a: string[]) => { const x = spawnSync("git", ["-C", d, "-c", "user.name=x", "-c", "user.email=x@example.invalid", ...a], { encoding: "utf8" }); expect(x.status, a.join(" ") + x.stderr).toBe(0); return x.stdout.trim(); };
  const base = g(p.root, "rev-parse", "HEAD"), made = join(top, "made"); g(".", "clone", "-q", p.root, made); mkdirSync(join(top, "Downloads"));
  const next = (v: string, file: string, text: string, name = `raftmates-${v}.bundle`) => { writeFileSync(join(made, "app/Cargo.toml"), `version = "${v}"\n`); writeFileSync(join(made, file), text); g(made, "add", "-A"); g(made, "commit", "-qm", v); g(made, "bundle", "create", "-q", join(top, "Downloads", name), `${base}..main`); };
  next("1.0.1", "server/one.txt", "1"); next("1.0.2", "server/two.txt", "2", "raftmates-1.0.2 (1).bundle"); writeFileSync(join(top, "Downloads/raftmates-0.9.0.bundle"), "old");
  // Changed here since, and not committed: it stays, and goes along.
  writeFileSync(join(p.root, "server/mine.txt"), "của mình");
  r = await p.go(["", "", "", ""]); expect(r.code, r.out).toBe(0); expect(r.out).toContain("Đã gộp bản 1.0.2");
  expect(p.files()).toEqual(expect.arrayContaining(["server/one.txt", "server/two.txt", "server/mine.txt"])); expect(r.calls.some((c) => c[0] === "cf" && c[1] === "deploy")).toBe(true);
  // Once is enough.
  r = await p.go(["", "", ""]); expect(r.code, r.out).toBe(0); expect(r.out).not.toContain("Bản mới của mã nguồn");
  // The same file changed on both sides: nothing here is touched, nothing leaves.
  writeFileSync(join(p.root, "server/one.txt"), "của mình"); next("1.0.3", "server/one.txt", "của bản mới");
  r = await p.go([""]); expect(r.code, r.out).toBe(1); expect(r.out).toContain("server/one.txt"); expect(r.out).toContain("ban-1.0.3"); expect(r.calls.some((c) => c[1] === "deploy")).toBe(false);
  expect(readFileSync(join(p.root, "server/one.txt"), "utf8")).toBe("của mình"); expect(g(p.root, "status", "--porcelain")).toBe("");
}, 60000);
test("--yes asks nothing, and a broken update file changes nothing", async () => {
  const p = place(), bad = join(p.root, "../x.bundle"); let r = await p.go([], ["--yes"]); expect(r.code, r.out).toBe(0); expect(r.calls.some((c) => c[1] === "deploy")).toBe(true); expect(p.files()).toContain("server/a.txt");
  writeFileSync(bad, "not a bundle"); r = await p.go([], ["--yes", bad]); expect(r.code).toBe(1); expect(r.out).toContain("không dùng được"); expect(r.calls).toEqual([]);
}, 60000);
test("installers come along in the update file, outside of git, and an older up.mjs is enough to bring them", async () => {
  const p = place(), top = join(p.root, ".."), g = (d: string, a: string[], input?: Buffer) => { const x = spawnSync("git", ["-C", d, "-c", "user.name=x", "-c", "user.email=x@example.invalid", ...a], { input }); expect(x.status, a.join(" ") + x.stderr).toBe(0); return x.stdout.toString().trim(); };
  // As in 1.0.x: the installers are committed, and up.mjs knows nothing of others.
  const now = readFileSync("scripts/up.mjs", "utf8"), old = now.replace("const apps = installers();", "const apps = version(join(root, \"app/Cargo.toml\"));"); expect(old).not.toBe(now);
  writeFileSync(join(p.root, ".gitignore"), "node_modules\nsetup-key.txt\n*.bundle\n"); writeFileSync(join(p.root, "server/scripts/up.mjs"), old);
  let r = await p.go(["", "", "", ""]); expect(r.code, r.out).toBe(0); expect(p.files()).toContain("server/site/download/Raftmates-Setup.exe");
  const base = g(p.root, ["rev-parse", "HEAD"]), made = join(top, "made"), dir = join(p.root, "server/site/download"); g(".", ["clone", "-q", p.root, made]); mkdirSync(join(top, "elsewhere")); mkdirSync(join(top, "Downloads"));
  const next = (v: string, to: string, corrupt = false) => {
    g(made, ["rm", "-rq", "--cached", "--ignore-unmatch", "server/site/download"]); cpSync("../.gitignore", join(made, ".gitignore")); writeFileSync(join(made, "server/scripts/up.mjs"), now); writeFileSync(join(made, "app/Cargo.toml"), `version = "${v}"\n`); g(made, ["add", "-A"]); g(made, ["commit", "-qm", v]);
    const rows=apps(v); if(corrupt) { const bad=JSON.parse(rows[2][1].toString()); bad.linux.sha256="00".repeat(32); rows[2][1]=Buffer.from(JSON.stringify(bad)); }
    const tree = rows.map(([n, d]) => `100644 blob ${g(made, ["hash-object", "-w", "--stdin"], d)}\t${n}`).sort((a, b) => (a.split("\t")[1] < b.split("\t")[1] ? -1 : 1)).join("\n") + "\n", c = g(made, ["commit-tree", g(made, ["mktree"], Buffer.from(tree)), "-m", v]);
    g(made, ["update-ref", "refs/installers/" + v, c]); g(made, ["bundle", "create", "-q", join(top, to), `${base}..main`, "refs/installers/" + v]);
  };
  const whole = (v: string) => { for (const [n, d] of apps(v)) expect(readFileSync(join(dir, n)).equals(d), n + " of " + v).toBe(true); };
  // The file lies where nobody would look, and only its name was given to the old one.
  next("1.1.0", "elsewhere/raftmates-1.1.0.bundle"); r = await p.go(["", "", "", ""], [join(top, "elsewhere/raftmates-1.1.0.bundle")]); expect(r.code, r.out).toBe(0); expect(r.out).toContain("Đã gộp bản 1.1.0"); expect(r.out).toContain("Đã lấy bộ cài 1.1.0"); whole("1.1.0");
  expect(p.files().some((f) => f.includes("download"))).toBe(false); expect(p.files()).toContain("server/scripts/up.mjs"); expect(g(p.root, ["status", "--porcelain"])).toBe(""); expect(g(p.root, ["for-each-ref", "refs/raftmates/installers"])).toBe(""); expect(r.calls.some((c) => c[0] === "cf" && c[1] === "deploy")).toBe(true);
  // From now on by itself, found in the downloads folder.
  next("1.2.0", "Downloads/raftmates-1.2.0.bundle"); r = await p.go(["", "", "", ""]); expect(r.code, r.out).toBe(0); whole("1.2.0");
  // One got lost or cut off: it is put back.
  writeFileSync(join(dir, "Raftmates-Setup.exe"), "x"); r = await p.go(["k", ""]); expect(r.code, r.out).toBe(0); whole("1.2.0");
  // A correct-size but tampered hash in a newer bundle must not replace old installers or deploy.
  next("1.3.0","Downloads/raftmates-1.3.0.bundle",true);
  r = await p.go([],["--yes","--no-github","--no-deploy",join(top,"Downloads/raftmates-1.3.0.bundle")]);
  expect(r.code,r.out).toBe(1);expect(r.out).toContain("mã kiểm tra không khớp");whole("1.2.0");
  expect(r.calls.some(c=>c[1]==="deploy")).toBe(false);
}, 60000);
test("a copy without installers does not take the download away unasked", async () => {
  const p = place({ apps: false }); let r = await p.go([], ["--yes"]); expect(r.code, r.out).toBe(1); expect(r.out).toContain("thiếu bộ cài"); expect(r.out).toContain("raftmates-1.0.0.bundle"); expect(r.calls.some((c) => c[1] === "deploy")).toBe(false);
  r = await p.go(["k", ""]); expect(r.code, r.out).toBe(0); expect(r.calls.some((c) => c[1] === "deploy")).toBe(false);
  r = await p.go(["k", "c", ""]); expect(r.code, r.out).toBe(0); expect(r.calls.some((c) => c[1] === "deploy")).toBe(true);
}, 60000);
