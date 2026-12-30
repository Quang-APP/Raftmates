//! The app's data layer against the real server.
mod common;
use raftmates_core::io::Http;
use raftmates_core::{act, engine::{Net, Notice, Phase}, *};
use common::*;
use serde_json::json;

fn issue(m: &mut Me, title: &str) -> Id { let (id, s) = act::create(&m.e.store, title, json!({}), "", &[]); m.e.step(s); id }

#[test]
fn two_people_work_together() {
    let s = Server::start();
    let mut an = Me::setup(&s.url);
    let mut binh = an.invite("Bình", "binh", "member");
    // Shown at once, numbered when the server has it, and seen by the other.
    let id = issue(&mut an, "  Sửa lỗi  ");
    assert_eq!((&*an.e.store.issues[&id].title, an.e.store.issues[&id].number), ("Sửa lỗi", 0));
    an.settle();
    assert_eq!(an.e.store.issue_key(&an.e.store.issues[&id]), "BE-1");
    binh.until("the issue", |m| m.e.store.issues.contains_key(&id));
    assert!(matches!(binh.notices.last(), Some(Notice::Remote(_, Some(_)))));
    assert_eq!(binh.notices.iter().filter(|n| matches!(n, Notice::NewBuild)).count(), 1, "looks for a newer app once, on the first connection");

    // What I predicted is what the server decided, field by field, for every kind of change.
    let (p, st) = act::new_project(&an.e.store, "Mạng", "🚣", "#ff6b35"); an.e.step(st);
    let (m, st) = act::new_milestone(&an.e.store, p, "M1"); an.e.step(st);
    let (g, st) = act::new_label(&an.e.store, "Mảng", "#112233", None, true); an.e.step(st);
    let (l1, st) = act::new_label(&an.e.store, "UI", "#112233", Some(g), false); an.e.step(st);
    let (l2, st) = act::new_label(&an.e.store, "API", "#112233", Some(g), false); an.e.step(st);
    let (c, st) = act::new_cycle(&an.e.store, "2026-12-20", "2027-01-02", "", ""); an.e.step(st);
    an.settle();
    let done = act::default_status(&an.e.store, &[StatusType::Done]).unwrap();
    let started = act::default_status(&an.e.store, &[StatusType::Started]).unwrap();
    let him = binh.e.store.me.unwrap();
    for ch in [json!({"milestoneId": m}), json!({"projectId": null}), json!({"projectId": p}), json!({"statusId": started}), json!({"statusId": done}), json!({"statusId": started}), json!({"cycleId": c}), json!({"assigneeId": him, "priority": 1, "estimate": 5, "dueDate": "2026-12-31"}), json!({"title": "Tên mới"}), json!({"labelIds": act::toggle_label(&an.e.store, &[l1], l2)})] {
        let st = act::update(&an.e.store, &[id], |_| ch.clone()).unwrap();
        an.e.step(st);
        let mine = an.e.store.issues[&id].clone();
        an.settle();
        let real = an.e.store.issues[&id].clone();
        let near = |a: Option<i64>, b: Option<i64>| a.is_some() == b.is_some();
        assert!(near(mine.started_at, real.started_at) && near(mine.completed_at, real.completed_at) && near(mine.cycle_added_at, real.cycle_added_at), "{ch}: {mine:?} {real:?}");
        let blank = |i: &Issue| Issue { started_at: None, completed_at: None, cycle_added_at: None, updated_at: 0, subscriber_ids: vec![], ..i.clone() };
        assert_eq!(blank(&mine), blank(&real), "{ch}");
    }
    assert_eq!(an.e.store.issues[&id].label_ids, [l2]);
    // Undo walks back through all of it, on both sides.
    for _ in 0..10 { assert!(an.e.undo().is_some()); }
    an.settle();
    let i = an.e.store.issues[&id].clone();
    assert_eq!((&*i.title, i.priority, i.assignee_id, i.project_id, i.milestone_id, i.cycle_id, i.completed_at), ("Sửa lỗi", 0, None, None, None, None, None));
    binh.until("the undone issue", |b| b.e.store.issues[&id].updated_at == i.updated_at);
    assert_eq!(binh.e.store.issues[&id], i);
    assert!(an.e.redo().is_some());
    an.settle();
    assert_eq!(an.e.store.issues[&id].project_id, Some(p));

    // Comments: his mention reaches my inbox, my reaction reaches him.
    binh.e.load(id, false);
    binh.until("details", |m| m.e.store.fresh.contains(&id));
    an.e.load(id, false);
    an.until("details", |m| m.e.store.fresh.contains(&id));
    let body = format!("nhờ {} xem", md::user_token("An", an.e.store.me.unwrap()));
    let (cid, st) = act::comment(&binh.e.store, id, &body, None); binh.e.step(st); binh.settle();
    an.until("the mention", |m| m.e.store.notes.values().any(|n| n.kind == NoteKind::Mention) && m.e.store.comments.contains_key(&cid));
    let st = act::react(&an.e.store, &an.e.store.comments[&cid], "🎉"); an.e.step(st); an.settle();
    binh.until("the reaction", |m| m.e.store.comments[&cid].reactions.contains_key("🎉"));
    let st = act::delete_comment(&binh.e.store, &binh.e.store.comments[&cid]); binh.e.step(st);
    assert_eq!(binh.e.store.issues[&id].comment_count, 0); binh.settle(); assert_eq!(binh.e.store.issues[&id].comment_count, 0);
    assert!(an.said().is_empty() && binh.said().is_empty());

    // Presence.
    binh.e.at(Some(id), true);
    an.until("seeing him there", |m| m.e.people.iter().any(|p| p.u == him && p.issues.iter().any(|x| x.id == id && x.edit)));

    // A refusal takes the change back and says why. A form hears it instead.
    let rx = an.e.step_now(act::plain("label.create", json!({"id": Id::new(), "name": "ui", "color": "#112233", "groupId": g})));
    an.until("the refusal", |_| !rx.is_empty());
    assert_eq!(rx.try_recv().unwrap().unwrap_err().code, "name_taken");
    let (x, st) = act::new_label(&an.e.store, "UI", "#112233", Some(g), false); an.e.step(st);
    assert!(an.e.store.labels.contains_key(&x)); an.settle();
    assert!(!an.e.store.labels.contains_key(&x)); assert_eq!(an.said().len(), 1);

    // Two people edit one description.
    let st = act::describe(&an.e.store, id, "bản của An", 0, false); an.e.step(st); an.settle();
    let st = act::describe(&binh.e.store, id, "bản của Bình", 0, false); binh.e.step(st); binh.settle();
    binh.until("a conflict", |m| m.notices.iter().any(|n| matches!(n, Notice::Conflict(c) if c.mine == "bản của Bình" && c.version == 1)));
    binh.until("the other text", |m| m.e.store.descriptions.get(&id).and_then(|d| d.doc.clone()).as_deref() == Some("bản của An"));

    // Hundreds at once go in parts.
    let ids: Vec<Id> = (0..450).map(|n| issue(&mut an, &format!("Việc {n}"))).collect();
    an.settle();
    let st = act::update(&an.e.store, &ids, |_| json!({"priority": 2})).unwrap(); an.e.step(st); assert_eq!(an.e.unsent(), 2); an.settle();
    binh.until("all of them", |m| ids.iter().all(|i| m.e.store.issues.get(i).is_some_and(|i| i.priority == 2)));

    // Removed from the group: signed out at once, everywhere.
    an.e.step(act::plain("user.setActive", json!({"id": him, "active": false}))); an.settle();
    binh.until("signed out", |m| m.e.phase == Phase::Out);
    assert!(binh.notices.iter().any(|n| matches!(n, Notice::SignedOut)));
    binh.pump(1000);
    assert!(!binh.dir.join("session.json").exists());
}

