// Puts the code on GitHub (if wanted) and the server on Cloudflare. Started by up.sh or up.cmd; safe to run again for every update.
// It never asks for a password or token: GitHub's and Cloudflare's own tools sign in, each in the browser.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { createInterface } from "node:readline/promises";
import { fileURLToPath } from "node:url";

const server = join(dirname(fileURLToPath(import.meta.url)), ".."), root = join(server, ".."), win = process.platform === "win32";
const args = process.argv.slice(2), flag = (n) => args.includes(n);
if (flag("--help")) { console.log("up.sh [file cập nhật] [--yes] [--no-github] [--no-deploy]\n\n  file cập nhật  raftmates-….bundle; không ghi thì tự tìm trong thư mục này và thư mục Tải xuống\n  --yes          đồng ý mọi bước, không hỏi\n  --no-github    bỏ qua GitHub\n  --no-deploy    chỉ đẩy mã nguồn, không deploy"); process.exit(0); }
const paint = (c, s) => (process.stdout.isTTY ? `\x1b[${c}m${s}\x1b[0m` : s), say = (s = "") => console.log(s), good = (s) => say(paint("32", "✓ ") + s), head = (s) => say("\n" + paint("1", s));
const stop = (s) => { console.error("\n" + paint("31", "Dừng lại: ") + s + "\n"); process.exit(1); };
const run = (cmd, a, o = {}) => spawnSync(cmd, a, { cwd: o.cwd ?? root, encoding: "utf8", stdio: o.show ? "inherit" : ["ignore", "pipe", "pipe"], env: { ...process.env, ...o.env }, shell: o.shell ?? false });
const has = (cmd) => run(cmd, ["--version"]).status === 0;
const git = (...a) => run("git", a), must = (r, what) => { if (r.status !== 0) stop(what + (r.stderr ? "\n" + r.stderr.trim() : "")); return (r.stdout ?? "").trim(); };
const lines = createInterface({ input: process.stdin, output: process.stdout });
lines.on("close", () => { if (!done) { say("\nĐã dừng. Chưa làm gì thêm."); process.exit(130); } });
let done = false;
const ask = async (q, yes) => { if (flag("--yes") || flag("-y")) { say(`${q} có`); return true; } for (;;) { const a = (await lines.question(`${q} ${yes ? "[C/k]" : "[c/K]"} `)).trim().toLowerCase(); if (!a) return yes; if (/^(c|co|có|y|yes)$/.test(a)) return true; if (/^(k|ko|không|khong|n|no)$/.test(a)) return false; } };

// ---- what this computer has
const [a, b] = process.versions.node.split(".").map(Number);
if (a < 22 || (a === 22 && b < 19)) stop(`cần Node.js 22.19 trở lên, máy đang có ${process.versions.node}. Tải bản LTS ở https://nodejs.org rồi chạy lại.`);
head("Raftmates: đưa máy chủ của nhóm lên Cloudflare");
say("Lần lượt từng bước, bước nào thay đổi gì bên ngoài máy bạn đều hỏi trước:");
if (!flag("--no-github")) say("  1. Đẩy mã nguồn lên một repo GitHub riêng tư (bỏ qua được)");
if (!flag("--no-deploy")) say(`  ${flag("--no-github") ? 1 : 2}. Deploy máy chủ lên tài khoản Cloudflare của bạn, bằng lệnh cf`);

