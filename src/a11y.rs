use crate::world::{NodeId, World};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement};

pub struct A11yOutline {
    live_el: HtmlElement,
    link_map: HashMap<NodeId, HtmlElement>,
    skip_link: HtmlElement,
}

impl A11yOutline {
    pub fn build(
        doc: &Document,
        world: &World,
        on_focus_item: std::rc::Rc<dyn Fn(NodeId)>,
        on_skip_list: std::rc::Rc<dyn Fn()>,
    ) -> Result<Self, JsValue> {
        let root = doc
            .get_element_by_id("a11y-root")
            .ok_or_else(|| JsValue::from_str("missing #a11y-root"))?;
        root.set_inner_html("");

        // First Tab stop: Skip to list view (Section 20)
        let skip = doc.create_element("a")?.dyn_into::<HtmlElement>()?;
        skip.set_class_name("skip-link");
        skip.set_attribute("href", "#list-view")?;
        skip.set_text_content(Some("Skip to list view"));
        {
            let cb_skip = on_skip_list.clone();
            let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
                e.prevent_default();
                cb_skip();
            });
            skip.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        root.append_child(&skip)?;

        // aria-live="polite" region
        let live = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        live.set_class_name("sr-only");
        live.set_attribute("aria-live", "polite")?;
        live.set_attribute("aria-atomic", "true")?;
        root.append_child(&live)?;

        // Visually hidden nav outline mirroring the item tree in reading order
        let nav = doc.create_element("nav")?;
        nav.set_class_name("sr-only a11y-nav");
        nav.set_attribute("aria-label", "Canvas outline")?;

        let h1 = doc.create_element("h1")?;
        h1.set_text_content(Some(&format!("{} — {}", world.name, world.tagline)));
        nav.append_child(&h1)?;

        let ul = doc.create_element("ul")?;
        let mut link_map = HashMap::new();

        for &top_id in &world.node(0).children {
            let node = world.node(top_id);
            let li = doc.create_element("li")?;
            let link = Self::make_item_link(doc, node.id, &format!("{}: {}", node.title, node.category), &node.slug, on_focus_item.clone())?;
            link_map.insert(node.id, link.clone());
            li.append_child(&link)?;

            if !node.children.is_empty() {
                let sub_ul = doc.create_element("ul")?;
                for &part_id in &node.children {
                    let p = world.node(part_id);
                    let sub_li = doc.create_element("li")?;
                    let sub_link = Self::make_item_link(doc, p.id, &p.title, &p.slug, on_focus_item.clone())?;
                    link_map.insert(p.id, sub_link.clone());
                    sub_li.append_child(&sub_link)?;
                    sub_ul.append_child(&sub_li)?;
                }
                li.append_child(&sub_ul)?;
            }
            ul.append_child(&li)?;
        }
        nav.append_child(&ul)?;
        root.append_child(&nav)?;

        Ok(Self {
            live_el: live,
            link_map,
            skip_link: skip,
        })
    }

    fn make_item_link(
        doc: &Document,
        id: NodeId,
        text: &str,
        slug: &str,
        on_focus_item: std::rc::Rc<dyn Fn(NodeId)>,
    ) -> Result<HtmlElement, JsValue> {
        let a = doc.create_element("a")?.dyn_into::<HtmlElement>()?;
        a.set_attribute("href", &format!("#/{slug}"))?;
        a.set_text_content(Some(text));
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
            e.prevent_default();
            on_focus_item(id);
        });
        a.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
        cb.forget();
        Ok(a)
    }

    pub fn sync_focus(&self, node_id: Option<NodeId>) {
        if let Some(id) = node_id {
            if let Some(el) = self.link_map.get(&id) {
                // Only move DOM focus if user isn't currently typing/interacting inside an open panel button/link
                let active_in_panel = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.active_element())
                    .and_then(|el: Element| el.closest("#glass-panel, #glass-sheet").ok().flatten())
                    .is_some();
                if !active_in_panel {
                    let _ = el.focus();
                }
            }
        }
    }

    pub fn announce_focus(&self, world: &World, node_id: Option<NodeId>) {
        let msg = match node_id {
            None | Some(0) => format!("{}. Overview of 8 items.", world.name),
            Some(id) => {
                let n = world.node(id);
                if let Some(pid) = n.parent {
                    if pid == 0 {
                        format!("{}. {} {} of {}.", n.title, n.category, n.sibling_index + 1, n.sibling_count)
                    } else {
                        let parent = world.node(pid);
                        format!("{}. Part {} of {} in {}.", n.title, n.sibling_index + 1, n.sibling_count, parent.title)
                    }
                } else {
                    n.title.clone()
                }
            }
        };
        self.live_el.set_text_content(Some(&msg));
    }

    pub fn focus_skip_link(&self) {
        let _ = self.skip_link.focus();
    }
}
