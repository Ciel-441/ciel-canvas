#version 300 es
// Draws particles from anchor space with the same 30 degree perspective as mesh.vert.
precision highp float;

layout(location = 0) in vec4 a_pos; // xyz, seed
layout(location = 1) in vec4 a_vel; // xyz, unused

out vec3 v_col;
out float v_bright;

uniform vec2 u_center_px;   // anchor center, physical px, top-left origin
uniform float u_radius_px;  // anchor radius, physical px
uniform vec2 u_resolution;
uniform float u_size_px;    // base sprite size, physical px
uniform vec3 u_col_a;
uniform vec3 u_col_b;
uniform float u_alpha;

void main() {
    vec3 p = a_pos.xyz;
    float d = 3.7320508;
    float w = max(d - p.z, 0.25);
    vec2 proj = p.xy / (w * 0.26794919);
    vec2 px = u_center_px + vec2(proj.x, -proj.y) * u_radius_px;
    gl_Position = vec4(px.x / u_resolution.x * 2.0 - 1.0, 1.0 - px.y / u_resolution.y * 2.0, 0.0, 1.0);

    float persp = d / w;
    gl_PointSize = clamp(u_size_px * persp * (0.7 + 0.6 * fract(a_pos.w * 7.13)), 1.0, 48.0);

    float speed = length(a_vel.xyz);
    v_col = mix(u_col_a, u_col_b, fract(a_pos.w * 3.7));
    v_bright = (0.32 + 0.9 * smoothstep(0.05, 1.6, speed)) * u_alpha * clamp(persp, 0.6, 1.4);
}
