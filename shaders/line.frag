#version 300 es
precision highp float;

in float v_edge;
out vec4 fragColor;

uniform float u_opacity;

void main() {
    float dist = abs(v_edge);
    float fw = max(fwidth(dist), 0.02);
    float cov = 1.0 - smoothstep(0.5 - fw, 0.5 + fw, dist);
    // 'line' is paper (#EEF0F5) at 8%, multiplied by line opacity (0.70 at rest, 0.15 unfocused)
    vec3 col = vec3(0.9333, 0.9412, 0.9608);
    float a = cov * 0.08 * u_opacity;
    fragColor = vec4(col * a, a);
}
