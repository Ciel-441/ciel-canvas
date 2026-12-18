#version 300 es
// One render-pass layer of the X-ray view: a unit quad (4 vertices, triangle strip) placed by u_mvp.
precision highp float;

uniform mat4 u_mvp;
out vec2 v_uv;

void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    v_uv = c;
    gl_Position = u_mvp * vec4(c * 2.0 - 1.0, 0.0, 1.0);
}
