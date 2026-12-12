use crate::world::{NodeId, World};

/// URL hash routing (`#/kiln/linkers`) with browser history support.
pub fn current_hash_slug() -> Option<String> {
    let win = web_sys::window()?;
    let hash = win.location().hash().ok()?;
    let trimmed = hash.trim_start_matches('#').trim_matches('/');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn push_route(world: &World, node_id: NodeId) {
    let Some(win) = web_sys::window() else { return };
    let Ok(hist) = win.history() else { return };
    let target_hash = if node_id == 0 {
        "#/".to_string()
    } else {
        format!("#/{}", world.node(node_id).slug)
    };
    if let Ok(cur) = win.location().hash() {
        if cur == target_hash || (node_id == 0 && cur.is_empty()) {
            return;
        }
    }
    let _ = hist.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&target_hash));
}

pub fn resolve_hash(world: &World) -> NodeId {
    current_hash_slug()
        .and_then(|s| world.find_by_slug(&s))
        .unwrap_or(0)
}