/// Everything else the app asks the server for: files in both directions, link cards, the news of a newer app.
#[test]
fn files_and_the_rest() {
    let s = Server::start();
    let mut an = Me::setup(&s.url);
    let h = an.e.http().unwrap().clone();
    let data: Vec<u8> = (0..2_600_000u32).flat_map(|n| (n.wrapping_mul(2_654_435_761) >> 13).to_le_bytes()).take(2_600_000).collect();
    let (id, p) = (Id::new(), raftmates_core::io::Progress::default());
    h.upload(id, &data, json!({"name": "to.bin", "kind": "file", "mime": "application/octet-stream"}).as_object().cloned().unwrap(), &p, "").unwrap();
    // The desktop's actual upload reader resumes a partially sent file, and never skips a changed equal-size piece.
    struct Cut<'a> { input: std::io::Cursor<&'a [u8]>, stop: &'a std::sync::atomic::AtomicBool }
    impl std::io::Read for Cut<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.input.position() >= CHUNK as u64 { self.stop.store(true,std::sync::atomic::Ordering::Relaxed); }
            std::io::Read::read(&mut self.input,buf)
        }
    }
    let resume_id=Id::new(); let progress=io::Progress::default();
    let mut payload=vec![13u8;CHUNK*2+9];
    let meta=json!({"name":"resumed.bin","kind":"file"}).as_object().unwrap().clone();
    let mut cut=Cut { input:std::io::Cursor::new(&payload),stop:&progress.stop };
    assert_eq!(h.upload_reader(resume_id,&mut cut,payload.len() as u64,meta.clone(),&progress,"").unwrap_err().code,"stopped");
    drop(cut);
    assert_eq!(h.get(&format!("files/{resume_id}/parts?hashes=1")).unwrap()["hashes"].as_array().unwrap().len(),1);
    payload[0]=25;
    h.upload(resume_id,&payload,meta.clone(),&io::Progress::default(),"").unwrap();
    assert_eq!(h.bytes(&format!("api/files/{resume_id}"),payload.len() as u64,&|_|{}).unwrap(),payload);
    // Lost final response: same id/content is safely finalized, changed content is not overwritten.
    h.upload(resume_id,&payload,meta.clone(),&io::Progress::default(),"").unwrap();
    payload[0]=42;
    assert_eq!(h.upload(resume_id,&payload,meta,&io::Progress::default(),"").unwrap_err().code,"file_changed");

    assert_eq!(p.part(), 1.0);
    let seen = std::cell::Cell::new(0);
    assert!(h.bytes(&format!("api/files/{id}"), 3_000_000, &|n| seen.set(n)).unwrap() == data, "comes back as it was sent");
    assert_eq!(seen.get(), 2_600_000);
    assert_eq!(h.bytes(&format!("api/files/{id}"), 1000, &|_| {}).unwrap_err().code, "too_large");
    // Installers are not in git, so a fresh copy has none.
    if std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../server/site/download/latest.json").exists() { assert!(h.plain("download/latest.json").unwrap()["version"].is_string()); }
    assert_ne!(h.get("preview?u=https%3A%2F%2Flocalhost%2F").map_or_else(|e| e.status, |_| 200), 0, "the server itself answers");
    // A certificate that nobody vouches for is refused, and quietly.
    let name = s.url.replace("localhost", "127.0.0.1");
    assert!(Http::new(&name, None).get("state").unwrap_err().offline());
    an.pump(50); an.e.close();
}

