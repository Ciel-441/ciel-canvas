#version 300 es
precision highp float;

in vec2 v_uv;
out vec4 fragColor;

uniform vec2 u_resolution;      // physical pixels
uniform float u_dpr;
uniform vec3 u_bg_color;        // ink-0 blended toward ink-dawn
uniform vec2 u_grid_off_fine;   // fractional offset in fine cell units [0, 1)
uniform vec2 u_grid_off_coarse; // fractional offset in coarse cell units [0, 1)
uniform float u_fine_px;        // fine spacing in physical pixels
uniform float u_coarse_px;      // coarse spacing in physical pixels
uniform float u_blend;          // fract(log6(scale))
uniform float u_grid_alpha;     // opening fade-in (0..1)

void main() {
    // Screen pixel coordinate (top-left origin for +y down consistency)
    vec2 px = vec2(gl_FragCoord.x, u_resolution.y - gl_FragCoord.y);
    vec2 center = u_resolution * 0.5;
    vec2 rel = px - center;

    // Fine grid
    vec2 f_cell = (rel / u_fine_px) + u_grid_off_fine;
    vec2 f_delta = (fract(f_cell) - 0.5) * u_fine_px;
    float f_dist = length(f_delta);
    float f_dot = 1.0 - smoothstep(0.35 * u_dpr, 0.95 * u_dpr, f_dist);

    // Coarse grid
    vec2 c_cell = (rel / u_coarse_px) + u_grid_off_coarse;
    vec2 c_delta = (fract(c_cell) - 0.5) * u_coarse_px;
    float c_dist = length(c_delta);
    float c_dot = 1.0 - smoothstep(0.35 * u_dpr, 0.95 * u_dpr, c_dist);

    // Edge fade within 18% of screen edges (Section 5.4)
    vec2 edge = min(v_uv, 1.0 - v_uv);
    float edge_fade = smoothstep(0.0, 0.18, edge.x) * smoothstep(0.0, 0.18, edge.y);

    // Paper color #EEF0F5 at 8% ('line' token), modulated by 55% fine / 85% coarse & log6 blend
    float fine_w = (1.0 - u_blend) * 0.55;
    float coarse_w = mix(0.85, 0.55, u_blend);
    float dot_alpha = max(f_dot * fine_w, c_dot * coarse_w) * 0.08 * edge_fade * u_grid_alpha;

    vec3 line_col = vec3(0.9333, 0.9412, 0.9608);
    vec3 col = mix(u_bg_color, line_col, dot_alpha);

    // Vignette: black at 6% in the corners (Section 3.1)
    vec2 d_uv = (v_uv - 0.5) * 1.41421356;
    float vig = smoothstep(0.35, 1.05, length(d_uv)) * 0.06;
    col *= (1.0 - vig);

    fragColor = vec4(col, 1.0);
}
