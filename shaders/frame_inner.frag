#version 300 es
precision highp float;

in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_tex;
uniform float u_opacity;
uniform vec2 u_uv_scale;

void main() {
    vec2 centered = (v_uv - 0.5) * u_uv_scale + 0.5;
    vec2 uv = clamp(centered, 0.002, 0.998);
    vec3 col = texture(u_tex, uv).rgb;
    fragColor = vec4(col * u_opacity, u_opacity);
}