#[test]
fn a_bad_connection() {
    let data = dir();
    let mut s = Server::at(0, Some(&data));
    let (port, mut an) = (s.port(), Me::setup(&s.url));
    let first = issue(&mut an, "trước khi mất mạng"); an.settle();
    s.stop();
    an.until("noticing", |m| m.e.net != Net::Online);
    // Work goes on, and survives closing the app.
    let id = issue(&mut an, "lúc mất mạng");
    let st = act::update(&an.e.store, &[first], |_| json!({"title": "đổi lúc mất mạng"})).unwrap(); an.e.step(st);
    an.pump(1500);
    let rx = an.e.step_now(act::plain("project.delete", json!({"id": Id::new()})));
    assert_eq!(an.e.unsent(), 3);
    let _ = rx;
    let home = an.dir.clone();
    an.e.close(); drop(an);
    let mut an = Me::open(home.clone());
    assert_eq!(an.e.phase, Phase::Ready, "opens from disk, with no server at all");
    assert_eq!((&*an.e.store.issues[&first].title, an.e.unsent()), ("đổi lúc mất mạng", 3));
    an.until("offline", |m| m.e.net == Net::Offline);
    let mut s = Server::at(port, Some(&data));
    an.e.wake();
    an.until("back online", |m| m.e.net == Net::Online && m.e.unsent() == 0);
    assert_eq!(an.e.store.issue_key(&an.e.store.issues[&id]), "BE-2");
    assert_eq!(&*an.e.store.base.issues[&first].title, "đổi lúc mất mạng");
    // Sent twice, counted once.
    let h = an.e.http().unwrap().clone();
    let (nid, st) = act::create(&an.e.store, "một lần thôi", json!({}), "", &[]);
    let body = json!({"id": Id::new(), "ops": st.ops});
    h.post("m", &body).unwrap();
    assert_eq!(h.post("m", &body).unwrap()["repeat"], true);
    an.until("one issue", |m| m.e.store.issues.contains_key(&nid));
    // Away for a while: only the difference comes back, and the disk copy is enough to start from.
    an.e.save_now(); an.e.close(); drop(an);
    let (_, st) = act::create(&raftmates_core::store::Store::default(), "của người khác", json!({}), "", &[]);
    let mut ops = st.ops; ops[0].args.as_object_mut().unwrap().remove("statusId");
    h.post("m", &json!({"id": Id::new(), "ops": ops})).unwrap();
    let mut an = Me::open(home.clone());
    an.until("the news", |m| m.e.store.issues.values().any(|i| &*i.title == "của người khác"));
    // Signing out leaves nothing behind.
    an.e.sign_out(); an.e.close();
    assert!(!home.join("cache.json").exists() && !home.join("session.json").exists() && !home.join("outbox.json").exists());
    s.stop();
    let _ = std::fs::remove_dir_all(data);
}

