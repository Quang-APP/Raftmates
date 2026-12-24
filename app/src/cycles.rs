//! Cycles: a short stretch of time with work the group agreed to finish.

use std::sync::Arc;

use raftmates_core::{act, query::{self, Progress}, *};
use gpui::{prelude::*, *};
use serde_json::json;

use crate::{app::*, dialogs::{Dialog, Form, Of, confirm, save}, field::Kind, icons::Icon, issues::id2, menu::{self, Spot, icon_item}, raft::{self, Scene, river}, shell::*, theme::*, ui::*};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum When { Over, Now, Next, Past }
pub fn when(k: &Cycle, today: &str) -> When { if k.completed_at.is_some() { When::Past } else if &*k.start_date > today { When::Next } else if &*k.end_date < today { When::Over } else { When::Now } }
fn share(k: &Cycle, today: &str) -> f32 { ((date::between(&k.start_date, today) + 1) as f32 / (date::between(&k.start_date, &k.end_date) + 1).max(1) as f32).clamp(0., 1.) }

pub fn cycle_form(be: &mut Be, k: Option<Arc<Cycle>>, w: &mut Window, cx: &mut Context<Be>) {
    let (a, b) = k.as_ref().map_or_else(|| act::suggest_cycle(&be.e.store, &date::today()), |k| (k.start_date.clone(), k.end_date.clone()));
    let id = k.as_ref().map(|k| k.id);
    let f = Form::new(if id.is_some() { t("Edit cycle", "Sửa cycle") } else { t("New cycle", "Cycle mới") }, if id.is_some() { t("Save", "Lưu") } else { t("Create", "Tạo") }, move |be, m, w, cx| {
        let s = |x: &str| m[x].as_str().unwrap_or("").to_string();
        let (a, b, name, goal) = (s("startDate"), s("endDate"), s("name"), s("goal"));
        if a > b { return crate::dialogs::wrong(be, error("dates", ""), cx); }
        if let Some(x) = act::cycle_clash(&be.e.store, id, &a, &b) { return crate::dialogs::wrong(be, t(format!("These days overlap with {}", x.title()), format!("Khoảng ngày này trùng với {}", x.title())), cx); }
        match id { Some(id) => { let s = act::set("cycle", id, json!({"startDate": a, "endDate": b, "name": name, "goal": goal})); save(be, s, w, cx, |_, _, _| {}); } None => { let (id, s) = act::new_cycle(&be.e.store, &a, &b, &name, &goal); save(be, s, w, cx, move |be, w, cx| be.go(Route::Cycle(id), w, cx)); } }
    }).with("startDate", t("First day", "Ngày đầu"), Of::Day(Some(a), false)).with("endDate", t("Last day", "Ngày cuối"), Of::Day(Some(b), false))
        .text(be, "name", t("Name (optional)", "Tên (không bắt buộc)"), k.as_ref().map_or("", |k| &k.name), Kind::Line, t("Left empty, it gets a number.", "Để trống sẽ được đánh số."), w, cx)
        .text(be, "goal", t("What should be true at the end?", "Kết thúc thì phải đạt được gì?"), k.as_ref().map_or("", |k| &k.goal), Kind::Text, "", w, cx);
    f.open(be, w, cx);
}
use raftmates_core::lang::error;

