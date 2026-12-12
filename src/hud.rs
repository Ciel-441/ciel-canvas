use crate::camera::{Camera, Viewport};
use crate::perf::PerfMonitor;
use crate::world::{NodeId, ObjectKind, World};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement};

pub const ICON_LIST: &str = r#"<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="8" y1="6" x2="21" y2="6"/><line x1="8" y1="12" x2="21" y2="12"/><line x1="8" y1="18" x2="21" y2="18"/><line x1="3" y1="6" x2="3.01" y2="6"/><line x1="3" y1="12" x2="3.01" y2="12"/><line x1="3" y1="18" x2="3.01" y2="18"/></svg>"#;
pub const ICON_CLOSE: &str = r#"<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;
pub const ICON_ARROW_LEFT: &str = r#"<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m12 19-7-7 7-7"/><path d="M19 12H5"/></svg>"#;
pub const ICON_HOME: &str = r#"<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>"#;
pub const ICON_EXT: &str = r#"<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M7 7h10v10"/><path d="M7 17 17 7"/></svg>"#;
pub const ICON_KEYBOARD: &str = r#"<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="20" height="16" x="2" y="4" rx="2"/><path d="M6 8h.001"/><path d="M10 8h.001"/><path d="M14 8h.001"/><path d="M18 8h.001"/><path d="M8 12h.001"/><path d="M12 12h.001"/><path d="M16 12h.001"/><path d="M7 16h10"/></svg>"#;

struct CrumbSeg {
    node_id: NodeId,
    full_text: String,
}

pub struct Hud {
    pub root: HtmlElement,
    breadcrumb_el: HtmlElement,
    scale_el: HtmlElement,
    list_label: HtmlElement,
    hint_el: HtmlElement,

    pub engine_toggle: bool,
    last_telemetry_ms: f64,
    displayed_scale: f64,
    last_scale_str: String,
    last_hud_opacity: f64,
    scale_hidden: Option<bool>,

    // Breadcrumb typing/erasing animation (Section 14.1)
    target_chain: Vec<NodeId>,
    crumb_segs: Vec<CrumbSeg>,
    typing_active: bool,
    erasing_active: bool,
    type_char_count: usize,
    type_timer_ms: f64,
    on_crumb_click: std::rc::Rc<dyn Fn(NodeId)>,

    // Hint dismissal
    pub hint_dismissed: bool,
    hint_opacity: f64,
    hint_fading_out: bool,
}