// ---- a new version of the code, as one file
const given = args.find((x) => !x.startsWith("-"));
// The step before this one may have been an older up.mjs, which says nothing of the file it merged. git remembers it.
let merged = null; try { merged = /^\S+\t.*\bof (.+\.bundle)$/m.exec(readFileSync(join(root, ".git/FETCH_HEAD"), "utf8"))?.[1] ?? null; } catch { /* nothing was ever fetched */ }
if (!flag("--updated")) await update();
const apps = installers();
async function update() {
  const now = version(join(root, "app/Cargo.toml")), file = given ? place(given) : newest(now);
  if (!file) return;
  if (!existsSync(file)) stop(`không thấy file ${file}`);
  if (!existsSync(join(root, ".git"))) stop("thư mục này không còn lịch sử git nên không gộp được. Tải bản .zip đầy đủ rồi giải nén vào thư mục mới.");
  head("Bản mới của mã nguồn");
  if (git("bundle", "verify", "-q", file).status !== 0) stop(`${file} không dùng được cho thư mục này. Tải lại file, hoặc tải bản .zip đầy đủ.`);
  must(git("fetch", "-q", file, "+refs/heads/main:refs/raftmates/new"), "không đọc được file cập nhật.");
  const next = version(git("show", "refs/raftmates/new:app/Cargo.toml").stdout, true);
  if (git("merge-base", "--is-ancestor", "refs/raftmates/new", "HEAD").status === 0) return good(`Thư mục này đã có bản ${next}`);
  if (!(await ask(`Gộp bản ${next} vào mã nguồn ở đây (đang là ${now})? Chỗ bạn đã sửa được giữ lại.`, true))) return say("Chưa gộp.");
  save();
  const merged = git("merge", "--no-edit", "-m", `Raftmates ${next}`, "refs/raftmates/new");
  if (merged.status !== 0) {
    const l = git("diff", "--name-only", "--diff-filter=U").stdout.trim().split("\n").filter(Boolean), side = `ban-${next}`;
    git("merge", "--abort"); git("branch", "-f", side, "refs/raftmates/new");
    if (!l.length) stop("git không gộp được:\n" + (merged.stderr + merged.stdout).trim());
    stop(`bạn và bản mới cùng sửa ${l.length} file nên cần một người chọn:\n${l.slice(0, 12).map((f) => "  " + f).join("\n")}\n\nMã nguồn của bạn giữ nguyên, chưa đẩy và chưa deploy gì. Bản mới nằm ở nhánh ${side}:\n  git merge ${side}\nSửa các file trên, commit, rồi chạy lại. Mở Claude Code trong thư mục này và nhờ gộp nhánh ${side} cũng được.`);
  }
  good(`Đã gộp bản ${next}`);
  // This file may have changed as well, so the new one goes on.
  done = true; lines.close();
  process.exit(spawnSync(process.execPath, [fileURLToPath(import.meta.url), ...args.filter((x) => x !== given), "--updated"], { cwd: process.cwd(), stdio: "inherit" }).status ?? 1);
}
function version(x, text) { try { return /^version = "(.+)"/m.exec(text ? x : readFileSync(x, "utf8"))?.[1] ?? "?"; } catch { return "?"; } }
function place(f) { return isAbsolute(f) ? f : resolve(process.env.INIT_CWD ?? process.env.PWD ?? process.cwd(), f); }
/** The update files on this computer. Browsers add " (1)" to a second download. */
function files() {
  const own = run("xdg-user-dir", ["DOWNLOAD"]).stdout?.trim(), found = [];
  for (const d of new Set([root, join(homedir(), "Downloads"), own].filter(Boolean))) try { for (const n of readdirSync(d)) { const v = /^raftmates-(\d+\.\d+\.\d+)( ?\(\d+\))?\.bundle$/.exec(n)?.[1]; if (v) found.push([v, join(d, n)]); } } catch { /* no such folder */ }
  return found;
}
/** The latest one that is newer than what is here. */
function newest(now) {
  const num = (v) => v.split(".").map(Number), above = (x, y) => { const [p, q] = [num(x), num(y)]; for (let i = 0; i < 3; i++) if (p[i] !== q[i]) return p[i] > q[i]; return false; };
  return files().filter((f) => above(f[0], now)).sort((x, y) => (above(x[0], y[0]) ? -1 : 1))[0]?.[1];
}
/** What friends install is not in git. It comes along in the update file, on a side of its own, and is put where the deploy takes it from. Answers its version. */
function installers() {
  const want = version(join(root, "app/Cargo.toml")), dir = join(server, "site/download"), ref = "refs/raftmates/installers";
  const expected = { windows: "Raftmates-Setup.exe", linux: "raftmates-linux-x86_64.tar.gz" };
  const have = (where = dir) => {
    try {
      const l = JSON.parse(readFileSync(join(where, "latest.json"), "utf8"));
      if (!/^\d+\.\d+\.\d+$/.test(l.version) || !Object.keys(expected).some(k => l[k])) return null;
      return Object.keys(expected).every(k => {
        const row = l[k]; if (!row) return true;
        if (row.file !== expected[k] || !Number.isSafeInteger(row.size) || row.size < 1 || row.size >= 25 * 1024 * 1024) return false;
        const p=join(where,row.file);
        return statSync(p).size === row.size && (row.sha256 == null || /^[a-f\d]{64}$/i.test(row.sha256) && createHash("sha256").update(readFileSync(p)).digest("hex") === row.sha256.toLowerCase());
      }) ? l.version : null;
    } catch { return null; }
  };
  if (have() === want || !existsSync(join(root, ".git"))) return have();
  for (const f of new Set([given && place(given), merged, ...files().filter((x) => x[0] === want).map((x) => x[1])].filter((x) => x && existsSync(x)))) {
    if (git("fetch", "-q", "--no-tags", "--no-write-fetch-head", f, `+refs/installers/${want}:${ref}`).status !== 0) continue;
    mkdirSync(dir, { recursive: true });
    // latest.json comes last: it says that the others are whole.
    const l = git("ls-tree", "--name-only", ref).stdout.split("\n").filter(n => Object.values(expected).includes(n) || n === "latest.json").sort((x, y) => (x === "latest.json") - (y === "latest.json"));
    const stage = mkdtempSync(join(dir, ".raftmates-update-"));
    try {
      for (const n of l) { const at = join(stage,n), fd = openSync(at,"wx"), r = spawnSync("git", ["cat-file","blob",`${ref}:${n}`], {cwd:root,stdio:["ignore",fd,"ignore"]}); closeSync(fd); if (r.status !== 0) throw new Error("missing installer"); }
      if (have(stage) !== want) throw new Error("installer checksum/version mismatch");
      for (const n of l) renameSync(join(stage,n),join(dir,n));
    } catch { rmSync(stage,{recursive:true,force:true}); git("update-ref","-d",ref); stop("Bộ cài không hợp lệ hoặc mã kiểm tra không khớp. Tải lại file rồi chạy lại."); }
    finally { rmSync(stage,{recursive:true,force:true}); }
    git("update-ref", "-d", ref);
    if (have() === want) { good(`Đã lấy bộ cài ${want} cho Windows và Linux từ file cập nhật (nằm ngoài git)`); break; }
  }
  return have();
}
/** Commits what was changed here, without secrets. */
function save(me) {
  // This folder must be a repository of its own, not a corner of a bigger one.
  if (!existsSync(join(root, ".git"))) must(git("init", "-q", "-b", "main"), "git init không chạy được.");
  // Windows has no "may be run" mark on files; asked to look for it, git would record that every one lost it.
  if (win) git("config", "core.filemode", "false");
  must(git("add", "-A"), "git add không chạy được.");
  const kept = git("ls-files", "-z").stdout.split("\0").filter((f) => /(^|\/)(setup-key\.txt|\.env[^/]*|\.dev\.vars[^/]*|session\.json)$/.test(f));
  if (kept.length) { git("rm", "-q", "--cached", "--", ...kept); if (git("ls-files", "--", ...kept).stdout.trim()) stop("những file này có bí mật và không được đẩy lên: " + kept.join(", ")); }
  // Commits and merges need a name. Where git has none, GitHub's private address is used, for this folder only.
  if (!git("config", "user.email").stdout.trim()) {
    if (!me) try { me = JSON.parse(run("gh", ["api", "user"]).stdout); } catch { /* no gh here */ }
    git("config", "user.name", me?.name || me?.login || "Raftmates"); git("config", "user.email", me?.id ? `${me.id}+${me.login}@users.noreply.github.com` : "raftmates@example.invalid");
  }
  if (git("diff", "--cached", "--quiet").status !== 0) must(git("commit", "-q", "-m", git("rev-parse", "-q", "--verify", "HEAD").status === 0 ? "Cập nhật Raftmates" : "Raftmates: app và máy chủ"), "git commit không chạy được.");
}

