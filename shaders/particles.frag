#version 300 es
// Soft round sprite, premultiplied for additive blending.
precision mediump float;

in vec3 v_col;
in float v_bright;
out vec4 fragColor;

void main() {
    vec2 q = gl_PointCoord * 2.0 - 1.0;
    float r2 = dot(q, q);
    if (r2 > 1.0) discard;
    float a = (1.0 - r2);
    a *= a * v_bright;
    vec3 c = v_col * a + vec3(a * a * 0.25);
    fragColor = vec4(c, a * 0.5);
}
