# Raftmates: notes for Claude Code

Issue tracker for a group of 5-6 friends. `server/` is a Cloudflare Worker with three SQLite Durable Objects, `app/` a native Rust + GPUI program for Windows and Linux. There is no web client. The interface is bilingual through `t("English", "Tiếng Việt")`; Vietnamese is the default. The owner writes Vietnamese.

## Commands

- Server tests: `cd server && npm ci && npm test` (runs the real Worker through `cf dev`)
- App tests: `cd app && cargo test --profile fast --workspace`. The integration tests in `app/core/tests` start the server too, so run `npm ci` in `server` first; they talk to it over https with a certificate made by `openssl`, because plain http hides mistakes in the encryption.
- Random use of the whole window: `RAFTMATES_PLAY=1,20,1000 cargo test --profile fast --bin raftmates -- --ignored long_play`
- Run the app against a local server: `cd server && npx cf dev`, then `cd app && RAFTMATES_HOME=/tmp/raftmates cargo run --profile fast`. `node server/scripts/demo.mjs http://localhost:8787 <key>` fills it with made-up data.
- Installers: `app/tools/release.sh`, into `server/site/download`, which is not in git. Raise `version` in `app/Cargo.toml` first, or nobody is offered the update.
- A new version from outside comes as `raftmates-<version>.bundle`, a git bundle. `./up.sh` finds it in the downloads folder and merges it, and puts the installers it carries under `refs/installers/<version>` into `server/site/download`. When both sides changed a file, it leaves the new version on the branch `ban-<version>`: merge that by hand and keep the owner's changes.
- Push and deploy: `./up.sh` (Linux) or `up.cmd` (Windows). By hand: `git push`, then `cd server && npx cf deploy`. Check first with `npx cf deploy --dry-run`.

## Ask the owner before

- `cf deploy`, creating a repository, and any push to `main`
- anything that touches their real group: use a local server and made-up data for tests
- changing `name` or `exports` in `server/cloudflare.config.ts`, or a table in `server/src/worker/db.ts`: that is where the data lives
- paid Cloudflare products. The server must stay inside the free plan: only Workers, static assets and SQLite Durable Objects

Never force-push, never commit `server/setup-key.txt`, never ask for tokens: `gh` and `cf` have their own sign-in.

## Worth knowing

- The app was first called Bè ("raft"; bạn bè means friends). The type `Be`, the variable `be` and the font names "Be Sans" and so on still carry it, and the raft in the pictures is why the wording is about sailing.
- Every change is an operation (`server/src/worker/ops.ts`, `app/core/src/act.rs`) that is applied on screen at once, kept in an outbox on disk and sent when there is a connection. A new field needs both sides, the snapshot, and a default so older apps can still read it.
- Documents (`page` on the server, `app/src/doc.rs`) are written by several people at once. A write carries the text it started from, and both sides merge three ways with the same code twice: `server/src/shared/merge.ts` and `app/core/src/merge.rs`, held together by `server/tests/merge.json`. The app keeps what is on its way in `app/core/src/pen.rs`. Long pages are drawn in parts, see `Long` in `app/src/view.rs`. A page of `kind` `board` is a canvas.
- What lies on a canvas is kept in 128 parcels by id (`server/src/worker/board.ts`, table `tile`), so a large move costs few written rows. A change (`board.edit`) names only the fields it sets; each field keeps what was written last. In the app, `app/core/src/board.rs` lays unsent changes over that, `app/src/board.rs` is the tools, `app/src/draw.rs` the drawing: only what is in sight, coarser from afar, one quad for a stroke, words broken into lines once. Watch it with `cargo test --profile fast --bin raftmates big_canvas -- --ignored --nocapture` (8000 things). The colours stand in the same order in `draw.rs` and `mcp.ts`.
- The chat (`server/src/worker/chat.ts`; `app/core/src/chat.rs`, `app/src/chat.rs`) sends rooms and seats with everything else, but messages only for the part of a room that is on the screen: `Log` in `app/core/src/store.rs` says which numbers are here, pages of 60 come from `GET /api/room/<id>`. Unread is `room.n - seat.read`; how far somebody has read goes over the socket and is written down now and then, so reading costs next to nothing. The list of messages is virtual: `lay` in `app/src/chat.rs` tells it what changed line by line, so nothing jumps. Never touch the list inside its own scroll handler. Watch it with `cargo test --profile fast --bin raftmates long_room -- --ignored --nocapture`.
- Calls belong to a chat room and live in `app/call`, a crate without any interface. Sound and pictures go from machine to machine (`str0m`); the server only says who sits in a call (`call`, `sig`, `nay` in `server/src/worker/hub.ts`, kept with the sockets, so a call writes one row when it ends). Whoever cannot reach somebody asks a third member to pass things on. Pictures are AV1 in two layers of time, encoded once per size and only while somebody watches; `plan()` in `app/call/src/call.rs` picks size and rate from what the line carries. `app/src/calls.rs` holds the state, `app/src/stage.rs` draws it, `app/src/cues.rs` makes its sounds. A new picture is shown through `gpui::Reel` without drawing a view. Tests: `cargo test --profile fast -p raftmates-call`; `RAFTMATES_SOUND=1` and `RAFTMATES_SCREEN=1` also use real devices, and `RAFTMATES_MADE_UP_CAMERA=1` gives the app a drawn camera. A shared window comes with its process, so only its own sound goes along. Never open a sound device by the role for talking (`eCommunications`, `media.role=phone`): the system then turns everything else down. No TURN and no SFU: they cost money.
- Links: the server looks a page up once for the whole group (`server/src/worker/unfurl.ts`, table `card`; the table `preview` is from before 1.6.0 and unused). The app knows about 140 sites from the address alone (`app/core/src/brands.rs`, made with their marks by `app/tools/brands.py`), so a link has its sign and a name even offline. `app/src/links.rs` draws the cards. Where a site refuses the server, the card carries `ask`, one of the public oEmbed addresses in `link::may_ask`; the app asks there and hands the answer back through `POST preview`. `<https://…>` in a text is a link whose card somebody hid. Tests give the server a made-up web through `POST /api/__test/net`.
- Sounds are made by arithmetic in `app/src/sound.rs`, no files. `RAFTMATES_WAV=<dir> cargo test --profile fast --bin raftmates sound` writes them out to listen to.
- The opening scene is `app/src/splash.rs`. It must never keep anybody waiting: any key ends it, and it ends by itself when drawing is slow.
- Pictures, video and emoji are shrunk in the app (`app/core/src/shrink.rs`) before they are sent. The server only checks size and kind.
- `/mcp` lets AI agents work for a person (`server/src/worker/mcp.ts`), with keys made in the app under Settings > AI agent. A tool goes through the same operations as the app, in one batch, and what it did carries the name of the key in `via`. Keep purging, invites, roles and backups out of it.
- Seas, faces and the mark are drawn by shaders (`app/tools/art.txt`, used through `app/src/sea.rs` and `gpui::art`). After a change run `python3 app/tools/art.py`, then `app/tools/shaders.c` under Wine for Windows. Palettes come from `app/tools/themes.py`. They move only after `theme::stir`.
- An agent sends a file with `upload_file`: the tool answers with a `curl` command to `/api/drop/<ticket>`, good for one file and 15 minutes.
- Fonts in `app/assets/fonts` are cut down by `app/tools/fonts.py`. A new icon has to be added there. How icons move when they are touched is in `app/src/motion.rs`; their lines come from `app/tools/icons.py`.
- `app/vendor/PATCHES.md` lists what was changed in GPUI and why.
