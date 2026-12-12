#version 300 es
precision highp float;

in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_tex;
uniform float u_opacity;

void main() {
    vec4 c = texture(u_tex, v_uv);
    fragColor = c * u_opacity;
}
