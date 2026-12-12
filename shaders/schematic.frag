#version 300 es
precision highp float;

in float v_edge;
in float v_order;
in vec3 v_color;
in float v_dash;
in float v_interact;

out vec4 fragColor;

uniform float u_grow;
uniform float u_alpha;
uniform float u_time;

void main() {
    if (u_alpha <= 0.004) discard;
    float reveal = smoothstep(v_order - 0.08, v_order + 0.04, u_grow);
    if (reveal <= 0.002) discard;

    float dist = abs(v_edge);
    float fw = max(fwidth(dist), 0.05);
    float line_cov = 1.0 - smoothstep(0.45 - fw, 0.95 + fw, dist);

    // Optional dashed pattern along curve length
    float dash_mask = 1.0;
    if (v_dash > 0.001) {
        float phase = fract(v_dash * 2.2 - u_time * 0.12);
        dash_mask = smoothstep(0.18, 0.28, phase) * (1.0 - smoothstep(0.68, 0.78, phase));
    }

    vec3 sky_col = vec3(0.6118, 0.7647, 1.0);
    vec3 col = mix(v_color, sky_col, clamp(v_interact * 0.85, 0.0, 1.0));
    float alpha = line_cov * dash_mask * reveal * u_alpha * (0.42 + 0.58 * v_interact);
    alpha = clamp(alpha, 0.0, 0.92);

    fragColor = vec4(col * alpha, alpha);
}