struct Writer { me: Me, pen: raftmates_core::pen::Pen, field: String, heard: usize }
impl Writer {
    fn open(me: Me, page: Id) -> Writer { let (pen, field) = raftmates_core::pen::Pen::new(&me.e, page); let heard = me.notices.len(); Writer { me, pen, field, heard } }
    fn hear(&mut self) { for n in &self.me.notices[self.heard..] { if let Some(t) = self.pen.hear(n, &self.field) { self.field = t; } } self.heard = self.me.notices.len(); }
    fn run(&mut self, ms: u64) { self.me.pump(ms); self.hear(); }
    fn add(&mut self, at: usize, s: &str) { let at = self.field.char_indices().nth(at).map_or(self.field.len(), |x| x.0); self.field.insert_str(at, s); }
    fn write(&mut self) { let f = self.field.clone(); self.pen.write(&mut self.me.e, &f); }
}
#[test]
fn two_people_write_in_one_page() {
    let mut s = Server::start();
    let mut an = Me::setup(&s.url);
    let mut binh = an.invite("Bình", "binh", "member");
    let i = issue(&mut an, "Vẽ bè"); an.settle();
    let (p, st) = act::new_project(&an.e.store, "Mạng", "🚣", "#ff6b35"); an.e.step(st);
    let (a, st) = act::new_page(&an.e.store, "Thiết kế", Some(p), None, ""); an.e.step(st);
    let (b, st) = act::new_page(&an.e.store, "Con thuyền", None, Some(a), "BE-1 và\n"); an.e.step(st);
    assert_eq!(an.e.store.pages[&b].project_id, Some(p));
    an.settle();
    binh.until("the pages", |m| m.e.store.pages.len() == 2 && m.e.store.pages[&b].refs == [i]);
    assert_eq!(query::naming(&binh.e.store, i)[0].id, b);
    // What I predicted is what the server decided, and undo walks back.
    let st = act::move_page(&an.e.store, b, None, None, None).unwrap(); an.e.step(st); an.settle();
    assert_eq!((an.e.store.pages[&b].parent_id, an.e.store.pages[&b].project_id), (None, None));
    an.e.undo(); an.settle(); assert_eq!((an.e.store.pages[&b].parent_id, an.e.store.pages[&b].project_id), (Some(a), Some(p)));
    assert!(act::move_page(&an.e.store, a, Some(b), None, None).is_none());
    let st = act::trash_page(&an.e.store, a).unwrap(); an.e.step(st); assert!(query::pages(&an.e.store, None, Some(p)).is_empty()); an.settle(); assert!(an.e.store.pages[&b].trashed_at.is_some());
    an.e.undo(); an.settle(); assert!(an.e.store.pages[&b].trashed_at.is_none());

    // Both write in the new page at once, a letter at a time, and nothing waits for anything.
    for m in [&mut an, &mut binh] { m.e.at(Some(a), true); m.e.load(a, false); m.until("the text", |m| m.e.store.fresh.contains(&a)); }
    let (mut an, mut binh) = (Writer::open(an, a), Writer::open(binh, a));
    let (x, y) = ("Con thuyền gỗ nhỏ. ".chars().collect::<Vec<_>>(), "Đàn cá bơi quanh. ".chars().collect::<Vec<_>>());
    an.add(0, "[]\n()"); an.write(); an.run(400); binh.run(400);
    assert_eq!(binh.field, "[]\n()");
    for n in 0..x.len().max(y.len()) {
        if let Some(c) = x.get(n) { let at = an.field.chars().position(|c| c == ']').unwrap(); an.add(at, &c.to_string()); }
        if let Some(c) = y.get(n) { let at = binh.field.chars().position(|c| c == ')').unwrap(); binh.add(at, &c.to_string()); }
        if n % 2 == 0 { an.write(); } if n % 3 == 0 { binh.write(); }
        an.run(12); binh.run(9);
    }
    for _ in 0..3 { an.write(); binh.write(); an.run(250); binh.run(250); }
    assert_eq!(an.field, "[Con thuyền gỗ nhỏ. ]\n(Đàn cá bơi quanh. )");
    assert_eq!(binh.field, an.field);

    // Without a connection both go on. An even closes the app; the words wait on disk.
    let (port, dir) = (s.port(), an.me.dir.clone());
    let _ = port;
    an.me.e.alone = true;
    let at = an.field.find("nhỏ").unwrap(); an.field.insert_str(at, "thật "); an.write(); an.field += "\nhết"; an.write();
    assert_eq!(an.me.e.unsent(), 1, "a write that has not left is replaced");
    binh.field = binh.field.replace("bơi", "lượn"); binh.write(); binh.run(300);
    an.me.e.alone = false; an.me.e.save_now(); let pending = an.me.e.store.pending.clone(); std::fs::write(dir.join("outbox.json"), serde_json::to_vec(&pending).unwrap()).unwrap();
    an.me.e.close(); drop(an);
    let mut an = Writer::open(Me::open(dir), a);
    assert!(an.field.contains("thật nhỏ") && an.field.ends_with("hết"));
    an.me.until("sent", |m| m.e.unsent() == 0 && m.e.net == Net::Online);
    an.run(300); binh.run(300);
    assert_eq!(an.field, "[Con thuyền gỗ thật nhỏ. ]\n(Đàn cá lượn quanh. )\nhết");
    assert_eq!(binh.field, an.field);
    // In the trash nothing can be written. My words stay in my field.
    let st = act::trash_page(&binh.me.e.store, a).unwrap(); binh.me.e.step(st); binh.me.settle();
    an.field += "!"; an.write(); an.run(400);
    assert!(an.field.ends_with("hết!") && !an.me.said().is_empty() && an.pen.dirty(&an.field));
    s.stop();
}

