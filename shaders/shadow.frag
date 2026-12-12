#version 300 es
precision highp float;

in vec2 v_local;
out vec4 fragColor;

uniform float u_opacity;  // 0.38 at rest * object opacity
uniform float u_softness; // 1.0 at rest, slightly softer on hover

void main() {
    float r = length(v_local);
    float falloff = exp(-3.4 * r * r / u_softness) * smoothstep(1.0, 0.35, r);
    float a = clamp(falloff * u_opacity, 0.0, 1.0);
    fragColor = vec4(0.0, 0.0, 0.0, a);
}
