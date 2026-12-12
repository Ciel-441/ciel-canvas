//! Command palette (Ctrl/Cmd+K or "/"): fuzzy search over every object, part, link and action.

use crate::overlay::escape_html;
use crate::world::{NodeId, World};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement, HtmlInputElement, KeyboardEvent};

#[derive(Clone)]
pub enum Pick {
    Focus(NodeId),
    Url(String),
    Home,
    List,
    Help,
    Stats,
}

struct Entry {
    group: &'static str,
    title: String,
    sub: String,
    hay: String,
    pick: Pick,
}

struct State {
    root: HtmlElement,
    input: HtmlInputElement,
    list: HtmlElement,
    entries: Vec<Entry>,
    shown: Vec<usize>,
    sel: usize,
    open: bool,
    last_focus: Option<Element>,
    on_pick: Rc<dyn Fn(Pick)>,
}

pub struct Palette {
    st: Rc<RefCell<State>>,
}

/// Subsequence match: higher is better, None if `q` is not in `hay` in order.
/// Contiguous hits and hits at word starts score extra; an exact substring wins outright.
fn score(hay: &str, q: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    if let Some(pos) = hay.find(q) {
        let word_start = pos == 0 || !hay.as_bytes()[pos - 1].is_ascii_alphanumeric();
        return Some(1000 - pos as i32 + if word_start { 200 } else { 0 });
    }
    let mut s = 0;
    let mut prev: Option<usize> = None;
    let mut it = hay.char_indices();
    for qc in q.chars() {
        let (i, _) = it.by_ref().find(|&(_, c)| c == qc)?;
        s += if prev.map(|p| p + 1 == i).unwrap_or(false) { 8 } else { 1 };
        if i == 0 || !hay.as_bytes()[i - 1].is_ascii_alphanumeric() {
            s += 5;
        }
        prev = Some(i);
    }
    Some(s)
}

impl State {
    fn render(&mut self) {
        let q = self.input.value().trim().to_lowercase();
        let mut hits: Vec<(i32, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| score(&e.hay, &q).map(|s| (s, i)))
            .collect();
        if !q.is_empty() {
            hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        }
        self.shown = hits.into_iter().map(|(_, i)| i).take(40).collect();
        self.sel = 0;
        let mut html = String::new();
        let mut last_group = "";
        for (row, &i) in self.shown.iter().enumerate() {
            let e = &self.entries[i];
            if q.is_empty() && e.group != last_group {
                html.push_str(&format!("<li class=\"cmdk-group\" role=\"presentation\">{}</li>", e.group));
                last_group = e.group;
            }
            html.push_str(&format!(
                "<li class=\"cmdk-item\" role=\"option\" id=\"cmdk-o{row}\" data-row=\"{row}\" aria-selected=\"false\"><span class=\"cmdk-title\">{}</span><span class=\"cmdk-sub\">{}</span><span class=\"cmdk-kind\">{}</span></li>",
                escape_html(&e.title),
                escape_html(&e.sub),
                e.group
            ));
        }
        if self.shown.is_empty() {
            html.push_str("<li class=\"cmdk-empty\">No matches</li>");
        }
        self.list.set_inner_html(&html);
        self.mark();
    }

    fn mark(&self) {
        let Ok(items) = self.list.query_selector_all(".cmdk-item") else { return };
        for k in 0..items.length() {
            if let Some(el) = items.item(k).and_then(|n| n.dyn_into::<Element>().ok()) {
                let on = k as usize == self.sel;
                let _ = el.set_attribute("aria-selected", if on { "true" } else { "false" });
                if on {
                    let _ = self.input.set_attribute("aria-activedescendant", &el.id());
                    el.scroll_into_view_with_bool(false);
                }
            }
        }
    }

