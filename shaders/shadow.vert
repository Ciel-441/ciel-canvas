#version 300 es
precision highp float;

layout(location = 0) in vec2 a_pos; // [-1, 1]

out vec2 v_local;

uniform vec2 u_center_px;    // screen center in physical pixels (top-left origin)
uniform vec2 u_half_size_px; // shadow half-axes in physical pixels
uniform vec2 u_resolution;

void main() {
    v_local = a_pos;
    vec2 px = u_center_px + a_pos * u_half_size_px;
    vec2 ndc = vec2(
        (px.x / u_resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / u_resolution.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
}
