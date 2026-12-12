#version 300 es
precision highp float;

in vec2 v_uv;
in float v_edge;
in float v_grow_t;
in float v_branch;
in vec3 v_color;
in float v_kind;
in vec2 v_world;
in float v_interact;

out vec4 fragColor;

uniform float u_time;
uniform float u_grow;           // 0..1 opening radial bloom progress
uniform float u_alpha;          // global opacity (dims softly when focused)
uniform float u_hover_branch;   // -1 or 0..8
uniform float u_hover_pulse_t;  // 0..1 traveling light pulse
uniform vec2 u_hero_pos;        // (0, -70) anchor of hero text

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

float noise2(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    float a = hash21(i);
    float b = hash21(i + vec2(1.0, 0.0));
    float c = hash21(i + vec2(0.0, 1.0));
    float d = hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

float smooth_fbm(vec2 p) {
    float v = 0.0;
    v += 0.65 * noise2(p);
    v += 0.35 * noise2(p * 1.9 + vec2(3.1, 7.4));
    return v;
}

void main() {
    if (u_alpha <= 0.004) discard;

    float tip_head = u_grow;
    float reveal = smoothstep(v_grow_t - 0.055, v_grow_t + 0.02, tip_head);
    if (reveal <= 0.002) discard;

    float d_tip = tip_head - v_grow_t;
    float tip_flash = (u_grow < 0.995)
        ? exp(-85.0 * d_tip * d_tip) * step(-0.04, d_tip)
        : 0.0;

    float branch_boost = 0.0;
    float branch_pulse = 0.0;
    if (u_hover_branch > 0.5 && abs(v_branch - u_hover_branch) < 0.25) {
        branch_boost = 0.38;
        float pd = v_grow_t - u_hover_pulse_t;
        branch_pulse = exp(-36.0 * pd * pd) * 0.95;
    }

    vec3 col = v_color;
    float alpha = 0.0;
    vec3 sky_col = vec3(0.6118, 0.7647, 1.0);

    if (v_kind < 0.5) {
        // 0: Bark: rounded limb shading, fine bark mottling, soft coloured rim glow
        float e = clamp(v_uv.x, -1.0, 1.0);
        float ae = abs(e);
        float cyl = sqrt(max(1.0 - e * e, 0.0));
        float lit = 0.30 + 0.70 * cyl * (0.78 - 0.22 * e);
        float grain = 0.80 + 0.40 * smooth_fbm(v_world * vec2(0.11, 0.07));
        vec3 wood = (vec3(0.045, 0.050, 0.085) + v_color * 0.26) * lit * grain;
        float rim = smoothstep(0.55, 0.92, ae) * smoothstep(1.0, 0.88, ae);
        col = wood + v_color * rim * 0.40;
        alpha = smoothstep(1.0, 0.78, ae) * 0.95;
    } else if (v_kind < 1.5) {
        // 1: Atmospheric haze
        float r2 = dot(v_uv, v_uv);
        float cloud = exp(-3.2 * r2) * smoothstep(1.0, 0.55, sqrt(r2));
        col = v_color;
        alpha = cloud * 0.13;
    } else if (v_kind < 2.5 || v_kind > 6.5) {
        // 2: Sharp front leaf, 7: out-of-focus back leaf. Ovate blade, pointed tip.
        bool back = v_kind > 6.5;
        float t = clamp(v_uv.x * 0.5 + 0.5, 0.0, 1.0);
        float y = v_uv.y - 0.10 * sin(t * 3.14159);
        float env = 2.3 * pow(max(t, 0.001), 0.55) * pow(max(1.0 - t, 0.001), 0.85);
        float d = abs(y) - env;
        if (back) {
            float body = smoothstep(0.30, -0.35, d);
            if (body <= 0.003) discard;
            col = v_color * 0.50;
            alpha = body * 0.36;
        } else {
            float body = smoothstep(0.05, -0.08, d);
            float halo = exp(-14.0 * max(d, 0.0) * max(d, 0.0)) * 0.08 * smoothstep(1.0, 0.8, length(v_uv));
            if (body + halo <= 0.003) discard;
            float light = 0.80 + 0.20 * clamp(y / max(env, 0.05), -1.0, 1.0);
            float midrib = exp(-40.0 * abs(y)) * smoothstep(0.95, 0.10, t);
            float rim = smoothstep(-0.12, -0.01, d) * smoothstep(0.04, -0.02, d);
            vec3 hi = min(v_color * 1.3 + vec3(0.18), vec3(1.0));
            col = v_color * light * (0.68 + 0.42 * t) + hi * (midrib * 0.22 + rim * 0.30);
            alpha = clamp(body * 0.92 + halo, 0.0, 0.95);
        }
    } else if (v_kind < 3.5) {
        // 3: Small five-petal blossom
        vec2 uv = v_uv;
        float r = length(uv);
        float ang = (r > 0.001) ? atan(uv.y, uv.x) : 0.0;
        float c5 = cos(ang * 5.0);
        float pr = 0.55 + 0.25 * c5 - 0.10 * pow(max(0.0, -c5), 4.0);
        float fd = r - pr;
        float halo = exp(-14.0 * max(fd, 0.0) * max(fd, 0.0)) * 0.14 * smoothstep(1.0, 0.75, r);
        float flower = smoothstep(0.06, -0.05, fd);
        if (flower + halo <= 0.003) discard;
        float stamen = exp(-34.0 * r * r);
        col = mix(v_color * 0.65, min(v_color * 1.12 + vec3(0.18), vec3(1.0)), smoothstep(0.12, pr, r));
        col += vec3(1.0, 0.92, 0.65) * stamen * 0.7;
        alpha = clamp(flower * 0.85 + halo, 0.0, 0.92);
    } else {
        // 6: Firefly: soft core, faint glow, slow twinkle
        float r = length(v_uv);
        if (r >= 1.0) discard;
        float twinkle = 0.55 + 0.45 * sin(u_time * 1.7 + v_world.x * 0.06 + v_world.y * 0.08);
        float glow = (exp(-9.0 * r * r) + 0.35 * exp(-3.0 * r * r)) * smoothstep(1.0, 0.6, r);
        col = mix(v_color, vec3(0.96, 0.98, 1.0), exp(-20.0 * r * r));
        alpha = clamp(glow * twinkle * 0.8, 0.0, 1.0);
    }

    // Keep Hero text ("Ciel" + "Developer...") crystal-clear and veil roots behind bottom "The fourth wall" label
    vec2 h_delta = (v_world - (u_hero_pos + vec2(0.0, 102.0))) / vec2(275.0, 138.0);
    float hero_quiet = smoothstep(0.58, 1.28, length(h_delta));
    vec2 f_delta = (v_world - vec2(0.0, 446.0)) / vec2(175.0, 62.0);
    float frame_lbl_quiet = smoothstep(0.45, 1.18, length(f_delta));
    float hero_mask = mix(0.10, 1.0, hero_quiet) * mix(0.24, 1.0, frame_lbl_quiet);

    float glow_mix = clamp(v_interact * 0.78 + branch_boost + branch_pulse + tip_flash, 0.0, 1.0);
    col = mix(col, mix(v_color * 1.35, sky_col, 0.42), v_interact * 0.58);
    col += vec3(0.94, 0.97, 1.0) * (tip_flash * 0.85 + branch_pulse * 0.62);

    float final_alpha = clamp(alpha * reveal * hero_mask * u_alpha * (0.94 + 0.30 * glow_mix), 0.0, 0.98);
    fragColor = vec4(col * final_alpha, final_alpha);
}
