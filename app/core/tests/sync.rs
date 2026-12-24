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