#[test]
fn they_talk() {
    use raftmates_core::{chat::{self, Ask, Said}, store::Want};
    let s = Server::start();
    let mut an = Me::setup(&s.url);
    let mut binh = an.invite("Bình", "binh", "viewer");
    let (a, b) = (an.e.store.me.unwrap(), binh.e.store.me.unwrap());
    let (room, st) = chat::new_room(&an.e.store, "Xàm xí", "🤪", "", None, None); an.e.step(st);
    an.settle(); binh.until("the room", |m| m.e.store.rooms.contains_key(&room));
    for m in [&mut an, &mut binh] { m.e.at(Some(room), false); m.e.look_in(room); m.until("the first page", |m| m.e.store.log(room).is_some()); }
    // Said at once, in order, and what I showed is what the server made of it.
    let blank = |m: &Message| Message { n: 0, created_at: 0, edited_at: m.edited_at.map(|_| 1), quote: m.quote.clone().map(|q| Glimpse { n: 0, at: 0, ..q }), ..m.clone() };
    let mut ids = vec![];
    for body in ["Chào cả nhà", "**Ai** rảnh tối nay?", "Đi ăn không :)"] { let (id, st) = chat::send(&an.e.store, room, Said { body, reply: ids.last().copied(), ..Said::default() }); an.e.step(st); ids.push(id); }
    let ask = Ask { q: "Ăn gì?".into(), opts: vec!["Bún bò".into(), "Phở".into()], multi: true, add: true, ..Ask::default() };
    let (poll, st) = chat::send(&an.e.store, room, Said { poll: Some(ask), ..Said::default() }); an.e.step(st); ids.push(poll);
    let step = |m: &mut Me, f: &dyn Fn(&store::Store, &Message) -> act::Step, id: Id| { let st = f(&m.e.store, &m.e.store.messages[&id].clone()); m.e.step(st); };
    step(&mut an, &|s, m| chat::edit(s, m, "Chào cả nhà!"), ids[0]);
    step(&mut an, &|s, m| chat::react(s, m, "🎉"), ids[0]);
    step(&mut an, &|s, m| chat::pin(s, m, true), ids[1]);
    step(&mut an, &|s, m| chat::vote(s, m, "o1").unwrap(), poll);
    step(&mut an, &|s, m| chat::vote(s, m, "o0").unwrap(), poll);
    step(&mut an, &|s, m| chat::add_choice(s, m, "Cơm tấm").unwrap(), poll);
    let mine: Vec<Message> = ids.iter().map(|i| blank(&an.e.store.messages[i])).collect();
    let pins = an.e.store.rooms[&room].pins.len();
    an.settle();
    // The quote of a message that was edited after it was quoted is the one of now.
    for (i, m) in ids.iter().zip(&mine) { let mut real = blank(&an.e.store.messages[i]); if *i == ids[1] { real.quote.as_mut().unwrap().text = "Chào cả nhà".into(); } assert_eq!(*m, real); }
    assert_eq!((pins, an.e.store.rooms[&room].pins.len(), an.e.store.rooms[&room].n), (1, 1, 4));
    assert_eq!(chat::messages(&an.e.store, room).iter().map(|m| (m.id, m.n)).collect::<Vec<_>>(), ids.iter().copied().zip(1..).collect::<Vec<_>>());
    binh.until("all of it", |m| m.e.store.messages.get(&poll).is_some_and(|x| x.poll.as_ref().unwrap().opts.len() == 3));
    for i in &ids { assert_eq!(binh.e.store.messages[i], an.e.store.messages[i]); }
    // Bình may only look at the work, but talks like everyone. An sees him write, then sees what he read.
    binh.e.at(Some(room), true); an.until("he writes", |m| chat::writing(&m.e.store, &m.e.people, room).len() == 1);
    assert_eq!(binh.e.store.unread(room), 4); binh.e.read_to(room, 3); assert_eq!(binh.e.store.unread(room), 1);
    let (r, m) = (an.e.store.rooms[&room].clone(), an.e.store.messages[&ids[2]].clone());
    an.until("he read", |x| chat::readers(&x.e.store, &r, &m).0.len() == 1); assert!(chat::readers(&an.e.store, &r, &an.e.store.messages[&poll]).0.is_empty());
    let (id, st) = chat::send(&binh.e.store, room, Said { body: &format!("{} mình rảnh", md::user_token("An", a)), ..Said::default() }); binh.e.step(st); binh.settle();
    an.until("a call", |m| chat::calls(&m.e.store, room).len() == 1); assert!(an.e.store.messages.contains_key(&id));

    // An is away. When he is back, all that was said is there, the marks too, and what he wrote meanwhile goes out after it.
    an.e.alone = true; let (late, st) = chat::send(&an.e.store, room, Said { body: "mới có mạng lại", ..Said::default() }); an.e.step(st);
    for n in 0..5 { let (_, st) = chat::send(&binh.e.store, room, Said { body: &format!("alo {n}"), ..Said::default() }); binh.e.step(st); }
    binh.settle(); binh.e.read_to(room, 10);
    an.e.alone = false; an.e.save_now(); let dir = an.dir.clone(); let pending = an.e.store.pending.clone(); std::fs::write(dir.join("outbox.json"), serde_json::to_vec(&pending).unwrap()).unwrap(); an.e.close(); drop(an);
    let mut an = Me::open(dir); assert_eq!(chat::messages(&an.e.store, room).last().map(|m| m.id), Some(late)); an.e.at(Some(room), false);
    an.until("all said", |m| m.e.unsent() == 0 && m.e.net == Net::Online); let l = chat::messages(&an.e.store, room); assert_eq!(l.iter().map(|m| m.n).collect::<Vec<_>>(), (1..=11).collect::<Vec<_>>()); assert_eq!(l[10].id, late);
    assert_eq!(an.e.store.seats[&mix(room, b)].read, 10);

    // A long room comes in pages, and a place far back brings what is around it.
    for n in 0..150 { let (_, st) = chat::send(&an.e.store, room, Said { body: &format!("dòng {n}"), ..Said::default() }); an.e.step(st); }
    an.until("sent", |m| m.e.unsent() == 0);
    let x = binh.dir.clone(); binh.e.close(); std::fs::remove_file(x.join("cache.json")).unwrap(); drop(binh); let mut binh = Me::open(x);
    binh.until("in", |m| m.e.store.rooms.contains_key(&room)); binh.e.page(room, Want::Latest); binh.until("the end", |m| m.e.store.log(room).is_some_and(|l| l.hi == 161 && l.lo == 102 && l.end));
    binh.e.page(room, Want::Before(102)); binh.until("more", |m| m.e.store.log(room).is_some_and(|l| l.lo == 42)); binh.e.page(room, Want::Around(5)); binh.until("the beginning", |m| m.e.store.log(room).is_some_and(|l| l.start && l.lo == 1));

    // What the server refuses is not lost: its words come back to me.
    let st = chat::update_room(room, json!({"archived": true})); an.e.step(st); an.settle(); let (_, st) = chat::send(&binh.e.store, room, Said { body: "quá muộn", ..Said::default() }); binh.e.step(st); binh.settle();
    assert!(binh.notices.iter().any(|n| matches!(n, Notice::Unsaid { room: r, text } if *r == room && text == "quá muộn"))); assert!(!chat::messages(&binh.e.store, room).iter().any(|m| m.n == 0));
    // A direct chat is there for the two of us alone, whoever starts it.
    let (id, st) = chat::direct(&binh.e.store, a).unwrap(); if let Some(st) = st { let _ = binh.e.step_now(st); } let _ = id; let (id, st) = chat::direct(&an.e.store, b).unwrap(); an.e.step(st.unwrap()); an.settle(); binh.until("the chat", |m| m.e.store.base.rooms.contains_key(&id));
}

