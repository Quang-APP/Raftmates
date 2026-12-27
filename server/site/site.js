// What a link opens when the app is not there yet: the way into the app, and the downloads. Nothing is sent anywhere.
const $ = (id) => document.getElementById(id), vi = !/^en/i.test(navigator.language), t = (en, v) => (vi ? v : en);
if (!vi) {
  document.documentElement.lang = "en"; $("lead").textContent = "Your group's work, in one app."; $("open").textContent = "Open in the Raftmates app"; $("copy").textContent = "Copy";
  $("hint").textContent = "No app yet? Download it below, then paste this link into it."; $("missing").textContent = "The downloads have not been put here yet.";
}
// A space of its own on the same server stands behind /s/<id>.
const parts = location.pathname.replace(/^\/s\/[0-9a-z]{16}(?=\/|$)/, "").split("/"), kind = parts[1], titles = { join: t("You're invited", "Bạn được mời vào nhóm"), reset: t("Set a new password", "Đặt mật khẩu mới"), setup: t("Set up your group", "Tạo nhóm"), recover: t("Get back into your account", "Lấy lại tài khoản"), page: t("A document of the group", "Một trang tài liệu của nhóm"), chat: t("A message in the group chat", "Một tin nhắn trong chat của nhóm"), issue: decodeURIComponent(parts[2] ?? "") };
if (Object.hasOwn(titles, kind)) {
  $("title").textContent = titles[kind]; $("link").hidden = false; $("text").value = location.href;
  $("open").href = "raftmates://" + location.host + location.pathname + location.hash;
  $("copy").onclick = async () => { $("text").select(); try { await navigator.clipboard.writeText(location.href); $("copy").textContent = t("Copied", "Đã chép"); } catch { /* it is selected, so Ctrl+C works */ } };
}
document.querySelector(`[data-os=${/Win/.test(navigator.userAgent) ? "windows" : "linux"}]`).classList.add("mine");
fetch("/download/latest.json").then((r) => (/json/.test(r.headers.get("content-type")) ? r.json() : null)).then((v) => {
  for (const a of document.querySelectorAll(".get")) { const f = v?.[a.dataset.os]; a.hidden = !f; if (f) { a.href = "/download/" + f.file; a.querySelector("small").textContent = `${v.version} · ${(f.size / 1e6).toLocaleString(vi ? "vi" : "en", { maximumFractionDigits: 1 })} MB`; } }
  $("missing").hidden = !!v;
}).catch(() => {});
