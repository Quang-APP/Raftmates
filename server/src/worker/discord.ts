import type { User } from "../shared/model";
import type { Db } from "./db";
import type { Event } from "./ops";

export const validDiscord = (u: unknown) => typeof u === "string" && /^https:\/\/(?:(?:ptb|canary)\.)?discord(?:app)?\.com\/api\/webhooks\/\d{5,25}\/[\w-]{20,120}$/.test(u);
const esc = (s: string) => s.replace(/([\\*_~`|>[\]()#-])/g, "\\$1").replace(/@/g, "@\u200b").replace(/\s+/g, " ").slice(0, 200);

/** One short message per change. A bulk edit of 50 issues stays one message. */
export function discordText(db: Db, events: Event[], user: User | null, origin: string | null): string {
  const key = db.get("workspace", "ws")!.key, who = user ? `**${esc(user.name)}**` : "**GitHub**", icon = { created: "🆕", done: "✅", comment: "💬" };
  const lines = events.slice(0, 5).map((e) => {
    const i = db.get("issue", e.issueId);
    if (!i) return "";
    const ref = `${key}-${i.number}`, t = `${icon[e.kind]} ${who} · ${origin ? `[${ref}](<${origin}/issue/${ref}>)` : ref} ${esc(i.title)}`;
    return e.text ? `${t}\n> ${esc(e.text)}` : t;
  }).filter(Boolean);
  if (events.length > 5) lines.push(`+${events.length - 5}`);
  return lines.join("\n").slice(0, 1900);
}