#[test]
fn a_call_goes_through_the_server() {
    let s = Server::start();
    let mut an = Me::setup(&s.url);
    let mut binh = an.invite("Bình", "binh", "member");
    let (room, st) = raftmates_core::chat::new_room(&an.e.store, "Gọi", "", "", None, None); an.e.step(st);
    an.settle(); binh.until("the room", |m| m.e.store.rooms.contains_key(&room));
    an.e.sit(room, "aaaa1", ""); binh.e.sit(room, "bbbb1", "");
    for m in [&mut an, &mut binh] { m.until("both in", |m| m.e.calls.first().is_some_and(|c| c.who.len() == 2)); assert_eq!(m.e.pass, Some(true)); }
    let bag = |leg: &str, d: &[u8]| { let mut v = vec![1, leg.len() as u8]; v.extend(leg.as_bytes()); v.extend((d.len() as u32).to_be_bytes()); v.extend(d); v };
    let big = vec![9u8; 50_000];
    // Words and packets share one line, and neither is lost.
    for n in 0..8u8 { an.e.pass(bag("bbbb1", &[n; 300])); an.e.pass(bag("bbbb1", &big)); an.e.signal("bbbb1", "hi"); }
    let got = |m: &Me| m.notices.iter().filter_map(|n| if let Notice::Passed(b) = n { Some(b.clone()) } else { None }).collect::<Vec<_>>();
    binh.until("all of it", |m| got(m).len() == 16 && m.notices.iter().filter(|n| matches!(n, Notice::Signal { .. })).count() == 8);
    assert!(got(&binh).iter().step_by(2).zip(0..8u8).all(|(b, n)| *b == bag("aaaa1", &[n; 300])));
    binh.e.pass(bag("aaaa1", b"back")); an.until("the answer", |m| got(m) == [bag("bbbb1", b"back")]);
}