// ---- GitHub
if (!flag("--no-github")) await github();
async function github() {
  head("GitHub");
  if (!(await ask("Đẩy mã nguồn lên GitHub?", true))) return say("Bỏ qua GitHub.");
  for (const [cmd, where] of [["git", "https://git-scm.com/downloads"], ["gh", "https://cli.github.com"]]) if (!has(cmd)) { say(`Máy chưa có ${cmd}. Cài ở ${where} rồi chạy lại, hoặc đi tiếp không cần GitHub.`); if (await ask("Đi tiếp, bỏ qua GitHub?", true)) return; stop(`chưa có ${cmd}.`); }
  if (run("gh", ["auth", "status", "--hostname", "github.com"]).status !== 0) {
    say("Chưa đăng nhập GitHub. Lệnh của GitHub sẽ mở trình duyệt để bạn đăng nhập.");
    if (run("gh", ["auth", "login", "--hostname", "github.com", "--git-protocol", "https", "--web"], { show: true }).status !== 0) stop("chưa đăng nhập được GitHub. Chạy lại để thử lần nữa, hoặc thêm --no-github.");
  }
  const me = JSON.parse(must(run("gh", ["api", "user"]), "GitHub không trả lời."));
  good(`Đã đăng nhập GitHub: ${me.login}`);
  run("gh", ["auth", "setup-git"]);
  save(me);
  const branch = must(git("rev-parse", "--abbrev-ref", "HEAD"), "không đọc được nhánh git."), to = git("remote", "get-url", "origin");
  if (to.status === 0) return push(branch, to.stdout.trim());
  // The app's first name, for those who have its repository already.
  const usual = run("gh", ["repo", "view", `${me.login}/be-tracker`, "--json", "url"]).status === 0 ? "be-tracker" : "raftmates";
  for (;;) {
    const name = (flag("--yes") || flag("-y") ? "" : await lines.question(`Tên repo (Enter để dùng ${usual}): `)).trim() || usual, full = `${me.login}/${name}`;
    if (!/^[\w.-]{1,90}$/.test(name)) { say("Tên chỉ gồm chữ không dấu, số, gạch nối, chấm."); continue; }
    const there = run("gh", ["repo", "view", full, "--json", "url,isPrivate"]);
    if (there.status !== 0) {
      if (!(await ask(`Tạo repo RIÊNG TƯ ${full} và đẩy mã nguồn lên?`, true))) return say("Chưa tạo repo.");
      must(run("gh", ["repo", "create", full, "--private", "--source", ".", "--remote", "origin", "--push"], { show: true }), "GitHub chưa nhận. Đọc dòng lỗi ở trên.");
      return good(`Đã đẩy lên https://github.com/${full}`);
    }
    // An archive that was unpacked into a new folder meets the repository of the last one.
    let url = `https://github.com/${full}`; try { url = JSON.parse(there.stdout).url || url; } catch { /* the usual address */ }
    if (!(await ask(`Bạn đã có repo ${full}. Cập nhật repo đó bằng bản này?`, true))) { say("Vậy chọn tên khác nhé."); continue; }
    must(git("remote", "add", "origin", url), "không gắn được repo.");
    return push(branch, url);
  }
}
/** Adds to what is on GitHub and never replaces it: other people's commits are merged in, and where that needs a person nothing is touched. */
async function push(branch, url) {
  const shown = url.replace(/\/\/[^@/]+@/, "//");
  must(run("git", ["fetch", "-q", "origin"], { show: true }), "không đọc được repo trên GitHub. Đọc dòng lỗi ở trên.");
  const theirs = `origin/${branch}`, known = git("rev-parse", "-q", "--verify", theirs).status === 0;
  if (known && git("merge-base", "--is-ancestor", theirs, "HEAD").status !== 0) {
    if (git("merge-base", theirs, "HEAD").status !== 0) stop(`${shown} đang chứa một dự án khác, không cùng gốc với bản này. Không có gì bị thay đổi. Chạy lại và chọn tên repo khác.`);
    say("Trên GitHub có thay đổi mà bản này chưa có, đang gộp vào…");
    const merged = git("merge", "--no-edit", theirs);
    if (merged.status !== 0) {
      const l = git("diff", "--name-only", "--diff-filter=U").stdout.trim().split("\n").filter(Boolean);
      git("merge", "--abort");
      if (!l.length) stop("git không gộp được:\n" + (merged.stderr + merged.stdout).trim());
      const side = "ban-moi-" + new Date().toISOString().slice(0, 10);
      say(`Hai bên cùng sửa ${l.length} chỗ nên không tự gộp được:\n${l.slice(0, 12).map((f) => "  " + f).join("\n")}`);
      if (await ask(`Đẩy bản mới lên một nhánh riêng tên ${side} để bạn tự gộp? Nhánh ${branch} giữ nguyên.`, true)) { must(run("git", ["push", "origin", `HEAD:refs/heads/${side}`], { show: true }), "chưa đẩy lên được."); good(`Đã đẩy lên nhánh ${side}`); }
      stop("chưa deploy, để thay đổi của bạn không bị mất. Gộp hai nhánh xong rồi chạy lại nhé.");
    }
    good("Đã gộp thay đổi của bạn vào bản này");
  }
  if (known && git("rev-parse", theirs).stdout === git("rev-parse", "HEAD").stdout) return good("GitHub đã có đủ, không cần đẩy gì");
  if (!(await ask(`Đẩy nhánh ${branch} lên ${shown}?`, true))) return say("Chưa đẩy lên GitHub.");
  must(run("git", ["push", "-u", "origin", branch], { show: true }), "chưa đẩy lên được. Đọc dòng lỗi ở trên.");
  good("Đã đẩy lên GitHub");
}

