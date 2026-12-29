//! Bullets and numbering.

use crate::access;
use crate::{ListKind, Op};
use rt_document::{ListDef, ListId, ListRef, Marker, ParaProps, Paragraph, Position};
use std::collections::BTreeMap;

/// An id no list uses yet.
pub(crate) fn free_id(lists: &BTreeMap<ListId, ListDef>) -> ListId {
    let after_last = lists.keys().next_back().map_or(Some(1), |id| id.0.checked_add(1));
    ListId(after_last.unwrap_or_else(|| (1..u32::MAX).find(|n| !lists.contains_key(&ListId(*n))).unwrap_or(1)))
}

fn kind_of(def: &ListDef, level: u8) -> Option<ListKind> {
    match def.levels.get(usize::from(level))?.marker {
        Marker::Bullet(_) => Some(ListKind::Bullets),
        Marker::Number { .. } => Some(ListKind::Numbers),
        Marker::None => None,
    }
}

impl Op<'_> {
    pub(crate) fn kind_at(&self, p: &Paragraph) -> Option<ListKind> {
        let list = self.tx.doc.list_of(p)?;
        kind_of(self.tx.doc.lists.get(&list.list)?, list.level)
    }

    /// Paragraph before the first selected one.
    fn previous(&self) -> Option<&Paragraph> {
        let start = self.sel.ordered().0;
        let path = access::step_paragraph(self.tx.doc, start.story, &start.path, true)?;
        access::paragraph(self.tx.doc, &Position { path, offset: 0, story: start.story })
    }

    pub(crate) fn toggle_list(&mut self, kind: ListKind) {
        let selected = self.selected();
        let all = selected.iter().all(|(at, _)| access::paragraph(self.tx.doc, at).and_then(|p| self.kind_at(p)) == Some(kind));
        if all {
            let sel = self.sel.clone();
            for (at, _) in selected {
                self.sel.head = at;
                self.leave_list();
            }
            self.sel = sel;
            return;
        }
        // Go on with the list just above when it is of the same kind.
        let above = self.previous().filter(|p| self.kind_at(p) == Some(kind)).and_then(|p| self.tx.doc.list_of(p));
        let id = above.map(|l| l.list).unwrap_or_else(|| {
            let mut lists = (*self.tx.doc.lists).clone();
            let id = free_id(&lists);
            lists.insert(id, if kind == ListKind::Bullets { ListDef::bullets() } else { ListDef::numbers() });
            self.tx.lists(lists);
            id
        });
        let styled: Vec<bool> =
            selected.iter().map(|(at, _)| access::paragraph(self.tx.doc, at).is_some_and(|p| self.tx.doc.list_of(p).is_some())).collect();
        let mut listed = styled.into_iter();
        self.each_paragraph(&mut |p, _| {
            let level = p.list.map_or(0, |l| l.level);
            if !listed.next().unwrap_or(false) {
                // The level gives the indents from now on.
                p.props.indent_start = None;
                p.props.indent_first = None;
            }
            p.list = Some(ListRef { list: id, level, restart: None });
        });
    }

    pub(crate) fn list_level(&mut self, by: i8) {
        let levels: Vec<Option<ListRef>> =
            self.selected().iter().map(|(at, _)| access::paragraph(self.tx.doc, at).and_then(|p| self.tx.doc.list_of(p))).collect();
        let mut levels = levels.into_iter();
        self.each_paragraph(&mut |p, _| {
            if let Some(list) = levels.next().flatten() {
                let level = (i16::from(list.level) + i16::from(by)).clamp(0, 8) as u8;
                p.list = Some(ListRef { level, ..list });
                p.props = ParaProps { indent_start: None, indent_first: None, ..p.props.clone() };
            }
        });
    }

    pub(crate) fn restart_list(&mut self, at: Option<u32>) {
        let head = self.sel.ordered().0.clone();
        let Some(list) = access::paragraph(self.tx.doc, &head).and_then(|p| self.tx.doc.list_of(p)) else { return };
        if let Some(p) = self.tx.para_mut(&head) {
            p.list = Some(ListRef { restart: at, ..list });
        }
    }

    /// Moves the current list, from here on, into the nearest list above of the same kind.
    pub(crate) fn continue_list(&mut self) {
        let start = self.sel.ordered().0.clone();
        let Some(current) = access::paragraph(self.tx.doc, &start) else { return };
        let (Some(list), Some(kind)) = (self.tx.doc.list_of(current), self.kind_at(current)) else { return };
        let mut above = None;
        let mut following = Vec::new();
        access::walk_story(self.tx.doc, start.story, &mut |path, p| {
            let Some(l) = self.tx.doc.list_of(p) else { return };
            if *path < start.path {
                if l.list != list.list && self.kind_at(p) == Some(kind) {
                    above = Some(l.list);
                }
            } else if l.list == list.list {
                following.push((Position { story: start.story, path: path.clone(), offset: 0 }, l));
            }
        });
        let Some(above) = above else {
            // Same list already: dropping a restart is enough.
            return self.restart_list(None);
        };
        for (at, l) in following {
            if let Some(p) = self.tx.para_mut(&at) {
                p.list = Some(ListRef { list: above, restart: None, ..l });
            }
        }
    }
}
