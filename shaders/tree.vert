#version 300 es
precision highp float;

layout(location = 0) in vec2 a_pos;       // world position (branch spine or quad center)
layout(location = 1) in vec2 a_dir;       // ribbon perpendicular normal OR full quad corner offset from center
layout(location = 2) in float a_half_w;   // ribbon half-width OR quad local U (-1..+1)
layout(location = 3) in float a_edge;     // ribbon edge (-1..+1) OR quad local V (-1..+1)
layout(location = 4) in float a_grow_t;   // normalized radial grow threshold 0..1
layout(location = 5) in float a_branch;   // 0=trunk, 1..8=object branches, 9=roots
layout(location = 6) in vec3 a_color;     // branch / flora RGB
layout(location = 7) in float a_kind;     // 0=bark ribbon, 1=haze, 2=leaf, 3=blossom, 6=firefly, 7=soft back leaf

out vec2 v_uv;
out float v_edge;
out float v_grow_t;
out float v_branch;
out vec3 v_color;
out float v_kind;
out vec2 v_world;
out float v_interact;

uniform vec2 u_cam_root;       // camera center in root world coordinates
uniform float u_scale;         // pixels per root world unit
uniform vec2 u_vp_css;         // viewport size in CSS pixels
uniform float u_time;          // seconds
uniform float u_grow;          // 0..1 opening radial bloom progress
uniform vec2 u_pointer_world;  // pointer in root world units
uniform vec2 u_pointer_vel;    // pointer velocity in world units/s (smoothed)
uniform float u_pointer_active;// 0..1
uniform vec2 u_ripple_world;   // click ripple origin in root units
uniform float u_ripple_t;      // 0..1 (1 = inactive/finished)
uniform float u_hover_branch;  // -1 or 0..8

void main() {
    float pop = smoothstep(a_grow_t - 0.05, a_grow_t + 0.09, u_grow);
    float ease_pop = 1.0 - pow(1.0 - pop, 3.0);

    vec2 p = a_pos;
    float interact = 0.0;

    // Gentle living canopy breeze (anchored near bottom trunk/roots, livelier toward tips & flames)
    float anchor_sway = smoothstep(0.14, 0.92, a_grow_t);
    float amp = (a_kind > 0.5) ? 4.5 : 2.8;
    amp *= anchor_sway;
    float phase = p.x * 0.009 + p.y * 0.011 + a_branch * 1.17;
    p += vec2(
        sin(u_time * 0.92 + phase) * amp,
        cos(u_time * 0.74 + phase * 1.27) * (amp * 0.52)
    );

    // Interactive cursor breeze & magnetic glow
    if (u_pointer_active > 0.01) {
        vec2 dp = p - u_pointer_world;
        float d = length(dp);
        float rad = 240.0;
        if (d < rad) {
            float k = pow(1.0 - d / rad, 2.0) * u_pointer_active;
            vec2 push_dir = (d > 1.0) ? (dp / d) : vec2(0.0, -1.0);
            vec2 drag = clamp(u_pointer_vel * 0.04, vec2(-22.0), vec2(22.0));
            p += (push_dir * 13.0 + drag) * k * anchor_sway;
            interact = max(interact, k);
        }
    }

    // Hovered branch subtle buoyant lift & highlight
    if (u_hover_branch > 0.5 && abs(a_branch - u_hover_branch) < 0.25) {
        p += normalize(p - vec2(0.0, 260.0) + vec2(0.0, -0.01)) * (4.0 * anchor_sway);
        interact = max(interact, 0.85);
    }

    // Click radial shockwave ripple across tree
    if (u_ripple_t < 0.999) {
        float wave_r = u_ripple_t * 720.0;
        float dist_click = length(p - u_ripple_world);
        float band = exp(-pow((dist_click - wave_r) / 76.0, 2.0)) * (1.0 - u_ripple_t);
        vec2 out_dir = (dist_click > 1.0) ? ((p - u_ripple_world) / dist_click) : vec2(0.0, -1.0);
        p += out_dir * (16.0 * band) * smoothstep(0.08, 0.85, a_grow_t);
        interact = max(interact, band);
    }

    if (a_kind < 0.5) {
        // Bark ribbon expansion perpendicular to spine
        float width_scale = 0.28 + 0.72 * ease_pop;
        float min_world_half = 0.75 / max(u_scale, 0.05);
        float hw = max(abs(a_half_w), min_world_half) * (a_half_w < 0.0 ? -1.0 : 1.0);
        p += a_dir * (hw * width_scale);
        v_uv = vec2(a_edge, a_grow_t);
    } else {
        // Oriented quad sprite (offset in a_dir, local UVs in a_half_w / a_edge)
        float sc = (a_kind < 1.5) ? (0.45 + 0.55 * ease_pop) : ease_pop;
        p += a_dir * sc;
        v_uv = vec2(a_half_w, a_edge);
    }

    vec2 screen_css = u_vp_css * 0.5 + (p - u_cam_root) * u_scale;
    vec2 ndc = vec2(
        (screen_css.x / u_vp_css.x) * 2.0 - 1.0,
        1.0 - (screen_css.y / u_vp_css.y) * 2.0
    );

    gl_Position = vec4(ndc, 0.0, 1.0);
    v_edge = a_edge;
    v_grow_t = a_grow_t;
    v_branch = a_branch;
    v_color = a_color;
    v_kind = a_kind;
    v_world = p;
    v_interact = interact;
}
