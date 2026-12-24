// The real server with an empty database, for the app's tests: prints its address, stops when its input closes.
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
const root = join(dirname(fileURLToPath(import.meta.url)), ".."), free = () => new Promise((ok) => { const s = createServer().listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => ok(p)); }); });
const p = Number(process.argv[2]) || (await free()), ip = await free(), given = process.argv[3], dir = given ?? mkdtempSync(join(tmpdir(), "raftmates-"));
const c = spawn(process.execPath, [join(root, "node_modules/cf/bin/cf"), "dev", "--mode", "test", "--", "--port", p, "--inspector-port", ip, "--ip", "127.0.0.1", "--persist-to", dir, "--show-interactive-dev-session=false"], { cwd: root, detached: true, stdio: ["ignore", "ignore", "pipe"], env: { ...process.env, CLOUDFLARE_TELEMETRY_DISABLED: "1", RAFTMATES_SETUP_KEY: "test-setup-key", CI: "1" } });
let log = ""; c.stderr.on("data", (d) => (log += d));
const end = (code) => { for (const s of ["SIGTERM", "SIGKILL"]) try { process.kill(-c.pid, s); } catch { /* gone */ } if (!given) rmSync(dir, { recursive: true, force: true }); process.exit(code); };
process.stdin.on("end", () => end(0)).resume(); process.on("SIGTERM", () => end(0)); process.on("SIGINT", () => end(0));
for (let i = 0; i < 160 && c.exitCode === null; i++) { try { if ((await fetch(`http://localhost:${p}/api/state`)).ok) { console.log(`http://localhost:${p}`); break; } } catch { /* not up yet */ } await new Promise((r) => setTimeout(r, 200)); if (i === 159) { console.error(log); end(1); } }
