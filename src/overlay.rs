use crate::camera::{Camera, Viewport};
use crate::gfx::glass::{GlassRect, LiquidGlass};
use crate::hud::{ICON_ARROW_LEFT, ICON_CLOSE, ICON_EXT, ICON_HOME, ICON_KEYBOARD};
use crate::motion::ease;
use crate::content::ArchData;
use crate::gfx::hero::HeroGeom;
use crate::world::{NodeId, ObjectKind, World};
use glam::DVec2;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement};

#[derive(Debug, Clone, Copy)]
pub(crate) struct CachedTransform {
    x: f64,
    y: f64,
    scale: f64,
    opacity: f64,
    moving: bool,
}

impl Default for CachedTransform {
    fn default() -> Self {
        Self {
            x: -99999.0,
            y: -99999.0,
            scale: 1.0,
            opacity: -1.0,
            moving: false,
        }
    }
}

pub struct LabelItem {
    pub root: HtmlElement,
    pub underline: HtmlElement,
    cache: CachedTransform,
    hover_state: bool,
}

struct SchTagItem {
    root: HtmlElement,
    text_el: HtmlElement,
    detail_el: HtmlElement,
    cache: CachedTransform,
    cached_text: String,
    cached_mode: u8,
    screen_pos: DVec2,
}

#[allow(dead_code)]
pub struct Overlay {
    pub root: HtmlElement,
    hero_el: HtmlElement,
    hero_name_el: HtmlElement,
    hero_caret_el: HtmlElement,
    hero_tag_el: HtmlElement,
    hero_cache: CachedTransform,
    /// Layout of `.hero-name` inside the hero block (CSS px), measured on resize, font load and when
    /// the glass appears: `[block w, block h, name x, name y, name w, name h]`. Never read per frame.
    hero_meas: [f64; 6],
    hero_dirty: std::rc::Rc<std::cell::Cell<bool>>,
    hero_glass_on: bool,
    pub hero_geom: HeroGeom,

    conn_label_el: HtmlElement,
    conn_cache: CachedTransform,
    conn_vertical: bool,

    labels: HashMap<NodeId, LabelItem>,
    sch_tags: Vec<SchTagItem>,
    /// Callout tag under the pointer (-1 none); the schematic shader brightens its leader line.
    hot_tag: std::rc::Rc<std::cell::Cell<i32>>,
    /// Callout tag opened by a click (-1 none).
    pinned_tag: std::rc::Rc<std::cell::Cell<i32>>,
    sch_accent: String,
    panel_arch_el: HtmlElement,

    pub panel_el: HtmlElement,
    panel_drag_handle: HtmlElement,
    panel_header: HtmlElement,
    panel_back_btn: HtmlElement,
    panel_home_btn: HtmlElement,
    panel_help_btn: HtmlElement,
    panel_close_btn: HtmlElement,
    pub panel_scroll: HtmlElement,
    panel_sr_el: HtmlElement,
    panel_anim_el: HtmlElement,
    panel_eyebrow_el: HtmlElement,
    panel_title_el: HtmlElement,
    panel_title_caret: HtmlElement,
    panel_body_el: HtmlElement,
    panel_facts_el: HtmlElement,
    panel_links_el: HtmlElement,
    panel_parts_el: HtmlElement,
    panel_shots_el: HtmlElement,

    panel_cache_x: f64,
    panel_cache_y: f64,
    panel_cache_w: f64,
    panel_cache_h: f64,
    panel_text_opacity: f64,

    // Typing & line reveal state (Section 13)
    panel_node: Option<NodeId>,
    panel_typing_active: bool,
    panel_elapsed_ms: f64,
    eyebrow_full: String,
    title_full: String,
    eyebrow_shown: usize,
    title_shown: usize,
    title_jitter_ms: Vec<f64>,
    title_finished_ms: Option<f64>,
    body_lines: Vec<HtmlElement>,
    body_lines_revealed: bool,
    facts_rows: Vec<HtmlElement>,
    facts_revealed: bool,
    reduced_motion: bool,

    // Secondary glass sheet (keyboard help / screenshot lightbox)
    pub sheet_el: HtmlElement,
    pub sheet_open: bool,
    pub sheet_is_help: bool,
    sheet_cache_x: f64,
    sheet_cache_y: f64,
    sheet_cache_w: f64,
    sheet_cache_h: f64,
    sheet_last_focus: Option<Element>,

    // Callbacks
    on_close_panel: std::rc::Rc<dyn Fn()>,
    on_back: std::rc::Rc<dyn Fn()>,
    on_home: std::rc::Rc<dyn Fn()>,
    on_help: std::rc::Rc<dyn Fn()>,
    on_select_node: std::rc::Rc<dyn Fn(NodeId)>,
    on_open_shot: std::rc::Rc<dyn Fn(String, String, DVec2)>,
}

impl Overlay {
    pub fn build(
        doc: &Document,
        world: &World,
        reduced_motion: bool,
        on_select_node: std::rc::Rc<dyn Fn(NodeId)>,
        on_close_panel: std::rc::Rc<dyn Fn()>,
        on_back: std::rc::Rc<dyn Fn()>,
        on_home: std::rc::Rc<dyn Fn()>,
        on_help: std::rc::Rc<dyn Fn()>,
        on_open_shot: std::rc::Rc<dyn Fn(String, String, DVec2)>,
        on_schematic_tag: std::rc::Rc<dyn Fn(usize, String)>,
    ) -> Result<Self, JsValue> {
        let root = doc
            .get_element_by_id("overlay-root")
            .ok_or_else(|| JsValue::from_str("missing #overlay-root"))?
            .dyn_into::<HtmlElement>()?;

        // Hero name + tagline (world coordinates (0, -150))
        let hero_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        hero_el.set_class_name("hero-block");
        hero_el.set_inner_html(
            "<div class=\"hero-name-row\"><span class=\"hero-name\"></span><span class=\"sky-caret hero-caret\" aria-hidden=\"true\"></span></div><p class=\"hero-tagline\"></p>",
        );
        let hero_name_el = hero_el.query_selector(".hero-name")?.unwrap().dyn_into::<HtmlElement>()?;
        let hero_caret_el = hero_el.query_selector(".hero-caret")?.unwrap().dyn_into::<HtmlElement>()?;
        let hero_tag_el = hero_el.query_selector(".hero-tagline")?.unwrap().dyn_into::<HtmlElement>()?;
        root.append_child(&hero_el)?;
        let hero_dirty = std::rc::Rc::new(std::cell::Cell::new(true));
        // Web fonts change the name's width: measure again once they are loaded.
        if let Ok(fonts) = js_sys::Reflect::get(doc, &"fonts".into()) {
            if let Ok(ready) = js_sys::Reflect::get(&fonts, &"ready".into()) {
                if let Ok(ready) = ready.dyn_into::<js_sys::Promise>() {
                    let flag = hero_dirty.clone();
                    let cb = Closure::<dyn FnMut(JsValue)>::new(move |_| flag.set(true));
                    let _ = ready.then(&cb);
                    cb.forget();
                }
            }
        }

        // Connection label ('backend' between salivo and kiln)
        let conn_label_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        conn_label_el.set_class_name("conn-label");
        conn_label_el.set_attribute("aria-hidden", "true")?;
        if let Some(c) = world.connections.first() {
            conn_label_el.set_text_content(Some(&c.label));
        }
        conn_label_el.style().set_property("opacity", "0")?;
        root.append_child(&conn_label_el)?;

        // Fixed label pool for all level-0 objects and level-1 parts
        let mut labels = HashMap::new();
        for node in &world.nodes {
            if node.id == 0 {
                continue;
            }
            let el = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
            el.set_class_name(if node.depth == 1 { "obj-label" } else { "obj-label part-label" });
            el.set_attribute("type", "button")?;
            el.set_attribute("tabindex", "-1")?;
            el.set_attribute("aria-hidden", "true")?;

            let name_txt = if node.shape_index.is_empty() {
                node.label.clone()
            } else {
                format!("{} · {}", node.shape_index, node.label)
            };
            let cat_html = if node.category.is_empty() {
                String::new()
            } else {
                format!("<span class=\"obj-label-cat\">{}</span>", escape_html(&node.category))
            };
            el.set_inner_html(&format!(
                "<span class=\"obj-label-name\">{}</span>{}<span class=\"obj-label-line\"></span>",
                escape_html(&name_txt),
                cat_html
            ));
            let underline = el.query_selector(".obj-label-line")?.unwrap().dyn_into::<HtmlElement>()?;
            el.style().set_property("opacity", "0")?;

            let nid = node.id;
            let sel_cb = on_select_node.clone();
            let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
                e.stop_propagation();
                sel_cb(nid);
            });
            el.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();