// ---- Cloudflare
if (!flag("--no-deploy")) await cloudflare();
async function cloudflare() {
  head("Cloudflare");
  const cfPath = process.env.RAFTMATES_CF ?? join(server, "node_modules", "cf", "bin", "cf"), quiet = { CLOUDFLARE_TELEMETRY_DISABLED: "1" };
  // The exact versions this was tested with, in this folder only.
  if (!process.env.RAFTMATES_CF) { say("Tải công cụ cf của Cloudflare vào thư mục server…"); must(run("npm", ["ci", "--omit=dev", "--no-audit", "--no-fund", "--loglevel=error"], { cwd: server, show: true, shell: win }), "npm không tải được. Kiểm tra mạng rồi chạy lại."); }
  const cf = (x, o = {}) => run(process.execPath, [cfPath, ...x], { cwd: server, ...o, env: { ...quiet, ...o.env } });
  const who = () => /"authenticated"\s*:\s*true/.test(cf(["auth", "whoami"]).stdout ?? "");
  if (!who()) {
    say("Chưa đăng nhập Cloudflare. Lệnh cf sẽ in một link và mã, rồi mở trình duyệt để bạn đăng nhập.");
    if (cf(["auth", "login"], { show: true }).status !== 0 || !who()) stop("chưa đăng nhập được Cloudflare. Chạy lại để thử lần nữa.");
  }
  good("Đã đăng nhập Cloudflare");
  // The site offers what lies in server/site/download, and nothing else.
  const code = version(join(root, "app/Cargo.toml"));
  if (!apps) {
    say(`Thư mục này chưa có bộ cài app. Deploy bây giờ thì trang của nhóm không còn chỗ tải app.\nĐể có lại: đặt file raftmates-${code}.bundle vào thư mục Tải xuống rồi chạy lại, hoặc tự build bằng app/tools/release.sh.`);
    if (flag("--yes") || flag("-y")) stop("chưa deploy vì thiếu bộ cài.");
    if (!(await ask("Vẫn deploy?", false))) return say("Chưa deploy.");
  } else if (apps !== code) say(`Bộ cài vẫn là bản ${apps}, mã nguồn là ${code}. App chưa được mời cập nhật cho tới khi có bộ cài mới.`);
  const keyFile = join(server, "setup-key.txt"), first = !existsSync(keyFile);
  if (!(await ask("Deploy máy chủ lên Cloudflare bây giờ? Gói miễn phí là đủ, dữ liệu cũ được giữ nguyên.", true))) return say("Chưa deploy.");
  lines.pause();
  const dir = mkdtempSync(join(tmpdir(), "raftmates-")), report = join(dir, "out.ndjson");
  writeFileSync(report, "");
  let url = null;
  try {
    if (cf(["deploy"], { show: true, env: { WRANGLER_OUTPUT_FILE_PATH: report } }).status !== 0) stop("Cloudflare chưa nhận bản này. Đọc dòng lỗi ở trên rồi chạy lại. Bản đang chạy, nếu có, không bị ảnh hưởng.");
    for (const l of readFileSync(report, "utf8").split("\n")) try { const t = JSON.parse(l).targets?.find((x) => /^(https:\/\/)?[\w.-]+\.[a-z]+$/i.test(x)); if (t) url = t.startsWith("http") ? t : "https://" + t; } catch { /* not a line of the report */ }
  } finally { rmSync(dir, { recursive: true, force: true }); }
  const at = url ?? "<địa chỉ https://… mà cf vừa in ở trên>";
  good("Đã lên Cloudflare" + (url ? ": " + url : ""));
  // A folder unpacked anew has a new key, but the group may be there already. Then there is nothing to set up.
  // And a second run can come before anybody has set it up. Without an answer, only the first run shows the key.
  let ready = null;
  if (url) try { ready = (await (await fetch(url + "/api/state", { signal: AbortSignal.timeout(8000) })).json()).setup; } catch { /* a new address needs a minute */ }
  if ((ready === false || first && ready !== true) && existsSync(keyFile)) {
    const key = readFileSync(keyFile, "utf8").trim().split(/\s+/).at(-1);
    say(`\n${paint("1", "Mở app Raftmates, dán dòng này vào ô địa chỉ để tạo nhóm. Dùng được một lần, đừng gửi cho ai:")}\n\n  ${at}/setup#${key}\n`);
    say("Địa chỉ mới có thể cần một hai phút mới mở được.");
  } else {
    say("Ai đang mở app sẽ tự nhận bản mới của máy chủ.");
    if (ready !== true) say(`Nếu chưa tạo nhóm: mở app, dán ${at} vào ô địa chỉ, rồi lấy khóa ở dòng cuối của file server/setup-key.txt.`);
  }
}
done = true;
lines.close();
say();
process.exit(0);
