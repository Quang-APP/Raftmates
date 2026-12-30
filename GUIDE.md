# Raftmates

A native workspace for small teams. Plan projects, track issues, write together, sketch ideas, and talk to your teammates in one place. Built with Rust and GPUI for Windows and Linux, with your team’s data on your own Cloudflare account.

[GitHub Releases](https://github.com/Quang-APP/Raftmates/releases) · [Installation](#install) · [Try locally](#try-locally) · [Deploy](#deploy-your-workspace) · [Hướng dẫn tiếng Việt](docs/README.vi.md)

![Design review chat with threaded replies, emoji reactions, a linked issue, and a checklist in Raftmates](docs/screenshots/chat.png)

*Raftmates 1.8.3 with a fictional game studio running on a local demo server.*

## A workspace for the whole team

### Plan and track work

Organize issues into projects and cycles. Switch between lists and boards, assign teammates, set priorities, add labels, and track dependencies and subtasks.

![Issue board showing backlog, to do, in progress and in review columns with assigned teammates and labels](docs/screenshots/board.png)

<details>
<summary>Issue detail</summary>

![Issue detail showing description, checklist, subtasks, linked documents and comments](docs/screenshots/issue.png)

</details>

### Write and think together

Collaborate on documents with live editing, outlines, linked issues, version history, and offline changes that sync when you reconnect.

![Game design document with headings, a table, a checklist, linked issue and document outline](docs/screenshots/document.png)

Use shared canvases for diagrams, sticky notes, ideas, and live issue cards.

![Gameplay flowchart with connected shapes, colored sticky notes, and an issue card on a shared canvas](docs/screenshots/canvas.png)

### Keep conversations connected to work

Chat in rooms or privately, reply to messages, react with emoji, pin important notes, send files, and turn a message into an issue. Make group voice and video calls, or share an application or screen.

<details>
<summary>Example: a team poll</summary>

![Game title poll with four choices, vote counts and teammate avatars inside a chat room](docs/screenshots/poll.png)

</details>

- Separate workspaces, invitations, roles, backups, and local themes.
- Offline editing and messaging with synchronization.
- Built-in MCP endpoint for compatible AI coding assistants, using your workspace permissions.

## Install

Download installers from [GitHub Releases](https://github.com/Quang-APP/Raftmates/releases), or from your team’s download page after deployment.

| Platform | Installation |
| --- | --- |
| Windows | Run `Raftmates-Setup.exe`. Administrator access is not required. Windows SmartScreen may warn because the installer is unsigned; use only a trusted installer. |
| Linux (x86-64) | Extract `raftmates-linux-x86_64.tar.gz`, enter the `raftmates` directory, and run `./install.sh`. To uninstall, run `./install.sh --remove`. |

Upgrading from the earlier Bè app preserves local sign-in and data. Keep a matching release bundle if you are setting up a fresh source checkout; installers are stored in `server/site/download` outside Git.

## Try locally

You can explore the app on your own machine without a Cloudflare account. Install Node.js LTS (22.19 or newer).

Start the local server:

```sh
cd server
npm ci --omit=dev
npx cf dev
```

In a second terminal, run the bundled demo script. Replace `SETUP_KEY` with the last line of `server/setup-key.txt`.

```sh
cd server
node scripts/demo.mjs http://localhost:8787 SETUP_KEY
```

Open Raftmates and enter `http://localhost:8787`. The fictional demo credentials are username `dang` and password `con-thuyen-xanh-42`.

On Linux, test two simultaneous clients using `RAFTMATES_HOME=/tmp/linh ~/.local/bin/raftmates`, then sign in as `linh`.

## Deploy your workspace

From the source directory, run `./up.sh` on Linux or `up.cmd` on Windows. The script guides you through optional GitHub setup and Cloudflare deployment, asking before making external changes. Git and GitHub CLI are needed if you choose GitHub setup.

Or deploy the server manually:

```sh
cd server
npm ci --omit=dev
npx cf auth login    # first time only
npx cf deploy
```

Open Raftmates, paste the workspace address printed by the deploy command, and follow the first-time setup. Use the private setup key from `server/setup-key.txt` when prompted. Invite teammates in **Settings → People** using the invitation link.

The server uses Cloudflare Workers and Durable Objects with SQLite. It is designed for small teams within the free-plan limits; usage limits still apply.

## Update

1. Download the matching `raftmates-….bundle` to your Downloads folder.
2. From your existing source directory, run `./up.sh` or `up.cmd`.
3. The script merges the update, extracts installers, and guides you through pushing and deploying. It stops on merge conflicts instead of overwriting your changes or force-pushing.

If you have edited the source yourself, use the same command to commit, push, and deploy your changes. Add `--yes` only when you intend to approve the script’s prompts.

See the [complete Vietnamese guide](docs/README.vi.md) for migrations, backup and restore, account recovery, workspace limits, calls, and troubleshooting.

## Build and test

```text
server/       TypeScript server (Cloudflare Worker and Durable Objects)
app/          Rust / GPUI native desktop app
app/core/     Data, sync and media processing, independent of the UI
app/vendor/   Local GPUI dependency patches
```

In separate terminals, from the repository root:

```sh
cd server && npm ci && npm test
cd server && npx cf dev
cd app && cargo test --profile fast --workspace
cd app && cargo run --profile fast
```

Build the release packages from the repository root with `tools/release.sh`.

Linux builds require Rust 1.95+, clang, cmake, nasm, and the libxkbcommon, libxkbcommon-x11 and Wayland development packages; Vulkan is required at runtime. Windows cross-builds need mingw-w64 and NSIS. Raftmates 1.8.3 pins Windows-GNU to Rust 1.100.1 for startup compatibility; see the [build notes](docs/README.vi.md#sửa-mã-nguồn) before changing the toolchain.

## AI integration

Connect compatible MCP clients to `https://<workspace>/mcp` using a key created under **Settings → AI agent**. Keys are scoped to the creating user’s workspace access and may be read-only. Keep your key private.

See the [complete guide](docs/README.vi.md#cho-ai-agent-quản-lý-issue) for supported operations and limitations.

## License

Apache-2.0. Font, icon and dependency notices are included in `licenses.txt` with the installers.

### Verified updates and private files

Starting with 1.8.4, the app checks a pinned Ed25519 release key before automatically running an installer, verifies its SHA-256 digest, and stages the Linux executable without unpacking arbitrary archive paths. A previous Linux binary is kept as `raftmates.previous` after a successful replacement; if launching the new binary fails immediately the old one is restored. Unsigned/untrusted manifests offer **Official download** instead of running code from the group server. Existing GitHub release bundles, manual installation and `up.sh` remain supported. Only the new signed manifest enables automatic execution. Versions 1.8.3 and earlier cannot enforce the new signature check; use the official GitHub release bundle/installer for the initial upgrade.

To enable signed automatic updates, the release maintainer generates and safeguards an Ed25519 key outside the repository (e.g. `openssl genpkey -algorithm ED25519 -out /secure/location/raftmates-release.pem`, using restrictive file permissions). Set GitHub Actions variable `RAFTMATES_UPDATE_PUBLIC_KEY_HEX` to the 32-byte public key in lowercase hex, and repository secret `RAFTMATES_UPDATE_PRIVATE_KEY` to the private PEM. The public variable is embedded in both installer builds, and only the release job receives the secret. The manifest tool verifies that the secret matches the pinned key. Both settings must be present for signing; with neither, the workflow publishes an unsigned bundle for manual installation. Never commit the private key. The release-signing key is intentionally not a group server credential.

File access now follows current chat-room membership and active message references, including forwarded attachments and thumbnails. Deleting or editing away the last chat reference revokes the server copy; files independently belonging to an issue/document remain governed by that parent. Prior downloads or already cached data on another device cannot be retroactively erased. Agents' one-use upload addresses are consumed when a request claims them; after failure, request a new address with `upload_file`.
