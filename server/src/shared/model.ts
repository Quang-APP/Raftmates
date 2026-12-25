/** Types and small pure helpers of the server; app/core/src/model.rs mirrors them. */

export type Role = "owner" | "admin" | "member" | "viewer";
export type StatusType = "triage" | "backlog" | "todo" | "started" | "done" | "canceled";
export type ProjectStatus = "planned" | "active" | "paused" | "done" | "canceled";
export type Health = "on" | "risk" | "off";
export type RelationType = "blocks" | "related" | "duplicate";
export type Priority = 0 | 1 | 2 | 3 | 4; // 0 none, 1 urgent, 2 high, 3 medium, 4 low

/** Markdown, see doc.ts. */
export type Doc = string;

export interface Workspace {
  id: "ws";
  name: string;
  key: string;
  tz: string;
  cycleWeeks: number;
  cycleAuto: boolean;
  createdAt: number;
}
export interface User {
  id: string;
  handle: string;
  name: string;
  role: Role;
  color: string;
  avatarId: string | null;
  active: boolean;
  createdAt: number;
}
export interface Status { id: string; name: string; type: StatusType; color: string; sort: string }
export interface Label {
  id: string; name: string; color: string; description: string;
  isGroup: boolean; groupId: string | null;
}
export interface Project {
  id: string; name: string; summary: string; icon: string; color: string; status: ProjectStatus;
  leadId: string | null; startDate: string | null; targetDate: string | null;
  sort: string; health: Health | null; createdAt: number; archivedAt: number | null;
}
export interface Milestone {
  id: string; projectId: string; name: string; description: string; targetDate: string | null; sort: string;
}
export interface Cycle {
  id: string; number: number; name: string; goal: string; startDate: string; endDate: string; completedAt: number | null;
  /** Frozen numbers, written when the cycle is completed. */
  stats: { total: number; done: number } | null;
}
export interface Issue {
  id: string; number: number; title: string; statusId: string; priority: Priority;
  assigneeId: string | null; labelIds: string[]; projectId: string | null; milestoneId: string | null;
  cycleId: string | null; parentId: string | null; estimate: number | null; dueDate: string | null;
  sort: string; createdBy: string | null; createdAt: number; updatedAt: number;
  startedAt: number | null; completedAt: number | null; canceledAt: number | null; trashedAt: number | null;
  cycleAddedAt: number | null; subscriberIds: string[];
  hasDesc: boolean; commentCount: number; fileCount: number; reactions: Record<string, string[]>;
}
export interface Relation { id: string; issueId: string; relatedId: string; type: RelationType }
export interface SavedView {
  id: string; name: string; icon: string; ownerId: string; shared: boolean; config: ViewConfig; sort: string;
}
export interface Favorite { id: string; userId: string; kind: "issue" | "project" | "view" | "cycle" | "page"; targetId: string; sort: string }
export interface Notification {
  id: string; userId: string; actorId: string | null; issueId: string; kind: NotificationKind;
  data: Record<string, unknown>; at: number; readAt: number | null;
}
export type NotificationKind = "assigned" | "mention" | "comment" | "status" | "due" | "blocked" | "chat";
export interface Template { id: string; name: string; title: string; body: Doc | null; props: Partial<Issue>; sort: string }

// Loaded per issue
export interface Comment {
  id: string; issueId: string; userId: string | null; parentId: string | null; body: Doc;
  createdAt: number; editedAt: number | null; reactions: Record<string, string[]>;
  /** The AI agent that wrote it for that person. */
  via: string | null;
  /** The talk under it is settled, so everyone sees it folded. Only on the first comment of a talk. */
  closedAt: number | null; closedBy: string | null;
}
export interface Activity { id: string; issueId: string; userId: string | null; kind: string; data: Record<string, any>; at: number }
export interface FileMeta {
  id: string; issueId: string | null; name: string; mime: string; size: number; kind: "image" | "video" | "audio" | "file" | "thumb" | "avatar" | "emoji";
  width: number | null; height: number | null; duration: number | null; hash: string | null; thumbId: string | null;
  createdBy: string; createdAt: number; ready: boolean; deletedAt: number | null; originalSize: number | null;
}
export interface Link {
  id: string; issueId: string; url: string; title: string; description: string; site: string; hasImage: boolean;
  source: "user" | "github"; state: string | null; createdBy: string | null; createdAt: number;
}
/** A picture of the group's own, used like an emoji: `:id:` in a reaction, `:[name](emoji:id)` in a text. */
export interface Emoji { id: string; name: string; fileId: string; createdBy: string | null; createdAt: number }
export interface ProjectUpdate { id: string; projectId: string; userId: string; health: Health; body: Doc; at: number }
/** A document of the group: ideas, designs, notes. It may lie in another one, and belong to a project. Its text is a description with the same id. */
export interface Page {
  id: string; kind: "doc" | "board"; title: string; icon: string; projectId: string | null; parentId: string | null; sort: string;
  createdBy: string | null; createdAt: number; updatedBy: string | null; updatedAt: number; trashedAt: number | null;
  /** The issues and pages its text names, so each of them can point back. */
  refs: string[];
}
/** One thing on a canvas. The names are short because there may be thousands of them.
 * t kind, k which one of its kind, x y w h place, z order, c colour, l fill, s width of the line, d dashes, txt fs al words, their size and side, p a pen's points,
 * a b what the ends of a line hold on to and where, e which ends have a head, v how far it bends, f file, r the issue or page it shows, g group, o locked, u who made it. */