            root.append_child(&el)?;
            labels.insert(
                node.id,
                LabelItem {
                    root: el,
                    underline,
                    cache: CachedTransform::default(),
                    hover_state: false,
                },
            );
        }

        // Pool of 4 blueprint callout tags; each opens to show its detail line.
        let hot_tag = std::rc::Rc::new(std::cell::Cell::new(-1));
        let pinned_tag = std::rc::Rc::new(std::cell::Cell::new(-1));
        let mut sch_tags: Vec<SchTagItem> = Vec::with_capacity(4);
        let mut tag_roots: Vec<HtmlElement> = Vec::with_capacity(4);
        for idx in 0..4usize {
            let el = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
            el.set_class_name("sch-tag");
            el.set_attribute("type", "button")?;
            el.set_attribute("tabindex", "-1")?;
            el.set_attribute("aria-hidden", "true")?;
            el.set_inner_html(&format!(
                "<span class=\"sch-tag-head\"><span class=\"sch-tag-dot\"></span><span class=\"sch-tag-idx\">{:02}</span><span class=\"sch-tag-text\"></span></span><span class=\"sch-tag-detail\"></span>",
                idx + 1
            ));
            el.style().set_property("opacity", "0")?;
            el.style().set_property("pointer-events", "none")?;
            let text_el = el.query_selector(".sch-tag-text")?.unwrap().dyn_into::<HtmlElement>()?;
            let detail_el = el.query_selector(".sch-tag-detail")?.unwrap().dyn_into::<HtmlElement>()?;
            for (ev, val) in [("pointerenter", idx as i32), ("pointerleave", -1)] {
                let hot = hot_tag.clone();
                let cb = Closure::<dyn FnMut()>::new(move || hot.set(val));
                el.add_event_listener_with_callback(ev, cb.as_ref().unchecked_ref())?;
                cb.forget();
            }
            root.append_child(&el)?;
            tag_roots.push(el.clone());
            sch_tags.push(SchTagItem {
                root: el,
                text_el,
                detail_el,
                cache: CachedTransform::default(),
                cached_text: String::new(),
                cached_mode: 255,
                screen_pos: DVec2::ZERO,
            });
        }
        for (idx, el) in tag_roots.iter().enumerate() {
            let cb_tag = on_schematic_tag.clone();
            let txt_ref = sch_tags[idx].text_el.clone();
            let others = tag_roots.clone();
            let el_ref = el.clone();
            let pin = pinned_tag.clone();
            let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |ev: web_sys::Event| {
                ev.stop_propagation();
                let open = el_ref.class_list().toggle("is-pinned").unwrap_or(false);
                for o in &others {
                    if !o.is_same_node(Some(&el_ref)) {
                        let _ = o.class_list().remove_1("is-pinned");
                    }
                }
                pin.set(if open { idx as i32 } else { -1 });
                cb_tag(idx, txt_ref.text_content().unwrap_or_default());
            });
            el.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }

        // Liquid glass panel HTML layer (Section 11.5)
        let panel_el = doc.create_element("section")?.dyn_into::<HtmlElement>()?;
        panel_el.set_id("glass-panel");
        panel_el.set_class_name("glass-panel");
        panel_el.set_attribute("aria-label", "Details")?;
        panel_el.style().set_property("opacity", "0")?;
        panel_el.style().set_property("pointer-events", "none")?;

        let drag_handle = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        drag_handle.set_class_name("sheet-handle");
        drag_handle.set_attribute("aria-hidden", "true")?;
        panel_el.append_child(&drag_handle)?;

        let header = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        header.set_class_name("panel-header");

        let back_btn = make_icon_btn(doc, "panel-btn", "Back", ICON_ARROW_LEFT)?;
        let home_btn = make_icon_btn(doc, "panel-btn", "Home", ICON_HOME)?;
        let help_btn = make_icon_btn(doc, "panel-btn", "Keyboard shortcuts", ICON_KEYBOARD)?;
        let close_btn = make_icon_btn(doc, "panel-btn", "Close panel", ICON_CLOSE)?;

        {
            let cb_b = on_back.clone();
            let cb = Closure::<dyn FnMut()>::new(move || cb_b());
            back_btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        {
            let cb_h = on_home.clone();
            let cb = Closure::<dyn FnMut()>::new(move || cb_h());
            home_btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        {
            let cb_k = on_help.clone();
            let cb = Closure::<dyn FnMut()>::new(move || cb_k());
            help_btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        {
            let cb_c = on_close_panel.clone();
            let cb = Closure::<dyn FnMut()>::new(move || cb_c());
            close_btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }

        let left_grp = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        left_grp.set_class_name("panel-header-group");
        left_grp.append_child(&back_btn)?;
        left_grp.append_child(&home_btn)?;

        let right_grp = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        right_grp.set_class_name("panel-header-group");
        right_grp.append_child(&help_btn)?;
        right_grp.append_child(&close_btn)?;

        header.append_child(&left_grp)?;
        header.append_child(&right_grp)?;
        panel_el.append_child(&header)?;

        let scroll = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        scroll.set_class_name("panel-scroll");

        // Screen reader full copy (Section 13)
        let sr_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        sr_el.set_class_name("sr-only");
        scroll.append_child(&sr_el)?;

        // Animated visual copy
        let anim_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        anim_el.set_class_name("panel-content");
        anim_el.set_attribute("aria-hidden", "true")?;

        let eyebrow_row = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        eyebrow_row.set_class_name("panel-eyebrow-row");
        let eyebrow_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        eyebrow_el.set_class_name("panel-eyebrow");
        eyebrow_row.append_child(&eyebrow_el)?;
        let title_wrap = doc.create_element("h2")?.dyn_into::<HtmlElement>()?;
        title_wrap.set_class_name("panel-title");
        let title_el = doc.create_element("span")?.dyn_into::<HtmlElement>()?;
        let title_caret = doc.create_element("span")?.dyn_into::<HtmlElement>()?;
        title_caret.set_class_name("sky-caret panel-caret");
        title_wrap.append_child(&title_el)?;
        title_wrap.append_child(&title_caret)?;

        let body_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        body_el.set_class_name("panel-body");
        let arch_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        arch_el.set_class_name("panel-arch-wrap");
        let facts_el = doc.create_element("dl")?.dyn_into::<HtmlElement>()?;
        facts_el.set_class_name("panel-facts");
        let links_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        links_el.set_class_name("panel-links");
        let parts_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        parts_el.set_class_name("panel-parts");
        let shots_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        shots_el.set_class_name("panel-shots");

        anim_el.append_child(&eyebrow_row)?;
        anim_el.append_child(&title_wrap)?;
        anim_el.append_child(&body_el)?;
        anim_el.append_child(&arch_el)?;
        anim_el.append_child(&facts_el)?;
        anim_el.append_child(&links_el)?;
        anim_el.append_child(&parts_el)?;
        anim_el.append_child(&shots_el)?;

        scroll.append_child(&anim_el)?;
        panel_el.append_child(&scroll)?;
        root.append_child(&panel_el)?;

        // Secondary glass sheet (keyboard help / screenshot)
        let sheet_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        sheet_el.set_id("glass-sheet");
        sheet_el.set_class_name("glass-sheet");
        sheet_el.set_attribute("role", "dialog")?;
        sheet_el.set_attribute("aria-modal", "true")?;
        sheet_el.style().set_property("opacity", "0")?;
        sheet_el.style().set_property("pointer-events", "none")?;
        root.append_child(&sheet_el)?;

        Ok(Self {
            root,
            hero_el,
            hero_name_el,
            hero_caret_el,
            hero_tag_el,
            hero_cache: CachedTransform::default(),
            hero_meas: [0.0; 6],
            hero_dirty,
            hero_glass_on: false,
            hero_geom: HeroGeom::default(),
            conn_label_el,
            conn_cache: CachedTransform::default(),
            conn_vertical: false,
            labels,
            sch_tags,
            hot_tag,
            pinned_tag,
            sch_accent: String::new(),
            panel_arch_el: arch_el,
            panel_el,
            panel_drag_handle: drag_handle,
            panel_header: header,
            panel_back_btn: back_btn,
            panel_home_btn: home_btn,
            panel_help_btn: help_btn,
            panel_close_btn: close_btn,
            panel_scroll: scroll,
            panel_sr_el: sr_el,
            panel_anim_el: anim_el,
            panel_eyebrow_el: eyebrow_el,
            panel_title_el: title_el,
            panel_title_caret: title_caret,
            panel_body_el: body_el,
            panel_facts_el: facts_el,
            panel_links_el: links_el,
            panel_parts_el: parts_el,
            panel_shots_el: shots_el,
            panel_cache_x: -9999.0,
            panel_cache_y: -9999.0,
            panel_cache_w: 0.0,
            panel_cache_h: 0.0,
            panel_text_opacity: 0.0,
            panel_node: None,
            panel_typing_active: false,
            panel_elapsed_ms: 0.0,
            eyebrow_full: String::new(),
            title_full: String::new(),
            eyebrow_shown: 0,
            title_shown: 0,
            title_jitter_ms: Vec::new(),
            title_finished_ms: None,
            body_lines: Vec::new(),
            body_lines_revealed: false,
            facts_rows: Vec::new(),
            facts_revealed: false,
            reduced_motion,
            sheet_el,
            sheet_open: false,
            sheet_is_help: false,
            sheet_cache_x: -9999.0,
            sheet_cache_y: -9999.0,
            sheet_cache_w: 0.0,
            sheet_cache_h: 0.0,
            sheet_last_focus: None,
            on_close_panel,
            on_back,
            on_home,
            on_help,
            on_select_node,
            on_open_shot,
        })
    }

    pub fn set_hero_text(&self, name: &str, tagline: &str, caret_visible: bool, caret_opacity: f64) {
        self.hero_name_el.set_text_content(Some(name));
        self.hero_tag_el.set_text_content(Some(tagline));
        let op = if caret_visible { caret_opacity } else { 0.0 };
        let _ = self.hero_caret_el.style().set_property("opacity", &format!("{op:.3}"));
    }

    pub fn update_hero_pos(&mut self, world: &World, cam: &Camera, vp: Viewport, alpha: f64, moving: bool) {
        let sp = cam.world_to_screen(world, 0, world.name_pos, vp);
        let base = Camera::start_scale(vp);
        let rel_scale = (cam.scale / base).clamp(0.4, 2.4);
        // Fade hero smoothly as we zoom deep into an object
        let zoom_fade = if rel_scale > 1.35 {
            (1.0 - (rel_scale - 1.35) / 0.85).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let op = alpha * zoom_fade;
        let _ = self.hero_el.style().set_property("pointer-events", "none");
        apply_transform_if_dirty(&self.hero_el, &mut self.hero_cache, sp.x, sp.y + 20.0, rel_scale, op, moving, 0);

        // Line box of the DOM name on screen, for the liquid glass drawn over it.
        if self.hero_dirty.replace(false) {
            let (bw, bh) = (self.hero_el.offset_width() as f64, self.hero_el.offset_height() as f64);
            let n = &self.hero_name_el;
            self.hero_meas = [
                bw,
                bh,
                n.offset_left() as f64,
                n.offset_top() as f64,
                n.offset_width() as f64,
                n.offset_height() as f64,
            ];
        }
        let [bw, bh, nx, ny, nw, nh] = self.hero_meas;
        let y_el = sp.y + 20.0;
        self.hero_geom = HeroGeom {
            rect: [
                sp.x + rel_scale * (nx - bw * 0.5),
                y_el + bh * 0.5 + rel_scale * (ny - bh * 0.5),
                rel_scale * nw,
                rel_scale * nh,
            ],
            alpha: op,
            valid: nw > 1.0 && nh > 1.0,
        };
    }

    /// Measure the DOM name again on the next frame (resize, new text).
    pub fn mark_hero_dirty(&self) {
        self.hero_dirty.set(true);
    }

    /// Fade the DOM name out (or back in) while the glass replaces it; the text stays for screen readers.
    pub fn set_hero_glass(&mut self, on: bool, fade_ms: f64) {
        if on == self.hero_glass_on {
            return;
        }
        self.hero_glass_on = on;
        let _ = self.hero_name_el.style().set_property("transition-duration", &format!("{fade_ms:.0}ms"));
        let _ = self.hero_el.class_list().toggle_with_force("hero-glass", on);
        self.hero_dirty.set(true);
    }

    pub fn update_connection_label(&mut self, world: &World, cam: &Camera, vp: Viewport, alpha: f64, moving: bool) {
        let Some(conn) = world.connections.first() else { return };
        let a = world.node(conn.from).local_pos;
        let b = world.node(conn.to).local_pos;
        let ctrl = (a + b) * 0.5 + DVec2::new(-165.0, 95.0);
        // Quadratic Bezier midpoint at t=0.50 in open space left of Salivo->Kiln chord
        let t = 0.50;
        let inv = 1.0 - t;
        let mid = a * (inv * inv) + ctrl * (2.0 * inv * t) + b * (t * t);
        let sp = cam.world_to_screen(world, 0, mid, vp);
        // On phones the text runs down the outer side of the curve, clear of the labels between the rows.
        let phone = vp.is_phone();
        if phone != self.conn_vertical {
            self.conn_vertical = phone;
            let _ = self.conn_label_el.class_list().toggle_with_force("conn-vertical", phone);
        }
        let dx = if phone { 12.0 } else { 14.0 };
        apply_transform_if_dirty(&self.conn_label_el, &mut self.conn_cache, sp.x - dx, sp.y, 1.0, alpha, moving, 1);
    }

    pub fn update_label(
        &mut self,
        node_id: NodeId,
        screen_x: f64,
        screen_y: f64,
        opacity: f64,
        hovered: bool,
        moving: bool,
        side: bool,
    ) {
        let Some(item) = self.labels.get_mut(&node_id) else { return };
        if hovered != item.hover_state {
            item.hover_state = hovered;
            let _ = item.underline.style().set_property(
                "transform",
                if hovered { "scaleX(1)" } else { "scaleX(0)" },
            );
        }
        let pe = if opacity > 0.15 { "auto" } else { "none" };
        let _ = item.root.style().set_property("pointer-events", pe);
        let mode = if side { 2 } else { 0 };
        apply_transform_if_dirty(&item.root, &mut item.cache, screen_x, screen_y, 1.0, opacity, moving, mode);
    }

    /// Callout tag whose leader line the schematic should brighten: hover wins, else the pinned one.
    pub fn hot_callout(&self) -> i32 {
        let h = self.hot_tag.get();
        if h >= 0 { h } else { self.pinned_tag.get() }
    }

    /// Position and fade the blueprint callout tags around the focused object.
    #[allow(clippy::too_many_arguments)]
    pub fn update_schematic_tags(
        &mut self,
        world: &World,
        cam: &Camera,
        vp: Viewport,
        focused_node: Option<NodeId>,
        grow: f64,
        alpha: f64,
        panel_left: Option<f64>,
        moving: bool,
    ) {
        let active = focused_node.filter(|&f| !vp.is_phone() && alpha > 0.01 && grow > 0.02 && world.node(f).depth == 1);
        let Some(fid) = active else {
            for item in &mut self.sch_tags {
                let _ = item.root.style().set_property("pointer-events", "none");
                apply_transform_if_dirty(&item.root, &mut item.cache, item.screen_pos.x, item.screen_pos.y, 0.96, 0.0, moving, item.cached_mode.min(4));
            }
            return;
        };

        let node = world.node(fid);
        let acc = accent_rgb(node.kind);
        if self.sch_accent != acc {
            self.sch_accent = acc.to_string();
            for item in &self.sch_tags {
                let _ = item.root.style().set_property("--tag-acc", acc);
            }
        }
        let center_sp = cam.world_to_screen(world, fid, DVec2::ZERO, vp);
        let r_px = (node.local_radius * cam.scale).max(40.0);
        let max_right = panel_left.map(|pl| (pl - 14.0).max(260.0)).unwrap_or(vp.width - 24.0);

        for (i, item) in self.sch_tags.iter_mut().enumerate() {
            let Some(c) = node.callouts.get(i) else {
                let _ = item.root.style().set_property("pointer-events", "none");
                apply_transform_if_dirty(&item.root, &mut item.cache, item.screen_pos.x, item.screen_pos.y, 0.96, 0.0, moving, item.cached_mode.min(4));
                continue;
            };
            if item.cached_text != c.title {
                item.cached_text = c.title.clone();
                item.text_el.set_text_content(Some(&c.title));
                item.detail_el.set_text_content(Some(&c.detail));
                if item.root.class_list().contains("is-pinned") {
                    let _ = item.root.class_list().remove_1("is-pinned");
                    self.pinned_tag.set(-1);
                }
            }
            let ((ox, oy), mode) = crate::gfx::schematic::callout_anchor(i);
            item.cached_mode = mode;
            let delay = (i as f64) * 0.08;
            let local_t = ((grow - delay) / (1.0 - delay).max(0.2)).clamp(0.0, 1.0);
            let pop = ease(local_t);
            let mut tx = center_sp.x + ox * r_px;
            let mut ty = center_sp.y + oy * r_px;
            match mode {
                3 => {
                    tx = tx.min(max_right - 236.0);
                    ty = ty.clamp(60.0, vp.height - 60.0);
                }
                4 => {
                    tx = tx.clamp(130.0, max_right - 130.0);
                    ty = ty.max(76.0);
                }
                _ => {
                    tx = tx.clamp(130.0, max_right - 130.0);
                    ty = ty.min(vp.height - 76.0);
                }
            }
            item.screen_pos = DVec2::new(tx, ty);
            let op = alpha * pop;
            let _ = item.root.style().set_property("pointer-events", if op > 0.35 { "auto" } else { "none" });
            apply_transform_if_dirty(&item.root, &mut item.cache, tx, ty, 0.94 + 0.06 * pop, op, moving, mode);
        }
    }

    /// Populate panel content for `node_id` and start the Section 13 typing sequence.
    pub fn set_panel_content(&mut self, doc: &Document, world: &World, node_id: NodeId, reduced_motion: bool) {
        self.reduced_motion = reduced_motion;
        self.panel_node = Some(node_id);
        self.panel_scroll.set_scroll_top(0);
        let node = world.node(node_id);

        // Toggle back button visibility when inside a part (depth >= 2)
        let show_back = node.depth >= 2;
        let _ = self.panel_back_btn.style().set_property("display", if show_back { "inline-flex" } else { "none" });

        // Screen reader complete text (immediate, no typing)
        let mut sr_html = format!(
            "<p>{}</p><h2>{}</h2>",
            escape_html(&node.eyebrow),
            escape_html(&node.title)
        );
        for p in &node.body {
            sr_html.push_str(&format!("<p>{}</p>", escape_html(p)));
        }
        for c in &node.confirm_notes {
            sr_html.push_str(&format!("<p>{}</p>", escape_html(&c.text)));
        }
        for f in &node.facts {
            sr_html.push_str(&format!("<p>{}: {}</p>", escape_html(&f.label), escape_html(&f.value)));
        }
        if let Some(a) = &node.architecture {
            sr_html.push_str(&format!("<p>Architecture: {}</p><ul>", escape_html(&a.caption)));
            for n in &a.nodes {
                sr_html.push_str(&format!("<li>{}: {}</li>", escape_html(&n.label), escape_html(if n.detail.is_empty() { &n.sub } else { &n.detail })));
            }
            sr_html.push_str("</ul>");
        }
        for c in &node.callouts {
            sr_html.push_str(&format!("<p>{}: {}</p>", escape_html(&c.title), escape_html(&c.detail)));
        }
        for l in &node.links {
            sr_html.push_str(&format!("<p>{}: {}</p>", escape_html(&l.label), escape_html(if l.url.is_empty() { l.value.as_deref().unwrap_or("") } else { &l.url })));
        }
        self.panel_sr_el.set_inner_html(&sr_html);

        // Build body paragraphs wrapped into individual words so we can segment lines after layout
        self.panel_body_el.set_inner_html("");
        for para in &node.body {
            if let Ok(p_el) = doc.create_element("p") {
                p_el.set_class_name("panel-p");
                p_el.set_text_content(Some(para));
                let _ = self.panel_body_el.append_child(&p_el);
            }
        }
        for note in &node.confirm_notes {
            if let Ok(p_el) = doc.create_element("p") {
                p_el.set_class_name("panel-p panel-confirm");
                p_el.set_text_content(Some(&note.text));
                let _ = self.panel_body_el.append_child(&p_el);
            }
        }

        // Facts rows
        self.panel_facts_el.set_inner_html("");
        self.facts_rows.clear();

        // Architecture diagram (hover a box to trace its connections)
        self.panel_arch_el.set_inner_html("");
        if let Some(a) = &node.architecture {
            self.panel_arch_el.set_inner_html(&arch_html(a, node_id, accent_rgb(node.kind)));
            if let Some(fig) = self.panel_arch_el.first_element_child().and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
                if !reduced_motion {
                    let _ = fig.style().set_property("opacity", "0");
                    let _ = fig.style().set_property("transform", "translate3d(0, 8px, 0)");
                }
                self.facts_rows.push(fig);
            }
        }
        for f in &node.facts {
            if let Ok(row) = doc.create_element("div") {
                row.set_class_name("fact-row");
                let val_class = if f.ember {
                    "fact-val fact-ember"
                } else if f.confirm {
                    "fact-val fact-confirm"
                } else {
                    "fact-val"
                };
                let note_html = f
                    .note
                    .as_ref()
                    .map(|n| format!(" <span class=\"fact-note\">{}</span>", escape_html(n)))
                    .unwrap_or_default();
                row.set_inner_html(&format!(
                    "<dt class=\"fact-label\">{}</dt><dd class=\"{}\">{}{}</dd>",
                    escape_html(&f.label),
                    val_class,
                    escape_html(&f.value),
                    note_html
                ));
                if !reduced_motion {
                    let _ = row.dyn_ref::<HtmlElement>().unwrap().style().set_property("opacity", "0");
                    let _ = row.dyn_ref::<HtmlElement>().unwrap().style().set_property("transform", "translate3d(0, 8px, 0)");
                }
                let _ = self.panel_facts_el.append_child(&row);
                if let Ok(he) = row.dyn_into::<HtmlElement>() {
                    self.facts_rows.push(he);
                }
            }
        }

        // Links
        self.panel_links_el.set_inner_html("");
        for l in &node.links {
            if l.url.is_empty() {
                if let Ok(row) = doc.create_element("div") {
                    row.set_class_name("panel-link-pending");
                    row.set_inner_html(&format!(
                        "<span class=\"fact-label\">{}</span> <span class=\"fact-confirm\">{}</span>",
                        escape_html(&l.label),
                        escape_html(l.value.as_deref().unwrap_or("[CONFIRM]"))
                    ));
                    if !reduced_motion {
                        let he = row.dyn_ref::<HtmlElement>().unwrap();
                        let _ = he.style().set_property("opacity", "0");
                        let _ = he.style().set_property("transform", "translate3d(0, 8px, 0)");
                    }
                    let _ = self.panel_links_el.append_child(&row);
                    if let Ok(he) = row.dyn_into::<HtmlElement>() {
                        self.facts_rows.push(he);
                    }
                }
            } else if let Ok(a) = doc.create_element("a") {
                a.set_class_name("panel-link");
                let _ = a.set_attribute("href", &l.url);
                if l.external {
                    let _ = a.set_attribute("target", "_blank");
                    let _ = a.set_attribute("rel", "noopener noreferrer");
                }
                let icon = if l.external { ICON_EXT } else { "" };
                a.set_inner_html(&format!(
                    "<span class=\"panel-link-text\">{}</span>{}<span class=\"panel-link-line\"></span>",
                    escape_html(&l.label),
                    icon
                ));
                if !reduced_motion {
                    let he = a.dyn_ref::<HtmlElement>().unwrap();
                    let _ = he.style().set_property("opacity", "0");
                    let _ = he.style().set_property("transform", "translate3d(0, 8px, 0)");
                }
                let _ = self.panel_links_el.append_child(&a);
                if let Ok(he) = a.dyn_into::<HtmlElement>() {
                    self.facts_rows.push(he);
                }
            }
        }

        // Parts quick index inside panel (accessible buttons to step into parts)
        self.panel_parts_el.set_inner_html("");
        if !node.children.is_empty() {
            if let Ok(heading) = doc.create_element("div") {
                heading.set_class_name("panel-parts-label");
                heading.set_text_content(Some("Parts"));
                let _ = self.panel_parts_el.append_child(&heading);
            }
            for &cid in &node.children {
                let c = world.node(cid);
                if let Ok(btn) = doc.create_element("button") {
                    btn.set_class_name("panel-part-btn");
                    let _ = btn.set_attribute("type", "button");
                    btn.set_inner_html(&format!(
                        "<span class=\"part-idx\">{}</span><span class=\"part-name\">{}</span>",
                        escape_html(&c.shape_index),
                        escape_html(&c.title)
                    ));
                    let cb_sel = self.on_select_node.clone();
                    let cb = Closure::<dyn FnMut()>::new(move || cb_sel(cid));
                    let _ = btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
                    cb.forget();
                    if !reduced_motion {
                        let he = btn.dyn_ref::<HtmlElement>().unwrap();
                        let _ = he.style().set_property("opacity", "0");
                        let _ = he.style().set_property("transform", "translate3d(0, 8px, 0)");
                    }
                    let _ = self.panel_parts_el.append_child(&btn);
                    if let Ok(he) = btn.dyn_into::<HtmlElement>() {
                        self.facts_rows.push(he);
                    }
                }
            }
        }

        // Lazy-loaded screenshots (Section 12.2)
        self.panel_shots_el.set_inner_html("");
        for shot in &node.screenshots {
            if let Ok(btn) = doc.create_element("button") {
                btn.set_class_name("panel-shot-btn");
                let _ = btn.set_attribute("type", "button");
                let _ = btn.set_attribute("aria-label", &shot.alt);
                btn.set_inner_html(&format!(
                    "<img src=\"{}\" alt=\"{}\" loading=\"lazy\" decoding=\"async\" />",
                    escape_html(&shot.src),
                    escape_html(&shot.alt)
                ));
                let src_c = shot.src.clone();
                let alt_c = shot.alt.clone();
                let cb_open = self.on_open_shot.clone();
                let btn_c = btn.clone();
                let cb = Closure::<dyn FnMut()>::new(move || {
                    let r = btn_c.get_bounding_client_rect();
                    cb_open(src_c.clone(), alt_c.clone(), DVec2::new(r.left() + r.width() * 0.5, r.top() + r.height() * 0.5));
                });
                let _ = btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
                cb.forget();
                let _ = self.panel_shots_el.append_child(&btn);
            }
        }

        self.eyebrow_full = node.eyebrow.clone();
        self.title_full = node.title.clone();
        self.body_lines.clear();
        self.body_lines_revealed = false;
        self.facts_revealed = false;

        if reduced_motion {
            self.panel_eyebrow_el.set_text_content(Some(&self.eyebrow_full));
            self.panel_title_el.set_text_content(Some(&self.title_full));
            let _ = self.panel_title_caret.style().set_property("opacity", "0");
            self.panel_typing_active = false;
            self.reveal_all_immediately();
        } else {
            self.panel_eyebrow_el.set_text_content(Some(""));
            self.panel_title_el.set_text_content(Some(""));
            let _ = self.panel_title_caret.style().set_property("opacity", "1");
            self.eyebrow_shown = 0;
            self.title_shown = 0;
            self.panel_elapsed_ms = 0.0;
            self.title_finished_ms = None;
            self.panel_typing_active = true;
            // Deterministic pseudo-random +/-8 ms jitter per title character (Section 13)
            self.title_jitter_ms.clear();
            let mut acc = 120.0_f64;
            for (i, _) in self.title_full.chars().enumerate() {
                self.title_jitter_ms.push(acc);
                let hash = ((i * 73 + node_id * 31) % 17) as f64 - 8.0; // -8..+8 ms
                acc += (26.0 + hash).max(14.0);
            }
            // Hide body paragraphs initially until line-split runs right after title finishes
            let _ = self.panel_body_el.style().set_property("opacity", "0");
        }
    }

    pub fn fast_forward_panel_typing(&mut self, doc: &Document) {
        if !self.panel_typing_active {
            return;
        }
        self.panel_eyebrow_el.set_text_content(Some(&self.eyebrow_full));
        self.panel_title_el.set_text_content(Some(&self.title_full));
        let _ = self.panel_title_caret.style().set_property("opacity", "0");
        self.split_body_into_lines(doc);
        self.reveal_all_immediately();
        self.panel_typing_active = false;
    }

    fn reveal_all_immediately(&mut self) {
        let _ = self.panel_body_el.style().set_property("opacity", "1");
        for line in &self.body_lines {
            let _ = line.style().set_property("opacity", "1");
            let _ = line.style().set_property("clip-path", "inset(0 0% 0 0)");
        }
        for row in &self.facts_rows {
            let _ = row.style().set_property("opacity", "1");
            let _ = row.style().set_property("transform", "translate3d(0, 0, 0)");
            let _ = row.class_list().add_1("is-revealed");
        }
        self.body_lines_revealed = true;
        self.facts_revealed = true;
    }

    /// Wrap body text into visual line elements after layout so each line reveals left-to-right (Section 13).
    fn split_body_into_lines(&mut self, doc: &Document) {
        if !self.body_lines.is_empty() {
            return;
        }
        let Ok(ps) = self.panel_body_el.query_selector_all("p.panel-p") else { return };
        let mut new_ps = Vec::new();
        for idx in 0..ps.length() {
            let Some(node) = ps.item(idx) else { continue };
            let Ok(p_el) = node.dyn_into::<HtmlElement>() else { continue };
            let text = p_el.text_content().unwrap_or_default();
            let class_name = p_el.class_name();
            let words: Vec<&str> = text.split_whitespace().collect();
            if words.is_empty() {
                continue;
            }
            p_el.set_inner_html("");
            let mut spans: Vec<(HtmlElement, String)> = Vec::new();
            for (wi, w) in words.iter().enumerate() {
                if wi > 0 {
                    let _ = p_el.append_with_str_1(" ");
                }
                if let Ok(sp) = doc.create_element("span") {
                    sp.set_text_content(Some(w));
                    let _ = p_el.append_child(&sp);
                    if let Ok(he) = sp.dyn_into::<HtmlElement>() {
                        spans.push((he, (*w).to_string()));
                    }
                }
            }
            // Group words by offsetTop into visual lines
            let mut groups: Vec<String> = Vec::new();
            let mut cur_top: Option<i32> = None;
            let mut cur_line = String::new();
            for (sp, word) in spans {
                let top = sp.offset_top();
                if let Some(prev_top) = cur_top {
                    if (top - prev_top).abs() > 4 {
                        groups.push(cur_line);
                        cur_line = word;
                        cur_top = Some(top);
                    } else {
                        cur_line.push(' ');
                        cur_line.push_str(&word);
                    }
                } else {
                    cur_top = Some(top);
                    cur_line = word;
                }
            }
            if !cur_line.is_empty() {
                groups.push(cur_line);
            }
            new_ps.push((p_el, class_name, groups));
        }

        for (p_el, _cls, lines) in new_ps {
            p_el.set_inner_html("");
            for line_text in lines {
                if let Ok(span) = doc.create_element("span") {
                    span.set_class_name("reveal-line");
                    span.set_text_content(Some(&format!("{line_text} ")));
                    if let Ok(he) = span.dyn_into::<HtmlElement>() {
                        let _ = he.style().set_property("opacity", "0");
                        let _ = he.style().set_property("clip-path", "inset(0 100% 0 0)");
                        let _ = p_el.append_child(&he);
                        self.body_lines.push(he);
                    }
                }
            }
        }
        let _ = self.panel_body_el.style().set_property("opacity", "1");
    }

    pub fn update_panel(
        &mut self,
        doc: &Document,
        glass: &LiquidGlass,
        vp: Viewport,
        drag_offset_y: f64,
        dt_ms: f64,
    ) {
        let is_phone = vp.is_phone();
        let _ = self.panel_drag_handle.style().set_property("display", if is_phone { "block" } else { "none" });

        if glass.alpha <= 0.005 || glass.rect.w < 20.0 || glass.rect.h < 20.0 {
            if self.panel_text_opacity > 0.005 {
                self.panel_text_opacity = 0.0;
                let _ = self.panel_el.style().set_property("opacity", "0");
                let _ = self.panel_el.style().set_property("pointer-events", "none");
            }
            return;
        }

        let r = glass.rect;
        let px = r.x;
        let py = r.y + drag_offset_y;
        let size_changed = (r.w - self.panel_cache_w).abs() > 0.5 || (r.h - self.panel_cache_h).abs() > 0.5;
        let pos_changed = (px - self.panel_cache_x).abs() > 0.1 || (py - self.panel_cache_y).abs() > 0.1;

        if pos_changed {
            self.panel_cache_x = px;
            self.panel_cache_y = py;
            let _ = self.panel_el.style().set_property(
                "transform",
                &format!("translate3d({px:.1}px, {py:.1}px, 0)"),
            );
        }
        if size_changed && glass.is_text_ready() {
            self.panel_cache_w = r.w;
            self.panel_cache_h = r.h;
            let _ = self.panel_el.style().set_property("width", &format!("{:.1}px", r.w));
            let _ = self.panel_el.style().set_property("height", &format!("{:.1}px", r.h));
        }

        // Text fade in when settled within 2%
        let target_op = if glass.is_text_ready() && matches!(glass.phase, crate::gfx::glass::GlassPhase::Open | crate::gfx::glass::GlassPhase::Condensing | crate::gfx::glass::GlassPhase::SiblingMorph) {
            1.0
        } else {
            0.0
        };
        if (self.panel_text_opacity - target_op).abs() > 0.005 {
            let speed = if target_op > self.panel_text_opacity { dt_ms / 140.0 } else { dt_ms / 120.0 };
            if self.panel_text_opacity < target_op {
                self.panel_text_opacity = (self.panel_text_opacity + speed).min(target_op);
            } else {
                self.panel_text_opacity = (self.panel_text_opacity - speed).max(target_op);
            }
            let _ = self.panel_el.style().set_property("opacity", &format!("{:.3}", self.panel_text_opacity));
            let pe = if self.panel_text_opacity > 0.5 { "auto" } else { "none" };
            let _ = self.panel_el.style().set_property("pointer-events", pe);
        }

        // Advance Section 13 typing & line reveals once text is visible
        if self.panel_typing_active && self.panel_text_opacity > 0.3 {
            self.panel_elapsed_ms += dt_ms;
            let ms = self.panel_elapsed_ms;

            // Eyebrow at 14 ms/char starting at 0 ms
            let eb_total = self.eyebrow_full.chars().count();
            let eb_n = ((ms / 14.0).floor() as usize).min(eb_total);
            if eb_n != self.eyebrow_shown {
                self.eyebrow_shown = eb_n;
                let s: String = self.eyebrow_full.chars().take(eb_n).collect();
                self.panel_eyebrow_el.set_text_content(Some(&s));
            }

            // Title starts at 120 ms with 26 ms +- 8 ms jitter
            let t_total = self.title_full.chars().count();
            let t_n = self
                .title_jitter_ms
                .iter()
                .filter(|&&t| ms >= t)
                .count()
                .min(t_total);
            if t_n != self.title_shown {
                self.title_shown = t_n;
                let s: String = self.title_full.chars().take(t_n).collect();
                self.panel_title_el.set_text_content(Some(&s));
            }

            if t_n >= t_total && self.title_finished_ms.is_none() {
                self.title_finished_ms = Some(ms);
                self.split_body_into_lines(doc);
            }

            if let Some(done_ms) = self.title_finished_ms {
                let after = ms - done_ms;
                // Caret blinks twice (530ms cycle * 2 -> ~1060ms) then fades 200ms
                let caret_op = if after < 1060.0 {
                    if ((after / 265.0) as i32) % 2 == 0 { 1.0 } else { 0.15 }
                } else if after < 1260.0 {
                    1.0 - (after - 1060.0) / 200.0
                } else {
                    0.0
                };
                let _ = self.panel_title_caret.style().set_property("opacity", &format!("{caret_op:.3}"));

                // Body lines: 260 ms ease, 45 ms apart
                let mut all_lines_done = true;
                for (i, line) in self.body_lines.iter().enumerate() {
                    let lt = ((after - i as f64 * 45.0) / 260.0).clamp(0.0, 1.0);
                    let e = ease(lt);
                    let _ = line.style().set_property("opacity", &format!("{e:.3}"));
                    let clip_r = (1.0 - e) * 100.0;
                    let _ = line.style().set_property("clip-path", &format!("inset(0 {clip_r:.1}% 0 0)"));
                    if lt < 1.0 {
                        all_lines_done = false;
                    }
                }

                // Facts rows: fade in & rise 8 px over 220 ms ease, 40 ms apart, after last body line
                let facts_start = self.body_lines.len() as f64 * 45.0 + 180.0;
                let mut all_facts_done = true;
                if after >= facts_start {
                    for (i, row) in self.facts_rows.iter().enumerate() {
                        let ft = ((after - facts_start - i as f64 * 40.0) / 220.0).clamp(0.0, 1.0);
                        let e = ease(ft);
                        let _ = row.style().set_property("opacity", &format!("{e:.3}"));
                        let dy = (1.0 - e) * 8.0;
                        let _ = row.style().set_property("transform", &format!("translate3d(0, {dy:.1}px, 0)"));
                        if ft >= 0.85 {
                            let _ = row.class_list().add_1("is-revealed");
                        }
                        if ft < 1.0 {
                            all_facts_done = false;
                        }
                    }
                } else {
                    all_facts_done = false;
                }

                if all_lines_done && all_facts_done && after >= 1260.0 {
                    self.panel_typing_active = false;
                }
            }
        }
    }

    pub fn open_help_sheet(&mut self, doc: &Document, glass: &mut LiquidGlass, vp: Viewport, reduced: bool) {
        self.sheet_last_focus = doc.active_element();
        self.sheet_is_help = true;
        self.sheet_open = true;
        let w = 440.0_f64.min(vp.width - 32.0);
        let h = 420.0_f64.min(vp.height - 48.0);
        let rect = GlassRect {
            x: (vp.width - w) * 0.5,
            y: (vp.height - h) * 0.5,
            w,
            h,
        };
        glass.open_sheet(vp.center(), rect, reduced);
        self.sheet_el.set_attribute("aria-label", "Keyboard shortcuts").ok();
        self.sheet_el.set_inner_html(&format!(
            "<div class=\"sheet-head\"><h2 class=\"sheet-title\">Keyboard</h2><button type=\"button\" class=\"panel-btn sheet-close\" aria-label=\"Close\">{ICON_CLOSE}</button></div>\
             <dl class=\"kbd-list\">\
               <div class=\"kbd-row\"><dt><kbd>Tab</kbd> <kbd>Shift+Tab</kbd></dt><dd>Next or previous item</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>Enter</kbd> <kbd>Space</kbd></dt><dd>Into focused item's first part</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>Esc</kbd> <kbd>Backspace</kbd></dt><dd>Up one level</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>←</kbd> <kbd>→</kbd></dt><dd>Sibling or pan</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>↑</kbd> <kbd>↓</kbd></dt><dd>Scroll panel or pan</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>+</kbd> <kbd>−</kbd></dt><dd>Zoom in or out</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>H</kbd></dt><dd>Fly home to start view</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>Ctrl</kbd> <kbd>K</kbd> or <kbd>/</kbd></dt><dd>Search everything</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>L</kbd></dt><dd>Toggle list view</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>X</kbd></dt><dd>Take the renderer apart</dd></div>\
               <div class=\"kbd-row\"><dt><kbd>?</kbd></dt><dd>This sheet</dd></div>\
             </dl>"
        ));
        if let Ok(Some(btn)) = self.sheet_el.query_selector(".sheet-close") {
            let cb_h = self.on_help.clone();
            let cb = Closure::<dyn FnMut()>::new(move || cb_h());
            let _ = btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
            cb.forget();
            if let Ok(he) = btn.dyn_into::<HtmlElement>() {
                let _ = he.focus();
            }
        }
    }

    pub fn open_shot_sheet(&mut self, doc: &Document, glass: &mut LiquidGlass, vp: Viewport, src: &str, alt: &str, origin: DVec2, reduced: bool) {
        self.sheet_last_focus = doc.active_element();
        self.sheet_is_help = false;
        self.sheet_open = true;
        let w = (vp.width - 48.0).min(960.0);
        let h = (vp.height - 48.0).min(720.0);
        let rect = GlassRect {
            x: (vp.width - w) * 0.5,
            y: (vp.height - h) * 0.5,
            w,
            h,
        };
        glass.open_sheet(origin, rect, reduced);
        self.sheet_el.set_attribute("aria-label", alt).ok();
        self.sheet_el.set_inner_html(&format!(
            "<div class=\"sheet-head\"><span class=\"sheet-caption\">{}</span><button type=\"button\" class=\"panel-btn sheet-close\" aria-label=\"Close\">{ICON_CLOSE}</button></div>\
             <div class=\"sheet-img-wrap\"><img src=\"{}\" alt=\"{}\" /></div>",
            escape_html(alt),
            escape_html(src),
            escape_html(alt)
        ));
        if let Ok(Some(btn)) = self.sheet_el.query_selector(".sheet-close") {
            let cb_h = self.on_help.clone();
            let cb = Closure::<dyn FnMut()>::new(move || cb_h());
            let _ = btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
            cb.forget();
            if let Ok(he) = btn.dyn_into::<HtmlElement>() {
                let _ = he.focus();
            }
        }
    }

    pub fn close_sheet(&mut self, glass: &mut LiquidGlass) {
        self.sheet_open = false;
        glass.close_sheet();
        if let Some(el) = self.sheet_last_focus.take() {
            if let Ok(he) = el.dyn_into::<HtmlElement>() {
                let _ = he.focus();
            }
        }
    }

    pub fn update_sheet(&mut self, glass: &LiquidGlass) {
        if glass.sheet_alpha <= 0.01 {
            let _ = self.sheet_el.style().set_property("opacity", "0");
            let _ = self.sheet_el.style().set_property("pointer-events", "none");
            return;
        }
        let r = glass.sheet_rect;
        if (r.x - self.sheet_cache_x).abs() > 0.1 || (r.y - self.sheet_cache_y).abs() > 0.1 {
            self.sheet_cache_x = r.x;
            self.sheet_cache_y = r.y;
            let _ = self.sheet_el.style().set_property("transform", &format!("translate3d({:.1}px, {:.1}px, 0)", r.x, r.y));
        }
        if (r.w - self.sheet_cache_w).abs() > 0.5 || (r.h - self.sheet_cache_h).abs() > 0.5 {
            self.sheet_cache_w = r.w;
            self.sheet_cache_h = r.h;
            let _ = self.sheet_el.style().set_property("width", &format!("{:.1}px", r.w));
            let _ = self.sheet_el.style().set_property("height", &format!("{:.1}px", r.h));
        }
        let ready = matches!(glass.sheet_phase, crate::gfx::glass::GlassPhase::Open) || glass.sheet_alpha > 0.7;
        let op = if ready && self.sheet_open { 1.0 } else { 0.0 };
        let _ = self.sheet_el.style().set_property("opacity", &format!("{op:.3}"));
        let _ = self.sheet_el.style().set_property("pointer-events", if op > 0.5 { "auto" } else { "none" });
    }
}

fn make_icon_btn(doc: &Document, cls: &str, label: &str, svg: &str) -> Result<HtmlElement, JsValue> {
    let b = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
    b.set_class_name(cls);
    b.set_attribute("type", "button")?;
    b.set_attribute("aria-label", label)?;
    b.set_inner_html(svg);
    Ok(b)
}

pub(crate) fn apply_transform_if_dirty(
    el: &HtmlElement,
    cache: &mut CachedTransform,
    x: f64,
    y: f64,
    scale: f64,
    opacity: f64,
    moving: bool,
    mode: u8,
) {
    let pos_dirty = (x - cache.x).abs() > 0.1 || (y - cache.y).abs() > 0.1 || (scale - cache.scale).abs() > 0.002;
    let op_dirty = (opacity - cache.opacity).abs() > 0.005;

    if moving != cache.moving {
        cache.moving = moving;
        let _ = el.style().set_property("will-change", if moving { "transform" } else { "auto" });
    }

    if pos_dirty {
        cache.x = x;
        cache.y = y;
        cache.scale = scale;
        // mode 0: top-centered under a point, 1: centered on it, 2: right edge at the point, middle,
        // 3: left edge at the point, middle, 4: bottom-centered above the point, 5: bottom-left corner at the point
        let t = match mode {
            5 => format!("translate3d({x:.1}px, {y:.1}px, 0) translate(0, -100%) scale({scale:.4})"),
            1 => format!("translate3d({x:.1}px, {y:.1}px, 0) translate(-50%, -50%) scale({scale:.4})"),
            2 => format!("translate3d({x:.1}px, {y:.1}px, 0) translate(-100%, -50%) scale({scale:.4})"),
            3 => format!("translate3d({x:.1}px, {y:.1}px, 0) translate(0, -50%) scale({scale:.4})"),
            4 => format!("translate3d({x:.1}px, {y:.1}px, 0) translate(-50%, -100%) scale({scale:.4})"),
            _ => format!("translate3d({x:.1}px, {y:.1}px, 0) translate(-50%, 0) scale({scale:.4})"),
        };
        let _ = el.style().set_property("transform", &t);
    }
    if op_dirty {
        cache.opacity = opacity;
        let _ = el.style().set_property("opacity", &format!("{opacity:.3}"));
    }
}

/// Accent colour per object as "r, g, b" (CSS custom property value).
fn accent_rgb(k: ObjectKind) -> &'static str {
    match k {
        ObjectKind::Salivo => "242, 77, 97",
        ObjectKind::Kiln => "242, 166, 90",
        ObjectKind::Csotic => "194, 107, 250",
        ObjectKind::Ingrassia => "235, 77, 117",
        ObjectKind::Uip => "240, 97, 178",
        _ => "156, 195, 255",
    }
}