impl Hud {
    pub fn build(
        doc: &Document,
        overlay_root: &Element,
        is_touch: bool,
        on_crumb_click: std::rc::Rc<dyn Fn(NodeId)>,
        on_list_toggle: std::rc::Rc<dyn Fn()>,
        on_scale_toggle: std::rc::Rc<dyn Fn()>,
    ) -> Result<Self, JsValue> {
        let hud_root = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        hud_root.set_id("hud-root");
        hud_root.set_class_name("hud-root");
        hud_root.style().set_property("opacity", "0")?;
        overlay_root.append_child(&hud_root)?;

        // Top-left breadcrumb
        let bc = doc.create_element("nav")?.dyn_into::<HtmlElement>()?;
        bc.set_class_name("hud-breadcrumb");
        bc.set_attribute("aria-label", "Breadcrumb")?;
        hud_root.append_child(&bc)?;

        // Top-right List view toggle
        let list_btn = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
        list_btn.set_class_name("hud-list-btn");
        list_btn.set_attribute("type", "button")?;
        list_btn.set_inner_html(&format!("{ICON_LIST}<span class=\"hud-list-label\">List view</span>"));
        let list_label = list_btn
            .query_selector(".hud-list-label")?
            .unwrap()
            .dyn_into::<HtmlElement>()?;
        {
            let cb_l = on_list_toggle.clone();
            let cb = Closure::<dyn FnMut()>::new(move || cb_l());
            list_btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        hud_root.append_child(&list_btn)?;

        // Bottom-left scale readout
        let scale_el = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
        scale_el.set_class_name("hud-scale");
        scale_el.set_attribute("type", "button")?;
        scale_el.set_text_content(Some("1 : 1"));
        {
            let cb_s = on_scale_toggle.clone();
            let cb = Closure::<dyn FnMut()>::new(move || cb_s());
            scale_el.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        hud_root.append_child(&scale_el)?;

        // Bottom-center hint line
        let hint_el = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        hint_el.set_class_name("hud-hint");
        hint_el.set_attribute("aria-hidden", "true")?;
        let hint_text = if is_touch {
            "pinch to zoom · drag to move · tap anything"
        } else {
            "scroll or pinch to zoom · drag to move · click anything"
        };
        hint_el.set_text_content(Some(hint_text));
        hint_el.style().set_property("opacity", "0")?;
        hud_root.append_child(&hint_el)?;

        let hud = Self {
            root: hud_root,
            breadcrumb_el: bc,
            scale_el,
            list_label,
            hint_el,
            engine_toggle: false,
            last_telemetry_ms: -1000.0,
            displayed_scale: 1.0,
            last_scale_str: String::new(),
            last_hud_opacity: 0.0,
            scale_hidden: None,
            target_chain: Vec::new(),
            crumb_segs: vec![CrumbSeg {
                node_id: 0,
                full_text: "ciel".to_string(),
            }],
            typing_active: false,
            erasing_active: false,
            type_char_count: 4,
            type_timer_ms: 0.0,
            on_crumb_click,
            hint_dismissed: false,
            hint_opacity: 0.0,
            hint_fading_out: false,
        };
        hud.rebuild_breadcrumb_dom(doc, false);
        Ok(hud)
    }

    pub fn set_opacity(&mut self, op: f64) {
        if (op - self.last_hud_opacity).abs() > 0.005 {
            self.last_hud_opacity = op;
            let _ = self.root.style().set_property("opacity", &format!("{op:.3}"));
            let vis = if op > 0.01 { "visible" } else { "hidden" };
            let _ = self.root.style().set_property("visibility", vis);
        }
    }

    pub fn set_list_mode(&self, in_list: bool) {
        self.list_label.set_text_content(Some(if in_list { "Canvas view" } else { "List view" }));
    }

    pub fn dismiss_hint(&mut self) {
        if !self.hint_dismissed && !self.hint_fading_out {
            self.hint_fading_out = true;
        }
    }

    pub fn set_hint_visible(&mut self, show: bool, dt_ms: f64) {
        if self.hint_dismissed {
            return;
        }
        if self.hint_fading_out {
            self.hint_opacity = (self.hint_opacity - dt_ms / 400.0).max(0.0);
            let _ = self.hint_el.style().set_property("opacity", &format!("{:.3}", self.hint_opacity));
            if self.hint_opacity <= 0.001 {
                self.hint_dismissed = true;
                self.hint_fading_out = false;
                let _ = self.hint_el.style().set_property("display", "none");
            }
            return;
        }
        let target = if show { 1.0 } else { 0.0 };
        if (self.hint_opacity - target).abs() > 0.005 {
            let step = dt_ms / 300.0;
            if self.hint_opacity < target {
                self.hint_opacity = (self.hint_opacity + step).min(target);
            } else {
                self.hint_opacity = (self.hint_opacity - step).max(target);
            }
            let _ = self.hint_el.style().set_property("opacity", &format!("{:.3}", self.hint_opacity));
        }
    }

    pub fn set_focused(&mut self, doc: &Document, world: &World, focused: Option<NodeId>, is_phone: bool, reduced: bool) {
        let mut chain = match focused {
            Some(id) if id != 0 => world.path_to(id),
            _ => Vec::new(),
        };
        if is_phone && chain.len() > 2 {
            chain = chain[chain.len() - 2..].to_vec();
        }
        if chain == self.target_chain {
            return;
        }
        let growing = chain.len() >= self.target_chain.len() && !chain.is_empty();
        self.target_chain = chain.clone();

        if reduced {
            self.crumb_segs = build_segs(world, &chain);
            self.typing_active = false;
            self.erasing_active = false;
            self.rebuild_breadcrumb_dom(doc, false);
            return;
        }

        if growing {
            self.crumb_segs = build_segs(world, &chain);
            self.typing_active = true;
            self.erasing_active = false;
            self.type_char_count = 0;
            self.type_timer_ms = 0.0;
            self.rebuild_breadcrumb_dom(doc, true);
        } else {
            // Erase last segment at 10 ms per character, then snap to target
            if let Some(last) = self.crumb_segs.last() {
                self.erasing_active = true;
                self.typing_active = false;
                self.type_char_count = last.full_text.chars().count();
                self.type_timer_ms = 0.0;
            } else {
                self.crumb_segs = build_segs(world, &chain);
                self.rebuild_breadcrumb_dom(doc, false);
            }
        }
    }

    fn rebuild_breadcrumb_dom(&self, doc: &Document, typing_last: bool) {
        self.breadcrumb_el.set_inner_html("");
        let count = self.crumb_segs.len();
        for (i, seg) in self.crumb_segs.iter().enumerate() {
            let is_last = i + 1 == count;
            if i > 0 {
                if let Ok(sep) = doc.create_element("span") {
                    sep.set_class_name("crumb-sep");
                    sep.set_text_content(Some(" / "));
                    let _ = self.breadcrumb_el.append_child(&sep);
                }
            }
            let text = if is_last && typing_last {
                seg.full_text.chars().take(self.type_char_count).collect::<String>()
            } else {
                seg.full_text.clone()
            };

            if is_last && count > 1 {
                if let Ok(span) = doc.create_element("span") {
                    span.set_class_name("crumb-current");
                    span.set_text_content(Some(&text));
                    let _ = self.breadcrumb_el.append_child(&span);
                }
                if typing_last {
                    if let Ok(caret) = doc.create_element("span") {
                        caret.set_class_name("sky-caret crumb-caret");
                        caret.set_attribute("aria-hidden", "true").ok();
                        let _ = self.breadcrumb_el.append_child(&caret);
                    }
                }
            } else if let Ok(btn) = doc.create_element("button") {
                btn.set_class_name(if is_last { "crumb-link crumb-current" } else { "crumb-link" });
                let _ = btn.set_attribute("type", "button");
                btn.set_text_content(Some(&text));
                let nid = seg.node_id;
                let cb_ref = self.on_crumb_click.clone();
                let cb = Closure::<dyn FnMut()>::new(move || cb_ref(nid));
                let _ = btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
                cb.forget();
                let _ = self.breadcrumb_el.append_child(&btn);
            }
        }
    }

    pub fn update(
        &mut self,
        doc: &Document,
        world: &World,
        cam: &Camera,
        vp: Viewport,
        focused: Option<NodeId>,
        perf: &PerfMonitor,
        now_ms: f64,
        dt_ms: f64,
    ) {
        // Step breadcrumb typing / erasing
        if self.typing_active {
            self.type_timer_ms += dt_ms;
            let total_chars = self.crumb_segs.last().map(|s| s.full_text.chars().count()).unwrap_or(0);
            let target_chars = (self.type_timer_ms / 18.0).floor() as usize;
            if target_chars != self.type_char_count {
                self.type_char_count = target_chars.min(total_chars);
                if self.type_char_count >= total_chars {
                    self.typing_active = false;
                    self.rebuild_breadcrumb_dom(doc, false);
                } else {
                    self.rebuild_breadcrumb_dom(doc, true);
                }
            }
        } else if self.erasing_active {
            self.type_timer_ms += dt_ms;
            let steps = (self.type_timer_ms / 10.0).floor() as usize;
            if steps > 0 {
                self.type_timer_ms -= steps as f64 * 10.0;
                if self.type_char_count > steps {
                    self.type_char_count -= steps;
                    if let Some(last) = self.breadcrumb_el.last_element_child() {
                        if let Some(seg) = self.crumb_segs.last() {
                            let s: String = seg.full_text.chars().take(self.type_char_count).collect();
                            last.set_text_content(Some(&s));
                        }
                    }
                } else {
                    self.erasing_active = false;
                    self.crumb_segs = build_segs(world, &self.target_chain);
                    self.rebuild_breadcrumb_dom(doc, false);
                }
            }
        }

        // Scale readout or live engine telemetry (Section 14.2)
        // Hide scale readout on phones while bottom sheet covers the bottom 62% of screen
        let hide_scale_phone = vp.is_phone() && focused.is_some();
        if self.scale_hidden != Some(hide_scale_phone) {
            self.scale_hidden = Some(hide_scale_phone);
            let _ = self.scale_el.style().set_property("opacity", if hide_scale_phone { "0" } else { "1" });
            let _ = self.scale_el.style().set_property("pointer-events", if hide_scale_phone { "none" } else { "auto" });
        }

        let in_frame_inside = focused
            .map(|id| world.node(id).slug == "frame/inside")
            .unwrap_or(false);
        let show_engine = self.engine_toggle || in_frame_inside;

        if show_engine {
            if now_ms - self.last_telemetry_ms >= 250.0 {
                self.last_telemetry_ms = now_ms;
                let depth = cam.depth_level(world, vp).round() as u32;
                let text = format!(
                    "fps {} · {:.1} ms · {} draws · depth {} · loop {}",
                    perf.fps.round() as u32,
                    perf.avg_ms,
                    perf.draw_calls,
                    depth,
                    cam.loop_count
                );
                if text != self.last_scale_str {
                    self.last_scale_str = text.clone();
                    self.scale_el.set_text_content(Some(&text));
                }
            }
        } else {
            let ratio = cam.effective_zoom_ratio(world, vp).max(0.01);
            // Smoothly count toward target ratio
            let alpha = 1.0 - (-dt_ms / 80.0).exp();
            self.displayed_scale += (ratio - self.displayed_scale) * alpha;
            let formatted = format_scale(self.displayed_scale, cam.loop_count);
            if formatted != self.last_scale_str {
                self.last_scale_str = formatted.clone();
                self.scale_el.set_text_content(Some(&formatted));
            }
        }
    }
}

fn build_segs(world: &World, chain: &[NodeId]) -> Vec<CrumbSeg> {
    let mut segs = vec![CrumbSeg {
        node_id: 0,
        full_text: "ciel".to_string(),
    }];
    for &id in chain {
        let n = world.node(id);
        let short = n.slug.rsplit('/').next().unwrap_or(&n.slug).to_string();
        segs.push(CrumbSeg {
            node_id: id,
            full_text: short,
        });
    }
    segs
}

fn format_scale(ratio: f64, loop_count: u32) -> String {
    let base = if ratio >= 1_000_000.0 {
        let m = ratio / 1_000_000.0;
        if m >= 100.0 {
            format!("1 : {:.0} M", m)
        } else if m >= 10.0 {
            format!("1 : {:.1} M", m)
        } else {
            format!("1 : {:.2} M", m)
        }
    } else if ratio >= 100.0 {
        format!("1 : {:.0}", ratio)
    } else if ratio >= 10.0 {
        let rounded = format!("{:.1}", ratio);
        format!("1 : {}", rounded.trim_end_matches(".0"))
    } else if ratio >= 1.0 {
        let s = format!("{:.2}", ratio);
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        format!("1 : {trimmed}")
    } else {
        format!("1 : {:.2}", ratio)
    };
    if loop_count > 1 {
        format!("{base} · loop {loop_count}")
    } else {
        base
    }
}

#[allow(dead_code)]
fn _keep_kind(_k: ObjectKind) {}
