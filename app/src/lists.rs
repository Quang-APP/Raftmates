//! The pages that are a list of issues and little else: all of them, a saved view, and the trash.

use std::rc::Rc;

use raftmates_core::{act, *};
use gpui::{prelude::*, *};

use crate::{app::*, dialogs::{confirm, view_form}, icons::Icon, issues::id2, menu::{self, Spot, icon_item}, raft::Scene, shell::*, theme::*, ui::*};

impl Be {
    pub fn all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        col().size_full().child(self.top(t("All issues", "Mọi issue"), div(), window, cx)).child(self.issues_view(window, cx))
    }
    pub fn saved(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(v) = self.s().views.get(&id).cloned() else { return div() };
        let own = Some(v.owner_id) == self.me() || v.shared && self.admin();
        let fav = self.s().favorites.values().any(|f| f.target_id == id);
        let tools = row().gap(px(4.)).child(icon_btn("fav", if fav { Icon::STAR_FILL } else { Icon::STAR }, if fav { t("Remove from favourites", "Bỏ khỏi yêu thích") } else { t("Add to favourites", "Thêm vào yêu thích") }, "").when(fav, |d| d.text_color(c.gold)).on_click(cx.listener(move |be, _, w, cx| { let s = act::favorite(&be.e.store, FavKind::View, id); be.quiet(s, w, cx); })))
            .when(own, |d| d.child(icon_btn("more", Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").child(spot("more")).on_click(cx.listener(move |be, _, w, cx| menu::open(be, Spot::Named("more".into()), None, Rc::new(move |_, _| vec![
                icon_item(Icon::PENCIL_SIMPLE, t("Edit", "Sửa"), move |be, w, cx| if let Some(v) = be.s().views.get(&id).cloned() { let c = v.config.clone(); view_form(be, Some(v), c, w, cx); }),
                icon_item(Icon::TRASH, t("Delete", "Xóa"), move |be, w, cx| { let shared = be.s().views.get(&id).is_some_and(|v| v.shared); confirm(be, t("Delete this view?", "Xóa bộ lọc này?"), if shared { t("Everyone in the group uses it. The issues stay.", "Cả nhóm đang dùng bộ lọc này. Issue vẫn còn nguyên.") } else { t("The issues stay.", "Issue vẫn còn nguyên.") }, t("Delete", "Xóa"), w, cx, move |be, w, cx| { be.go(Route::All, w, cx); let s = act::delete("view", id); be.quiet(s, w, cx); }); }).bad(),
            ]), w, cx)))));
        let title = row().gap(px(6.)).child(crate::emoji::icon_of("view", id, &v.icon, 19., 28., own, cx)).child(line(v.name.to_string())).when(!v.shared, |d| d.child(div().text_color(c.ink3).child(ic(Icon::LOCK_SIMPLE, 13.))));
        col().size_full().child(self.top(title, tools, window, cx)).child(self.issues_view(window, cx))
    }
    pub fn trash_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let mut l: Vec<_> = self.s().issues.values().filter(|i| i.trashed_at.is_some()).cloned().collect();
        l.sort_by_key(|i| (-i.trashed_at.unwrap_or(0), i.id));
        // Only the page that was thrown away itself: what lay in it comes back with it.
        let mut ps: Vec<_> = self.s().pages.values().filter(|p| p.trashed_at.is_some() && p.parent_id.and_then(|x| self.s().pages.get(&x)).is_none_or(|x| x.trashed_at != p.trashed_at)).cloned().collect();
        ps.sort_by_key(|p| (-p.trashed_at.unwrap_or(0), p.id));
        let all: Vec<Id> = l.iter().map(|i| i.id).collect();
        let tools = div().when(!l.is_empty() && self.admin(), |d| d.child(btn("empty", Look::Quiet).h(px(28.)).child(t("Empty it", "Dọn sạch")).on_click(cx.listener(move |be, _, w, cx| menu::purge(be, all.clone(), w, cx)))));
        let top = self.top(t("Trash", "Thùng rác"), tools, window, cx);
        if l.is_empty() && ps.is_empty() { return col().size_full().child(top).child(empty(Scene::Calm, t("Nothing overboard", "Không có gì rơi xuống nước"), t("Deleted issues and documents wait here for 30 days.", "Issue và tài liệu đã xóa nằm ở đây 30 ngày."))); }
        let (now, can, admin, o) = (date::now(), self.can(), self.admin(), self.scroll.offset());
        let left = move |at: Option<Ms>| { let left = (30 - (now - at.unwrap_or(now)) / 86_400_000).max(0); div().flex_none().text_size(px(12.)).text_color(c.ink3).child(t(format!("{} left", plural(left as usize, "day", "days", "")), format!("còn {left} ngày"))) };
        let (some, any) = (!l.is_empty(), !ps.is_empty());
        let list = col().rounded(px(12.)).border_1().border_color(c.line).overflow_hidden().children(l.into_iter().enumerate().map(|(n, i)| {
            let id = i.id;
            glide(id, o, row().id(id2("tr", id)).h(px(44.)).px(px(14.)).gap(px(10.)).when(n > 0, |d| d.border_t_1().border_color(c.line)).hover(move |s| s.bg(c.bg2))
                .child(status_at(self.s(), &i, 15.)).child(div().flex_none().w(px(62.)).text_size(px(12.)).text_color(c.ink3).child(self.e.store.issue_key(&i))).child(line(i.title.to_string()).flex_1())
                .child(left(i.trashed_at))
                .when(can, |d| d.child(btn(id2("tb", id), Look::Plain).h(px(27.)).child(ic(Icon::ARROW_COUNTER_CLOCKWISE, 13.)).child(t("Bring back", "Lấy lại")).on_click(cx.listener(move |be, _, w, cx| { let s = act::restore(&[id]); let l = s.label.clone(); be.quiet(s, w, cx); be.say(l, cx); }))))
                .when(admin, |d| d.child(icon_btn(id2("tx", id), Icon::TRASH, t("Delete for good", "Xóa hẳn"), "").on_click(cx.listener(move |be, _, w, cx| menu::purge(be, vec![id], w, cx))))))
        }));
        let pages = col().rounded(px(12.)).border_1().border_color(c.line).overflow_hidden().children(ps.into_iter().enumerate().map(|(n, p)| {
            let id = p.id;
            glide(id, o, row().id(id2("tr", id)).h(px(44.)).px(px(14.)).gap(px(10.)).when(n > 0, |d| d.border_t_1().border_color(c.line)).hover(move |s| s.bg(c.bg2)).cursor_pointer().on_click(cx.listener(move |be, _, w, cx| be.go(Route::Page(id), w, cx)))
                .child(crate::doc::sign(&p.icon, 16.)).child(line(act::page_name(&p.title)).flex_1()).child(left(p.trashed_at))
                .when(can, |d| d.child(btn(id2("tb", id), Look::Plain).h(px(27.)).child(ic(Icon::ARROW_COUNTER_CLOCKWISE, 13.)).child(t("Bring back", "Lấy lại")).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); let s = act::restore_page(&be.e.store, id); let l = s.label.clone(); be.quiet(s, w, cx); be.say(l, cx); }))))
                .when(admin, |d| d.child(icon_btn(id2("tx", id), Icon::TRASH, t("Delete for good", "Xóa hẳn"), "").on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); crate::doc::purge(be, id, w, cx); })))))
        }));
        let page = self.page_col(900.).pt(px(22.)).pb(px(60.)).gap(px(14.)).child(div().text_color(c.ink3).child(t("Deleted for good after 30 days.", "Sẽ bị xóa hẳn sau 30 ngày."))).when(some, |d| d.child(list)).when(any, |d| d.child(div().pt(px(6.)).font_weight(FontWeight::SEMIBOLD).child(t("Documents", "Tài liệu"))).child(pages));
        col().size_full().child(top).child(scroller("trash", &self.scroll, page))
    }
}