    fn open_now(&mut self) {
        if self.open {
            return;
        }
        self.open = true;
        self.last_focus = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element());
        self.input.set_value("");
        self.render();
        let _ = self.root.class_list().add_1("is-open");
        let _ = self.root.remove_attribute("aria-hidden");
        let _ = self.input.focus();
    }

    fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        let _ = self.root.class_list().remove_1("is-open");
        let _ = self.root.set_attribute("aria-hidden", "true");
        let _ = self.input.blur();
        if let Some(el) = self.last_focus.take().and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
            let _ = el.focus();
        }
    }

    /// Close and hand back what to run; the caller runs it after releasing the borrow.
    fn take(&mut self, row: usize) -> Option<(Rc<dyn Fn(Pick)>, Pick)> {
        let pick = self.entries[*self.shown.get(row)?].pick.clone();
        self.close();
        Some((self.on_pick.clone(), pick))
    }
}

impl Palette {
    pub fn build(doc: &Document, parent: &Element, world: &World, on_pick: Rc<dyn Fn(Pick)>) -> Result<Self, JsValue> {
        let root = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        root.set_id("cmdk");
        root.set_class_name("cmdk");
        root.set_attribute("aria-hidden", "true")?;
        root.set_inner_html(
            "<div class=\"cmdk-backdrop\"></div><div class=\"cmdk-box\" role=\"dialog\" aria-modal=\"true\" aria-label=\"Search\">\
             <div class=\"cmdk-field\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><circle cx=\"11\" cy=\"11\" r=\"6.5\"/><path d=\"M16 16l4.5 4.5\"/></svg>\
             <input class=\"cmdk-input\" type=\"text\" placeholder=\"Search projects, parts, links\" autocomplete=\"off\" spellcheck=\"false\" role=\"combobox\" aria-expanded=\"true\" aria-controls=\"cmdk-list\" />\
             <kbd>Esc</kbd></div><ul class=\"cmdk-list\" id=\"cmdk-list\" role=\"listbox\"></ul>\
             <div class=\"cmdk-foot\"><span><kbd>&uarr;</kbd><kbd>&darr;</kbd> move</span><span><kbd>Enter</kbd> open</span><span><kbd>Ctrl</kbd><kbd>K</kbd> toggle</span></div></div>",
        );
        parent.append_child(&root)?;
        let input = root.query_selector(".cmdk-input")?.unwrap().dyn_into::<HtmlInputElement>()?;
        let list = root.query_selector(".cmdk-list")?.unwrap().dyn_into::<HtmlElement>()?;

        let mut entries = Vec::new();
        for n in world.nodes.iter().filter(|n| n.depth == 1) {
            entries.push(Entry { group: "Projects", title: n.title.clone(), sub: n.category.clone(), hay: String::new(), pick: Pick::Focus(n.id) });
        }
        for n in world.nodes.iter().filter(|n| n.depth >= 2) {
            let parent = n.parent.map(|p| world.node(p).title.clone()).unwrap_or_default();
            entries.push(Entry { group: "Parts", title: n.title.clone(), sub: parent, hay: String::new(), pick: Pick::Focus(n.id) });
        }
        for n in world.nodes.iter().filter(|n| n.depth == 1) {
            for l in n.links.iter().filter(|l| !l.url.is_empty()) {
                let host = l.url.split("//").nth(1).unwrap_or(&l.url).trim_end_matches('/').to_string();
                entries.push(Entry { group: "Links", title: format!("{} · {}", n.title, l.label), sub: host, hay: String::new(), pick: Pick::Url(l.url.clone()) });
            }
        }
        for (t, s, p) in [
            ("Home", "Back to the whole tree", Pick::Home),
            ("List view", "Everything as plain text", Pick::List),
            ("Keyboard shortcuts", "Every key the canvas knows", Pick::Help),
            ("Engine stats", "Frame time, draw calls, scale", Pick::Stats),
        ] {
            entries.push(Entry { group: "Actions", title: t.into(), sub: s.into(), hay: String::new(), pick: p });
        }
        for e in &mut entries {
            e.hay = format!("{} {}", e.title, e.sub).to_lowercase();
        }

        let st = Rc::new(RefCell::new(State {
            root: root.clone(),
            input: input.clone(),
            list: list.clone(),
            entries,
            shown: Vec::new(),
            sel: 0,
            open: false,
            last_focus: None,
            on_pick,
        }));

        {
            let s = st.clone();
            let cb = Closure::<dyn FnMut()>::new(move || s.borrow_mut().render());
            input.add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        {
            let s = st.clone();
            let cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
                // Keys typed here never reach the canvas shortcuts.
                e.stop_propagation();
                let key = e.key();
                let run = {
                    let mut st = s.borrow_mut();
                    let n = st.shown.len();
                    match key.as_str() {
                        "ArrowDown" | "ArrowUp" if n > 0 => {
                            e.prevent_default();
                            st.sel = if key == "ArrowDown" { (st.sel + 1) % n } else { (st.sel + n - 1) % n };
                            st.mark();
                            None
                        }
                        "Enter" => {
                            e.prevent_default();
                            let row = st.sel;
                            st.take(row)
                        }
                        "Escape" => {
                            e.prevent_default();
                            st.close();
                            None
                        }
                        "k" | "K" if e.ctrl_key() || e.meta_key() => {
                            e.prevent_default();
                            st.close();
                            None
                        }
                        _ => None,
                    }
                };
                if let Some((f, p)) = run {
                    f(p);
                }
            });
            input.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        {
            let s = st.clone();
            let cb = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |e: web_sys::MouseEvent| {
                let row = e
                    .target()
                    .and_then(|t| t.dyn_into::<Element>().ok())
                    .and_then(|t| t.closest(".cmdk-item").ok().flatten())
                    .and_then(|li| li.get_attribute("data-row"))
                    .and_then(|r| r.parse::<usize>().ok());
                let run = row.and_then(|r| s.borrow_mut().take(r));
                if let Some((f, p)) = run {
                    f(p);
                }
            });
            list.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        {
            let s = st.clone();
            let cb = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |e: web_sys::MouseEvent| {
                let row = e
                    .target()
                    .and_then(|t| t.dyn_into::<Element>().ok())
                    .and_then(|t| t.closest(".cmdk-item").ok().flatten())
                    .and_then(|li| li.get_attribute("data-row"))
                    .and_then(|r| r.parse::<usize>().ok());
                if let Some(r) = row {
                    let mut st = s.borrow_mut();
                    if st.sel != r {
                        st.sel = r;
                        st.mark();
                    }
                }
            });
            list.add_event_listener_with_callback("mousemove", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        {
            let s = st.clone();
            let cb = Closure::<dyn FnMut()>::new(move || s.borrow_mut().close());
            root.query_selector(".cmdk-backdrop")?.unwrap().add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }

        // Search chip, bottom right
        let chip = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
        chip.set_class_name("cmdk-chip");
        chip.set_attribute("type", "button")?;
        chip.set_attribute("aria-label", "Search (Ctrl+K)")?;
        chip.set_inner_html("<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><circle cx=\"11\" cy=\"11\" r=\"6.5\"/><path d=\"M16 16l4.5 4.5\"/></svg><span>Search</span><kbd>Ctrl K</kbd>");
        {
            let s = st.clone();
            let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
                e.stop_propagation();
                s.borrow_mut().open_now();
            });
            chip.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        parent.append_child(&chip)?;

        Ok(Self { st })
    }

    pub fn open(&self) {
        self.st.borrow_mut().open_now();
    }
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn scoring() {
        assert!(score("kiln backend", "kiln").unwrap() > score("kiln backend", "kbe").unwrap());
        assert!(score("salivo compiler", "sc").is_some());
        assert!(score("salivo", "xyz").is_none());
        assert!(score("uip platform", "plat").unwrap() > score("csotic template", "plat").unwrap_or(0));
    }
}
