#version 300 es
precision highp float;

layout(location = 0) in vec2 a_pos_px;
layout(location = 1) in float a_edge; // -1 or +1 across line normal

out float v_edge;

uniform vec2 u_resolution;

void main() {
    v_edge = a_edge;
    vec2 ndc = vec2(
        (a_pos_px.x / u_resolution.x) * 2.0 - 1.0,
        1.0 - (a_pos_px.y / u_resolution.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
}
