//! My hand on a page's text while others may be writing in it too.

use crate::{engine::{Engine, Notice}, merge::{Draft, merge}, model::Id};

pub struct Pen { pub page: Id, pub draft: Draft }
impl Pen {
    /// Begins with what is here, and with writes of mine that have not reached the server yet. Gives the text to show.
    pub fn new(e: &Engine, page: Id) -> (Pen, String) {
        let d = e.store.base.descriptions.get(&page);
        let mut draft = Draft::new(d.map_or(0, |d| d.version), d.and_then(|d| d.doc.as_deref()).unwrap_or(""));
        let mut text = draft.base.clone();
        for (id, was, doc) in e.writes(page) { text = merge(&was, &text, &doc); draft.wrote(id, &text); }
        (Pen { page, draft }, text)
    }
    pub fn dirty(&self, field: &str) -> bool { !self.draft.clean(field.trim_end()) }
    pub fn write(&mut self, e: &mut Engine, field: &str) {
        let field = field.trim_end();
        if self.draft.clean(field) { return; }
        let over = e.waiting_write(self.page).filter(|w| self.draft.sent.last().is_some_and(|s| s.id == *w));
        let (base, was) = self.draft.from(over.is_some());
        let was = was.to_string();
        let id = e.write_page(self.page, over, base, &was, field);
        self.draft.wrote(id, field);
    }
    /// What my field should hold after this news, if that is something else than now.
    pub fn hear(&mut self, n: &Notice, field: &str) -> Option<String> {
        match n {
            Notice::Text { page, version, text, mine } if *page == self.page => self.draft.news(*version, text, *mine, field),
            Notice::Unwritten { page, write, lost } if *page == self.page => { if *lost { self.draft.lost(*write); } else { self.draft.refused(*write); } None }
            _ => None,
        }
    }
}