/// A space beside the first group, through the app's own way of talking to the server.
#[test]
fn a_space_is_a_group_of_its_own() {
    use raftmates_core::{chat::{self, Said}, io::{self, Way}};
    let s = Server::start();
    let mut an = Me::setup(&s.url);
    let mut binh = an.invite("Bình", "binh", "member");
    let secret = issue(&mut an, "Việc của nhóm đầu");
    an.settle(); binh.until("the issue", |m| m.e.store.issues.contains_key(&secret));
    let home = an.e.http().unwrap().clone();

    // Made in one go, and empty but for me.
    let v = home.post("spaces", &json!({"name": "Dự án riêng", "key": "DAR", "lang": "vi"})).unwrap();
    let url = io::beside(&s.url, v["id"].as_str().unwrap());
    let mut mine = Me::with(&url, &v);
    assert_eq!((mine.e.store.issues.len(), mine.e.store.users.len(), &*mine.e.store.ws().unwrap().name, mine.e.store.is_admin()), (0, 1, "Dự án riêng", true));
    // Both use the same machinery and neither sees the other, also when they look at a thing by its id.
    let id = issue(&mut mine, "Chỉ ở đây"); mine.settle();
    assert_eq!(mine.e.store.issue_key(&mine.e.store.issues[&id]), "DAR-1");
    an.pump(300);
    assert!(!an.e.store.issues.contains_key(&id) && !mine.e.store.issues.contains_key(&secret));
    let there = mine.e.http().unwrap().clone();
    for (h, i) in [(&home, id), (&there, secret)] { assert_eq!(h.get(&format!("issue/{i}")).unwrap_err().status, 404); }
    // A key of one opens nothing in the other.
    for (u, h) in [(&url, &home), (&s.url, &there)] { let e = Http::new(u, h.token.clone()).get("bootstrap").unwrap_err(); assert_eq!((e.status, &*e.code), (401, "signed_out")); }

    // A file goes up and comes back by the space's own address, and is nowhere else.
    let (f, data) = (Id::new(), vec![7u8; 300_000]);
    there.upload(f, &data, json!({"name": "a.bin", "kind": "file"}).as_object().unwrap().clone(), &io::Progress::default(), "").unwrap();
    assert_eq!(there.bytes(&format!("api/files/{f}"), 1 << 20, &|_| ()).unwrap(), data);
    assert_eq!(home.bytes(&format!("api/files/{f}"), 1 << 20, &|_| ()).unwrap_err().status, 404);
    assert!(there.plain("download/latest.json").is_ok() == home.plain("download/latest.json").is_ok(), "news of a newer app comes from the server, whichever space asks");

    // The invite link leads into the space alone. Whoever is on the server already needs no second password.
    let t = there.post("invites", &json!({"role": "member"})).unwrap()["token"].as_str().unwrap().to_string();
    let Some((u, Way::Join(k))) = io::read_link(&format!("{url}/join#{t}")) else { panic!("a link") };
    assert_eq!((&u, &k), (&url, &t));
    let v = binh.e.http().unwrap().post("spaces/join", &json!({"id": io::split(&u).1, "token": k})).unwrap();
    let mut b2 = Me::with(&url, &v);
    binh.until("word of the list", |m| m.notices.iter().any(|n| matches!(n, Notice::Spaces)));
    let (room, st) = chat::new_room(&mine.e.store, "Bàn riêng", "", "", None, None); mine.e.step(st); mine.settle();
    b2.until("the room", |m| m.e.store.rooms.contains_key(&room));
    let (_, st) = chat::send(&b2.e.store, room, Said { body: "nghe rõ", ..Said::default() }); b2.e.step(st); b2.settle();
    mine.e.look_in(room); mine.until("the words", |m| chat::messages(&m.e.store, room).iter().any(|m| &*m.body == "nghe rõ"));
    binh.pump(200); assert!(!binh.e.store.rooms.contains_key(&room));

    // Somebody who was never in the first group has an account in this space alone, and may make others from here.
    let chi = mine.invite("Chi", "chi", "member"); assert_eq!((chi.e.url(), chi.e.store.issues.len(), chi.e.store.users.len()), (&*url, 1, 3));
    let h = chi.e.http().unwrap(); assert_eq!(h.get("spaces").unwrap(), json!({"here": io::split(&url).1, "spaces": []}));
    assert_eq!(Http::new(&s.url, h.token.clone()).get("bootstrap").unwrap_err().status, 401);
    let v = h.post("spaces", &json!({"name": "Của Chi", "key": "CH", "lang": "vi"})).unwrap(); let own = Me::with(&io::beside(&url, v["id"].as_str().unwrap()), &v); assert_eq!(own.e.store.users.len(), 1);

    // It opens again from disk, by its own address.
    let d = b2.dir.clone(); b2.e.close(); drop(b2);
    let mut b2 = Me::open(d); assert_eq!((b2.e.phase, b2.e.url()), (Phase::Ready, &*url)); b2.until("back", |m| m.e.net == Net::Online);
    // Out of the space: this computer hears it, home stays signed in, and the folder goes.
    let him = b2.e.store.me.unwrap();
    mine.e.step(act::Step { ops: vec![raftmates_core::store::op("user.setActive", json!({"id": him, "active": false}))], ..Default::default() }); mine.settle();
    b2.until("out", |m| m.e.phase == Phase::Out);
    assert_eq!(binh.e.http().unwrap().post("spaces/open", &json!({"id": io::split(&url).1})).unwrap_err().code, "not_in");
    b2.e.abandon(); let d = b2.dir.clone(); b2.e.close(); drop(b2); assert!(!d.exists());
    binh.pump(100); assert_eq!(binh.e.phase, Phase::Ready);
    // A space that is deleted while I am in it is as good as signed out, and the app hears why.
    let v = home.post("spaces", &json!({"name": "Tạm", "key": "T", "lang": "vi"})).unwrap();
    let mut short = Me::with(&io::beside(&s.url, v["id"].as_str().unwrap()), &v);
    short.e.http().unwrap().post("close", &json!({"name": "Tạm"})).unwrap();
    short.until("gone", |m| m.e.phase == Phase::Out);
    assert_eq!(home.post("spaces/open", &json!({"id": v["id"]})).unwrap_err().code, "gone");
    // Signing out at home ends what was opened from there.
    an.e.sign_out(); mine.until("ended too", |m| m.e.phase == Phase::Out);
}
