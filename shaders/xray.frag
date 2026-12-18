#version 300 es
// Shows a render target as a floating card: the live texture, a faint card backing behind transparent
// layers and a thin glowing border. Card and border scale with u_card / u_border, so at 0 the layer is
// drawn exactly as the texture (the collapsed view matches the normal frame).
precision highp float;

in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_tex;
uniform float u_alpha;   // layer opacity (dimmed when another layer is highlighted)
uniform float u_card;    // 0..1 card backing amount
uniform float u_border;  // 0..1+ border glow amount
uniform float u_opaque;  // 1: treat the texture as opaque
uniform vec3 u_tint;

void main() {
    vec4 c = texture(u_tex, v_uv);
    if (u_opaque > 0.5) c.a = 1.0;
    // Premultiplied 6% white card under the layer
    c += (1.0 - c.a) * vec4(vec3(0.06), 0.06) * u_card;

    float e = min(min(v_uv.x, 1.0 - v_uv.x), min(v_uv.y, 1.0 - v_uv.y));
    float w = max(fwidth(e), 1e-5);
    float line = 1.0 - smoothstep(w * 0.8, w * 2.2, e);
    float glow = exp(-e / (w * 14.0)) * 0.3;
    float b = (line + glow) * u_border;
    c.rgb += u_tint * b;
    c.a = min(1.0, c.a + b * 0.8);
    fragColor = c * u_alpha;
}