/// Architecture figure: boxes on a 320 x 200 grid, arrows clipped at the box borders with a
/// flowing dash, and a caption that switches to a box's detail while it is hovered.
fn arch_html(a: &ArchData, uid: usize, acc: &str) -> String {
    const HW: f64 = 50.0;
    const HH: f64 = 17.0;
    let idx = |id: &str| a.nodes.iter().position(|n| n.id == id);
    let mut style = String::new();
    let mut edges = String::new();
    for e in &a.edges {
        let (Some(fi), Some(ti)) = (idx(&e.from), idx(&e.to)) else { continue };
        let (p, q) = (&a.nodes[fi], &a.nodes[ti]);
        let (dx, dy) = (q.x - p.x, q.y - p.y);
        let t = (HW / dx.abs().max(1e-6)).min(HH / dy.abs().max(1e-6));
        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
        let gap = 3.0 / len;
        let (t0, t1) = (t + gap, 1.0 - t - gap * 2.0);
        if t1 <= t0 {
            continue;
        }
        let d = format!(
            "M{:.1} {:.1}L{:.1} {:.1}",
            p.x + dx * t0,
            p.y + dy * t0,
            p.x + dx * t1,
            p.y + dy * t1
        );
        edges.push_str(&format!(
            "<g class=\"arch-edge e{fi} e{ti}\"><path class=\"arch-line\" d=\"{d}\" marker-end=\"url(#arr{uid})\"/><path class=\"arch-flow\" d=\"{d}\"/></g>"
        ));
    }
    let mut boxes = String::new();
    let mut caps = format!("<p class=\"arch-cap arch-cap-default\">{}</p>", escape_html(&a.caption));
    for (i, n) in a.nodes.iter().enumerate() {
        let detail = if n.detail.is_empty() { &n.sub } else { &n.detail };
        boxes.push_str(&format!(
            "<g class=\"arch-node n{i}\" style=\"--d:{:.2}s\"><title>{}</title><rect x=\"{:.1}\" y=\"{:.1}\" width=\"{}\" height=\"{}\" rx=\"9\"/><text class=\"arch-label\" x=\"{:.1}\" y=\"{:.1}\">{}</text><text class=\"arch-sub\" x=\"{:.1}\" y=\"{:.1}\">{}</text></g>",
            0.05 * i as f64,
            escape_html(detail),
            n.x - HW,
            n.y - HH,
            HW * 2.0,
            HH * 2.0,
            n.x,
            n.y - 2.0,
            escape_html(&n.label),
            n.x,
            n.y + 10.0,
            escape_html(&n.sub)
        ));
        caps.push_str(&format!(
            "<p class=\"arch-cap c{i}\"><b>{}</b> {}</p>",
            escape_html(&n.label),
            escape_html(detail)
        ));
        style.push_str(&format!(
            ".arch-{uid}:has(.n{i}:hover) .e{i}{{opacity:1;--hi:1}}.arch-{uid}:has(.n{i}:hover) .c{i}{{display:block}}"
        ));
    }
    format!(
        "<figure class=\"panel-arch arch-{uid}\" style=\"--acc:{acc}\"><style>{style}</style><div class=\"arch-head\"><span class=\"arch-dot\"></span>Architecture<span class=\"arch-hint\">hover a block</span></div><svg viewBox=\"-10 0 340 200\" role=\"img\" aria-hidden=\"true\"><defs><pattern id=\"grid{uid}\" width=\"10\" height=\"10\" patternUnits=\"userSpaceOnUse\"><path d=\"M10 0H0V10\" class=\"arch-grid\"/></pattern><marker id=\"arr{uid}\" viewBox=\"0 0 8 8\" refX=\"4\" refY=\"4\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M0 0L8 4L0 8z\" class=\"arch-arrow\"/></marker></defs><rect x=\"-10\" y=\"0\" width=\"340\" height=\"200\" fill=\"url(#grid{uid})\"/>{edges}{boxes}</svg><figcaption>{caps}</figcaption></figure>"
    )
}

pub fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
