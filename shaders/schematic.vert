#version 300 es
precision highp float;

layout(location = 0) in vec2 a_local;    // normalized coordinates relative to object radius
layout(location = 1) in vec2 a_dir;      // perpendicular unit normal
layout(location = 2) in float a_half_w;  // pixel half width
layout(location = 3) in float a_edge;    // -1..+1 across stroke width
layout(location = 4) in float a_order;   // 0..1 reveal order around object
layout(location = 5) in vec3 a_color;    // base RGB tint
layout(location = 6) in float a_rot_grp; // 0=static, 1=slow CW ring, 2=slow CCW ring, 10+i=leader line to callout i
layout(location = 7) in float a_dash;    // arc/line coordinate for dashed lines (0 = solid)

out float v_edge;
out float v_order;
out vec3 v_color;
out float v_dash;
out float v_interact;

uniform vec2 u_center_px;   // focused object center in physical pixels
uniform float u_radius_px;  // focused object radius in physical pixels
uniform vec2 u_resolution;
uniform float u_dpr;
uniform float u_time;
uniform float u_grow;       // 0..1 unfurl progress
uniform vec2 u_pointer_px;  // physical pointer position
uniform float u_pointer_on; // 0..1
uniform float u_hot;        // hovered or pinned callout index, -1 for none

void main() {
    vec2 lp = a_local;
    vec2 ldir = a_dir;

    if (a_rot_grp > 0.5 && a_rot_grp < 2.5) {
        float dir_s = (a_rot_grp < 1.5) ? 1.0 : -1.0;
        float ang = u_time * 0.06 * dir_s;
        float c = cos(ang), s = sin(ang);
        lp = vec2(lp.x * c - lp.y * s, lp.x * s + lp.y * c);
        ldir = vec2(ldir.x * c - ldir.y * s, ldir.x * s + ldir.y * c);
    }
    float hot = (a_rot_grp > 9.5 && abs(a_rot_grp - 10.0 - u_hot) < 0.5) ? 1.0 : 0.0;

    // Subtle unfold scale outward from object center
    float pop = smoothstep(a_order - 0.12, a_order + 0.08, u_grow);
    float ease_pop = 1.0 - pow(1.0 - pop, 3.0);
    lp *= mix(0.72, 1.0, ease_pop);

    vec2 px = u_center_px + lp * u_radius_px;

    float interact = hot;
    if (u_pointer_on > 0.01) {
        float dp = length(px - u_pointer_px);
        float max_d = 170.0 * u_dpr;
        if (dp < max_d) {
            float k = pow(1.0 - dp / max_d, 2.0) * u_pointer_on;
            interact = max(interact, k);
            vec2 push = (dp > 1.0) ? ((px - u_pointer_px) / dp) : vec2(0.0);
            px += push * (3.5 * u_dpr * k);
        }
    }

    px += ldir * (a_half_w * u_dpr * (1.0 + 0.8 * hot));
    vec2 ndc = vec2(
        (px.x / u_resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / u_resolution.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
    v_edge = a_edge;
    v_order = a_order;
    v_color = a_color;
    v_dash = a_dash;
    v_interact = interact;
}
