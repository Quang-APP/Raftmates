// The real server with an empty database, for the app's tests: prints its address, stops when its input closes.
// With RAFTMATES_TLS, a folder holding key.pem and cert.pem, it is behind https as on Cloudflare.
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { connect, createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { createServer as secure } from "node:tls";
import { fileURLToPath } from "node:url";
const root = join(dirname(fileURLToPath(import.meta.url)), ".."), free = () => new Promise((ok) => { const s = createServer().listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => ok(p)); }); });
const tls = process.env.RAFTMATES_TLS, front = Number(process.argv[2]) || (await free()), p = tls ? await free() : front, ip = await free(), given = process.argv[3], dir = given ?? mkdtempSync(join(tmpdir(), "raftmates-"));
const c = spawn(process.execPath, [join(root, "node_modules/cf/bin/cf"), "dev", "--mode", "test", "--", "--port", p, "--inspector-port", ip, "--ip", "127.0.0.1", "--persist-to", dir, "--show-interactive-dev-session=false"], { cwd: root, detached: true, stdio: ["ignore", "ignore", "pipe"], env: { ...process.env, CLOUDFLARE_TELEMETRY_DISABLED: "1", RAFTMATES_SETUP_KEY: "test-setup-key", CI: "1" } });
let log = ""; c.stderr.on("data", (d) => (log += d));
const end = (code) => { for (const s of ["SIGTERM", "SIGKILL"]) try { process.kill(-c.pid, s); } catch { /* gone */ } if (!given) rmSync(dir, { recursive: true, force: true }); process.exit(code); };
process.stdin.on("end", () => end(0)).resume(); process.on("SIGTERM", () => end(0)); process.on("SIGINT", () => end(0));
for (let i = 0; i < 160 && c.exitCode === null; i++) { try { if ((await fetch(`http://localhost:${p}/api/state`)).ok) { if (tls) await new Promise((ok) => secure({ key: readFileSync(join(tls, "key.pem")), cert: readFileSync(join(tls, "cert.pem")) }, (a) => { const b = connect(p, "127.0.0.1"); a.setNoDelay(); b.setNoDelay(); a.pipe(b).pipe(a); a.on("error", () => b.destroy()); b.on("error", () => a.destroy()); a.on("close", () => b.destroy()); b.on("close", () => a.destroy()); }).listen(front, "127.0.0.1", ok)); console.log(`${tls ? "https" : "http"}://localhost:${front}`); break; } } catch { /* not up yet */ } await new Promise((r) => setTimeout(r, 200)); if (i === 159) { console.error(log); end(1); } }