impl Be {
    fn stat(&self, k: &Cycle) -> Progress {
        let l: Vec<_> = self.s().issues.values().filter(|i| i.cycle_id == Some(k.id)).cloned().collect();
        match &k.stats { Some(s) => Progress { done: s.done as usize, started: 0, total: s.total as usize }, None => query::progress(&l, self.s()) }
    }
    pub fn cycles(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let today = date::today();
        let all = query::cycles(self.s());
        let tools = div().when(self.can(), |d| d.child(btn("new-cycle", Look::Main).h(px(29.)).child(ic(Icon::PLUS_BOLD, 12.)).child(t("New cycle", "Cycle mới")).on_click(cx.listener(|be, _, w, cx| cycle_form(be, None, w, cx)))));
        let top = self.top("Cycle", tools, window, cx);
        if all.is_empty() { return col().size_full().child(top).child(empty(Scene::Calm, t("One trip at a time", "Đi từng chuyến một"), t("A cycle is a week or two with a short list of work everyone agrees to finish. Whatever is left moves on to the next one.", "Cycle là một hai tuần với danh sách việc ngắn mà cả nhóm hẹn nhau làm xong. Việc còn lại sẽ chuyển sang cycle sau."))); }
        let mut p = col().w_full().max_w(px(900.)).mx_auto().px(px(26.)).pb(px(60.));
        for (w, name) in [(When::Over, t("Time is up", "Đã hết giờ")), (When::Now, t("Now", "Đang chạy")), (When::Next, t("Coming up", "Sắp tới")), (When::Past, t("Finished", "Đã xong"))] {
            let mut l: Vec<_> = all.iter().filter(|k| when(k, &today) == w).collect();
            if w == When::Past { l.reverse(); }
            if l.is_empty() { continue; }
            p = p.child(div().pt(px(24.)).pb(px(8.)).font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).when(w == When::Over, |d| d.text_color(c.bad)).child(name));
            for k in l {
                let (id, s) = (k.id, self.stat(k));
                p = p.child(col().id(id2("cy", id)).mb(px(10.)).px(px(18.)).py(px(13.)).gap(px(5.)).rounded(px(13.)).border_1().border_color(if w == When::Over { c.bad.opacity(0.5) } else { c.line }).bg(c.card).cursor_pointer().hover(move |s| s.border_color(c.line2).shadow_md()).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Cycle(id), w, cx)))
                    .child(row().gap(px(10.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.5)).child(k.title())).child(div().text_color(c.ink3).child(format!("{} – {}", date::show(&k.start_date), date::show(&k.end_date)))).child(div().flex_1()).child(div().text_color(c.ink3).child(format!("{}/{}", s.done, s.total))))
                    .when(!k.goal.is_empty(), |d| d.child(div().text_color(c.ink2).line_clamp(2).child(k.goal.to_string())))
                    .when(w != When::Next, |d| d.child(div().pt(px(4.)).child(river(s.part(), if s.total > 0 { s.started as f32 / s.total as f32 } else { 0. }, (w == When::Now).then(|| share(k, &today)), w == When::Past)))));
            }
        }
        col().size_full().child(top).child(scroller("cycles", &self.scroll, p))
    }
    pub fn cycle(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(k) = self.s().cycles.get(&id).cloned() else { return div() };
        let today = date::today();
        let w = when(&k, &today);
        let fav = self.s().favorites.values().any(|f| f.target_id == id && Some(f.user_id) == self.me());
        let tools = row().gap(px(4.)).child(btn("all-cycles", Look::Quiet).h(px(28.)).child(t("All cycles", "Các cycle")).on_click(cx.listener(|be, _, w, cx| be.go(Route::Cycles, w, cx))))
            .when(self.can() && matches!(w, When::Over | When::Now), |d| d.child(btn("finish", if w == When::Over { Look::Main } else { Look::Plain }).h(px(28.)).child(ic(Icon::FLAG_CHECKERED, 14.)).child(t("Finish", "Kết thúc")).on_click(cx.listener(move |be, _, w, cx| { be.show(Dialog::Finish { cycle: id, next: true, busy: false, error: None }, cx); let f = be.focus.clone(); w.focus(&f, cx); }))))
            .child(icon_btn("fav", if fav { Icon::STAR_FILL } else { Icon::STAR }, if fav { t("Remove from favourites", "Bỏ khỏi yêu thích") } else { t("Add to favourites", "Thêm vào yêu thích") }, "").when(fav, |d| d.text_color(c.gold)).on_click(cx.listener(move |be, _, w, cx| { let s = act::favorite(&be.e.store, FavKind::Cycle, id); be.quiet(s, w, cx); })))
            .when(self.can(), |d| d.child(icon_btn("more", Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").child(spot("more")).on_click(cx.listener(move |be, _, w, cx| cycle_menu(be, id, w, cx)))));
        let title = row().gap(px(8.)).child(k.title()).child(div().font_weight(FontWeight::NORMAL).text_size(px(12.5)).text_color(c.ink3).child(format!("{} – {}", date::show(&k.start_date), date::show(&k.end_date))));
        let p = self.stat(&k);
        let l: Vec<_> = self.s().issues.values().filter(|i| i.cycle_id == Some(id) && i.trashed_at.is_none()).cloned().collect();
        // Who has how much.
        let mut people: Vec<(Option<Id>, usize, usize)> = vec![];
        for i in &l { let t = self.e.store.kind_of(i); if t == StatusType::Canceled { continue; } let at = match people.iter().position(|x| x.0 == i.assignee_id) { Some(n) => n, None => { people.push((i.assignee_id, 0, 0)); people.len() - 1 } }; people[at].2 += 1; if t == StatusType::Done { people[at].1 += 1; } }
        people.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
        let head = row().flex_none().items_start().gap(px(30.)).px(px(22.)).py(px(14.)).border_b_1().border_color(c.line)
            .child(col().flex_1().min_w_0().gap(px(3.)).when(!k.goal.is_empty(), |d| d.child(div().font_weight(FontWeight::MEDIUM).text_size(px(14.5)).child(k.goal.to_string()))).child(river(p.part(), if p.total > 0 { p.started as f32 / p.total as f32 } else { 0. }, match w { When::Now => Some(share(&k, &today)), When::Over => Some(1.), _ => None }, false))
                .child(div().text_size(px(12.5)).text_color(c.ink3).child(match w { When::Now => { let n = date::between(&today, &k.end_date); let left = if n > 0 { plural(n as usize, "day left", "days left", "ngày nữa") } else { t("last day", "ngày cuối").into() }; t(format!("{} of {} done, {left}", p.done, p.total), format!("Xong {} trên {}, còn {left}", p.done, p.total)) } _ => t(format!("{} of {} done", p.done, p.total), format!("Xong {} trên {}", p.done, p.total)) })))
            .when(!people.is_empty(), |d| d.child(col().flex_none().w(px(210.)).gap(px(5.)).children(people.iter().take(5).map(|(u, a, b)| { let u = u.and_then(|u| self.s().users.get(&u)); row().gap(px(7.)).text_size(px(12.)).child(avatar(u.map(|u| &**u), 19.)).child(line(u.map_or(t("No one yet", "Chưa có ai").to_string(), |u| u.name.to_string())).w(px(80.))).child(div().flex_1().h(px(5.)).rounded_full().bg(c.bg3).child(div().h_full().rounded_full().bg(c.water).w(relative(*a as f32 / *b as f32)))).child(div().text_color(c.ink3).child(format!("{a}/{b}"))) }))))
            .when(!l.is_empty() && w != When::Next, |d| d.child(burn(query::burnup(&k, self.s(), &today))));
        col().size_full().child(self.top(title, tools, window, cx)).child(head).child(self.issues_view(window, cx))
    }
    pub fn finish(&self, id: Id, next: bool, busy: bool, error: Option<String>, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(k) = self.s().cycles.get(&id).cloned() else { return div() };
        let p = self.stat(&k);
        let open = self.s().issues.values().filter(|i| i.cycle_id == Some(id) && i.trashed_at.is_none() && self.e.store.kind_of(i).open()).count();
        let other = query::cycles(self.s()).into_iter().find(|x| x.id != id && x.completed_at.is_none() && x.start_date > k.start_date);
        let pick = |on: bool, name: String, words: &'static str, v: bool| row().id(SharedString::from(name.clone())).gap(px(11.)).p(px(12.)).rounded(px(10.)).border_1().border_color(if on { c.water } else { c.line }).when(on, |d| d.bg(c.water_soft)).cursor_pointer().child(div().size(px(15.)).rounded_full().border_1().border_color(if on { c.water } else { c.line2 }).flex().items_center().justify_center().when(on, |d| d.child(dot(c.water, 8.)))).child(col().child(div().font_weight(FontWeight::MEDIUM).child(name)).child(div().text_size(px(12.)).text_color(c.ink3).child(words))).on_click(cx.listener(move |be, _, _, cx| { if let Some(Dialog::Finish { next, .. }) = &mut be.dialog { *next = v; } cx.notify(); }));
        let words = if open > 0 { t(format!("{} of {} done. What about the {open} left?", p.done, p.total), format!("Xong {} trên {}. Còn {open} việc dở thì sao?", p.done, p.total)) } else { t(format!("{} of {} done. Nothing is left over.", p.done, p.total), format!("Xong {} trên {}. Không còn việc dở.", p.done, p.total)) };
        let name = k.title();
        sheet().w(px(460.)).child(row().px(px(20.)).pt(px(17.)).pb(px(8.)).child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(16.)).child(t(format!("Finish {name}"), format!("Kết thúc {name}")))))
            .child(col().px(px(20.)).gap(px(10.)).child(div().text_color(c.ink2).child(words)).when(open > 0, |d| d.child(pick(next, other.as_ref().map_or(t("Move to a new cycle", "Chuyển sang cycle mới").into(), |o| t(format!("Move to {}", o.title()), format!("Chuyển sang {}", o.title()))), if other.is_some() { t("Nothing gets lost.", "Không việc nào bị bỏ quên.") } else { t("It starts the day after this one.", "Bắt đầu ngay ngày hôm sau.") }, true)).child(pick(!next, t("Take them out of cycles", "Đưa ra ngoài cycle").into(), t("They stay in the backlog.", "Vẫn nằm trong danh sách chung."), false))).when_some(error, |d, e| d.child(div().text_color(c.bad).child(e))))
            .child(row().justify_end().gap(px(8.)).px(px(20.)).py(px(15.)).child(btn("not-yet", Look::Quiet).child(t("Not yet", "Chưa")).on_click(cx.listener(|be, _, w, cx| be.close_dialog(w, cx)))).child(btn("finish-it", Look::Main).when(busy, |d| d.opacity(0.6)).child(t("Finish", "Kết thúc")).on_click(cx.listener(move |be, _, w, cx| {
                if busy { return; }
                if let Some(Dialog::Finish { busy, error, .. }) = &mut be.dialog { (*busy, *error) = (true, None); }
                let s = act::plain("cycle.complete", json!({"id": id, "moveTo": if next { json!("next") } else { json!(null) }}));
                be.send(s, w, cx, move |be, r, w, cx| match r { Ok(()) => { be.go(Route::Cycles, w, cx); be.show(Dialog::Landed { done: p.done, total: p.total }, cx); be.cheer(true, w, cx); } Err(e) => if let Some(Dialog::Finish { busy, error, .. }) = &mut be.dialog { (*busy, *error) = (false, Some(e.text())); } });
            }))))
    }
}
fn cycle_menu(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, Spot::Named("more".into()), None, std::rc::Rc::new(move |be, _| {
        let mut v = vec![icon_item(Icon::PENCIL_SIMPLE, t("Edit", "Sửa"), move |be, w, cx| { let k = be.s().cycles.get(&id).cloned(); cycle_form(be, k, w, cx); })];
        if be.s().cycles.get(&id).is_some_and(|k| k.completed_at.is_some()) && be.admin() { v.push(icon_item(Icon::ARROW_COUNTER_CLOCKWISE, t("Open again", "Mở lại"), move |be, w, cx| be.send(act::plain("cycle.reopen", json!({"id": id})), w, cx, |be, r, _, cx| if let Err(e) = r { be.bad(e.text(), cx); }))); }
        v.push(icon_item(Icon::TRASH, t("Delete", "Xóa"), move |be, w, cx| confirm(be, t("Delete this cycle?", "Xóa cycle này?"), t("Its issues stay, only without a cycle.", "Issue vẫn còn, chỉ là không thuộc cycle nào."), t("Delete", "Xóa"), w, cx, move |be, w, cx| { be.go(Route::Cycles, w, cx); let s = act::delete("cycle", id); be.act(s, w, cx); })).bad());
        v
    }), w, cx);
}
/// Planned against finished, day by day. The gap between the lines is what is left.
fn burn(p: Vec<(usize, usize)>) -> Div {
    let c = th();
    let Some(last) = p.last().copied() else { return div() };
    let leg = |k: Hsla, s: String| row().gap(px(5.)).child(div().w(px(10.)).h(px(3.)).rounded_full().bg(k)).child(s);
    col().flex_none().w(px(230.)).gap(px(5.)).child(canvas(|_, _, _| (), move |b, _, w, _| {
        let max = p.iter().map(|x| x.0).max().unwrap_or(1).max(1) as f32;
        let (n, wide, high) = (p.len(), f32::from(b.size.width), f32::from(b.size.height) - 4.);
        let at = |i: usize, v: usize| point(b.left() + px(if n < 2 { 0. } else { i as f32 / (n - 1) as f32 * wide }), b.top() + px(3. + (high - 3.) * (1. - v as f32 / max)));
        w.paint_quad(fill(Bounds::new(point(b.left(), b.bottom() - px(1.)), size(b.size.width, px(1.))), c.line2));
        if n > 1 {
            let mut a = PathBuilder::fill(); a.move_to(point(b.left(), b.bottom())); for (i, v) in p.iter().enumerate() { a.line_to(at(i, v.1)); } a.line_to(point(b.right(), b.bottom())); a.close(); if let Ok(a) = a.build() { w.paint_path(a, c.water.opacity(0.18)); }
            for (k, pick) in [(c.ink3, 0), (c.water, 1)] { let mut l = PathBuilder::stroke(px(2.)); for (i, v) in p.iter().enumerate() { let q = at(i, if pick == 0 { v.0 } else { v.1 }); if i == 0 { l.move_to(q) } else { l.line_to(q) } } if let Ok(l) = l.build() { w.paint_path(l, k); } }
        }
        for (v, k) in [(last.0, c.ink3), (last.1, c.water)] { let q = if n > 1 { at(n - 1, v) } else { at(0, v) }; w.paint_quad(fill(Bounds::centered_at(q, size(px(6.), px(6.))), k).corner_radii(px(3.))); }
    }).w_full().h(px(72.))).child(row().gap(px(14.)).text_size(px(11.5)).text_color(c.ink3).child(leg(c.ink3, t(format!("Planned {}", last.0), format!("Đã xếp {}", last.0)))).child(leg(c.water, t(format!("Done {}", last.1), format!("Xong {}", last.1)))))
}
#[allow(unused)]
fn unused() { let _ = raft::logo; }
#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use super::*;
    #[test]
    fn when_a_cycle_is() {
        let k = |a: &str, b: &str, d: Option<i64>| Cycle { id: Id::new(), number: 1, name: "".into(), goal: "".into(), start_date: a.into(), end_date: b.into(), completed_at: d, stats: None };
        let t = "2026-12-24";
        assert_eq!([when(&k("2026-12-20", "2026-12-23", None), t), when(&k("2026-12-24", "2026-12-24", None), t), when(&k("2026-12-25", "2026-12-30", None), t), when(&k("2026-12-20", "2026-12-30", Some(1)), t)], [When::Over, When::Now, When::Next, When::Past]);
        assert_eq!((share(&k("2026-12-24", "2026-12-24", None), t), share(&k("2026-12-15", "2026-12-24", None), "2026-12-19")), (1.0, 0.5));
    }
}