export interface Item {
  i: string; t: "note" | "text" | "shape" | "frame" | "line" | "pen" | "pic" | "card"; k?: string; x: number; y: number; w: number; h: number; z: number; c?: number; l?: number; s?: number; d?: number;
  txt?: string; fs?: number; al?: number; p?: string; a?: [string, number, number]; b?: [string, number, number]; e?: number; v?: number; f?: string; r?: string; g?: string; o?: number; u?: string;
}
/** Some of the things on a canvas, see board.ts. */
export interface Tile { id: string; pageId: string; n: number; items: Item[] }
export const MAX_ITEMS = 8000;
/** One place to talk: for everyone, for those in `memberIds`, or between two people ("dm", which one person may also have alone, as notes to themselves).
 * `n` is the number of its latest message, so what is unread is a subtraction and never a count. */
export interface Room {
  id: string; kind: "room" | "dm"; name: string; icon: string; topic: string; projectId: string | null; memberIds: string[] | null;
  createdBy: string | null; createdAt: number; archivedAt: number | null; n: number; lastAt: number; last: Glimpse | null; pins: Glimpse[];
}
/** A message in short: what a list, a quote or a pin shows of it. `k` says what it is when that isn't its words. */
export interface Glimpse { id: string; n: number; u: string | null; text: string; at: number; k?: "poll" | "file"; by?: string | null }
/** Messages are numbered in their room from 1 on, without holes: a deleted one stays as an empty place. `files` are copies of what the text names, so a message is whole by itself. */
export interface Message {
  id: string; roomId: string; n: number; userId: string | null; body: Doc; replyTo: string | null; quote: Glimpse | null; files: FileMeta[]; poll: Poll | null;
  /** Who said it first, when it was passed on from another room. */
  fwd: string | null; createdAt: number; editedAt: number | null; deletedAt: number | null; reactions: Record<string, string[]>; via: string | null;
  /** What a call left behind. */
  call: CallLog | null;
}
export interface CallLog { at: number; end: number; who: string[]; missed: boolean }
/** Everyone sends to everyone, so more than this is no joy at home. */
export const CALL_MOST = 12;
export interface Poll { q: string; opts: { id: string; text: string; by: string | null }[]; multi: boolean; anon: boolean; add: boolean; ends: number | null; closed: number | null; votes: Record<string, string[]> }
/** One person in one room: how far they have read, and what they want to hear. Its id comes from both, see seatId. */
export interface Seat { id: string; roomId: string; userId: string; read: number; level: "all" | "mentions" | "none"; star: boolean }
export const MAX_MESSAGE = 10_000;
export const MAX_ROOMS = 300;
export const MAX_PINS = 50;
/** In place of a person: everyone in the room. */
export const EVERYONE = "everyone-here";
/** The description lives apart from the issue so lists stay light. */
export interface Description { id: string; doc: Doc | null; version: number; userId: string | null; at: number }

export interface Models {
  workspace: Workspace; user: User; status: Status; label: Label; project: Project; milestone: Milestone; cycle: Cycle;
  issue: Issue; relation: Relation; view: SavedView; favorite: Favorite; notification: Notification; template: Template;
  comment: Comment; activity: Activity; file: FileMeta; link: Link; projectUpdate: ProjectUpdate; description: Description; emoji: Emoji; page: Page; tile: Tile;
  room: Room; message: Message; seat: Seat;
}
export type ModelName = keyof Models;
export const BASE_MODELS = [
  "workspace", "user", "status", "label", "project", "milestone", "cycle", "issue", "relation", "view", "favorite",
  "notification", "template", "projectUpdate", "emoji", "page", "room", "seat",
] as const satisfies readonly ModelName[];
export const DETAIL_MODELS = ["comment", "activity", "file", "link", "description", "tile", "message"] as const satisfies readonly ModelName[];

export interface Change<M extends ModelName = ModelName> { m: M; id: string; v: Models[M] | null }
export interface Delta { seq: number; changes: Change[]; actor?: string | null; mid?: string }

// ---- views -------------------------------------------------------------------------------------
export type GroupBy = "status" | "assignee" | "priority" | "project" | "milestone" | "cycle" | "label" | "none";
export type SortBy = "manual" | "priority" | "updated" | "created" | "due" | "title";
export type Layout = "list" | "board";
export type FilterField =
  | "status" | "statusType" | "assignee" | "priority" | "label" | "project" | "milestone" | "cycle" | "creator" | "due" | "text" | "relation";
export interface Filter { field: FilterField; not?: boolean; values: string[] }
export interface ViewConfig {
  layout: Layout; groupBy: GroupBy; sortBy: SortBy; filters: Filter[]; showDone: "all" | "recent" | "none"; showSub: boolean; showEmpty: boolean;
}
export const DEFAULT_CONFIG: ViewConfig = {
  layout: "board", groupBy: "status", sortBy: "manual", filters: [], showDone: "recent", showSub: true, showEmpty: true,
};

// ---- helpers -----------------------------------------------------------------------------------
export const PALETTE = [
  "#ff6b35", "#e5484d", "#d6409f", "#9d5bd2", "#6a6ff0", "#2f8be6", "#12a5b0", "#1d9a6c", "#7a9a1f", "#d99b0c", "#a8683a", "#6f7d7b",
];
export const STATUS_ORDER: StatusType[] = ["triage", "backlog", "todo", "started", "done", "canceled"];
export const isOpen = (t: StatusType) => t !== "done" && t !== "canceled";
export const ESTIMATES = [1, 2, 3, 5, 8, 13];
export const MAX_EMOJI = 256_000;
export const MAX_EMOJIS = 300;
export const EMOJI_NAME = /^[a-z0-9_-]{2,32}$/;
/** One picture character, with its skin, sex and flag parts. Plain letters and digits are not. */
export const isEmoji = (s: string) => s.length <= 40 && [...new Intl.Segmenter("en", { granularity: "grapheme" }).segment(s)].length === 1 && (/^\p{RGI_Emoji}$/v.test(s) || /^\p{Extended_Pictographic}\ufe0f?$/u.test(s) || /^\p{Regional_Indicator}{2}$/u.test(s));

/** Lower-case, accent-free form, so "hai dang" finds "Hải đăng". */
export function fold(s: string): string {
  return s.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/đ/g, "d");
}

const B32 = "0123456789abcdefghjkmnpqrstvwxyz";
/** 22-character sortable id: 9 of time, 13 random (65 bits). */
export function newId(now = Date.now()): string {
  let t = "";
  for (let i = 0; i < 9; i++) { t = B32[now % 32] + t; now = Math.floor(now / 32); }
  const r = crypto.getRandomValues(new Uint8Array(13));
  for (const b of r) t += B32[b & 31];
  return t;
}
/** One id made of two, letter by letter, the same whichever comes first. Both ends work it out by themselves: nobody has to ask for their seat in a room, and two people never start two talks with each other. */
export function mix(a: string, b: string): string {
  let out = "";
  for (let i = 0; i < 22; i++) out += B32[(Math.max(0, B32.indexOf(a[i] ?? "0")) + Math.max(0, B32.indexOf(b[i] ?? "0"))) % 32];
  return out;
}
export const ID_RE = /^[0-9a-z_-]{10,40}$/;

export function dateIn(tz: string, at = Date.now()): string {
  try {
    return new Intl.DateTimeFormat("en-CA", { timeZone: tz, year: "numeric", month: "2-digit", day: "2-digit" }).format(at);
  } catch {
    return new Date(at).toISOString().slice(0, 10);
  }
}
export function addDays(date: string, days: number): string {
  const d = new Date(date + "T00:00:00Z");
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().slice(0, 10);
}
export function daysBetween(a: string, b: string): number {
  return Math.round((Date.parse(b + "T00:00:00Z") - Date.parse(a + "T00:00:00Z")) / 86400000);
}
/** A real calendar date in YYYY-MM-DD, not only the right shape. */
export function isDate(s: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(s)) return false;
  const d = new Date(s + "T00:00:00Z");
  return !Number.isNaN(+d) && d.toISOString().slice(0, 10) === s && +s.slice(0, 4) >= 1970;
}

export const RANK: Record<Role, number> = { viewer: 0, member: 1, admin: 2, owner: 3 };

// Limits shared by both ends
export const CHUNK = 1_572_864; // 1.5 MiB, one SQLite row each
export const MAX_FILE = 60 * 1024 * 1024;
export const DROP_MAX = 25 * 1024 * 1024; // what an agent may send
export const STORAGE_CAP = 4_400_000_000; // of the 5 GB free, the rest is for data and backups
export const MAX_TITLE = 300;
export const MAX_PAGES = 2000;
export const MAX_DOC = 200_000;
export const MIN_PASSWORD = 10;
