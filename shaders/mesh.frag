#version 300 es
precision highp float;
precision highp int;

in vec3 v_norm_view;
in vec3 v_local_pos;
in float v_glaze;

out vec4 fragColor;

// Materials (colors in sRGB). glaze channel: 0 body, 0.5 accent, 1 face.
uniform vec4 u_body;        // rgb, metalness
uniform vec2 u_body_rc;     // roughness, clearcoat
uniform vec4 u_acc;         // rgb, metalness
uniform vec3 u_acc_rce;     // roughness, clearcoat, emissive strength
uniform int u_face_mode;    // 0 = face uses accent material, 1 = logo decal on dark face, 2 = face is the logo
uniform float u_face_r;     // face radius in mesh units (logo fills it)
uniform sampler2D u_face;

uniform float u_opacity;
uniform float u_hover;      // 0..1 hover / keyboard focus
uniform float u_flash;      // 0..1 retract absorb flash

const float PI = 3.14159265;
const vec3 KEY = vec3(-0.6, 0.55, 0.6);

vec3 to_lin(vec3 c) { return pow(c, vec3(2.2)); }

// Studio environment: dark floor, cool horizon, two soft boxes (key top-left, sky-blue right).
vec3 env(vec3 r, float rough) {
    vec3 sky = mix(vec3(0.030, 0.036, 0.055), vec3(0.20, 0.26, 0.36), smoothstep(-0.2, 0.9, r.y));
    vec3 c = mix(vec3(0.012, 0.013, 0.018), sky, smoothstep(-0.25, 0.05, r.y));
    float sharp = mix(60.0, 6.0, rough);
    float key = pow(max(dot(r, normalize(vec3(-0.55, 0.62, 0.55))), 0.0), sharp);
    float rim = pow(max(dot(r, normalize(vec3(0.85, 0.25, 0.25))), 0.0), sharp);
    float top = pow(max(dot(r, normalize(vec3(0.0, 1.0, 0.15))), 0.0), sharp * 0.5);
    c += vec3(1.0, 0.95, 0.90) * key * mix(3.2, 0.9, rough);
    c += vec3(0.24, 0.62, 1.0) * rim * mix(2.4, 0.7, rough);
    c += vec3(0.9, 0.92, 1.0) * top * 0.35;
    return c;
}

float ggx(float ndh, float a) {
    float a2 = a * a;
    float d = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d);
}

vec3 light_dir(vec3 n, vec3 v, vec3 l, vec3 lc, vec3 base, float metal, float rough) {
    float ndl = max(dot(n, l), 0.0);
    if (ndl <= 0.0) return vec3(0.0);
    vec3 h = normalize(l + v);
    float ndh = max(dot(n, h), 0.0);
    float a = max(rough * rough, 0.02);
    vec3 f0 = mix(vec3(0.04), base, metal);
    vec3 F = f0 + (1.0 - f0) * pow(1.0 - max(dot(h, v), 0.0), 5.0);
    float k = a * 0.5;
    float ndv = max(dot(n, v), 0.001);
    float G = (ndl / (ndl * (1.0 - k) + k)) * (ndv / (ndv * (1.0 - k) + k));
    vec3 spec = ggx(ndh, a) * F * G / (4.0 * ndl * ndv + 0.001);
    vec3 diff = (1.0 - F) * (1.0 - metal) * base / PI;
    return (diff + spec) * lc * ndl;
}

vec3 shade(vec3 n, vec3 v, vec3 base, float metal, float rough, float coat) {
    vec3 c = vec3(0.0);
    c += light_dir(n, v, normalize(KEY), vec3(1.0, 0.94, 0.88) * 3.0, base, metal, rough);
    c += light_dir(n, v, normalize(vec3(0.8, 0.3, -0.45)), vec3(0.24, 0.62, 1.0) * 3.4, base, metal, rough);
    c += light_dir(n, v, normalize(vec3(0.1, 1.0, 0.3)), vec3(1.0, 0.97, 0.94) * 0.9, base, metal, rough);
    float ndv = max(dot(n, v), 0.0);
    vec3 f0 = mix(vec3(0.04), base, metal);
    vec3 F = f0 + (1.0 - f0) * pow(1.0 - ndv, 5.0) * (1.0 - rough * 0.7);
    vec3 r = reflect(-v, n);
    c += env(r, rough) * F;
    c += (1.0 - metal) * base * (env(n, 1.0) * 0.55 + vec3(0.05));
    if (coat > 0.0) {
        float fc = 0.04 + 0.96 * pow(1.0 - ndv, 5.0);
        c = c * (1.0 - fc * coat) + env(r, 0.05) * fc * coat;
        vec3 h = normalize(normalize(KEY) + v);
        c += vec3(1.0) * pow(max(dot(n, h), 0.0), 220.0) * 2.2 * coat;
    }
    return c;
}

vec3 aces(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

void main() {
    vec3 n = normalize(v_norm_view);
    vec3 v = vec3(0.0, 0.0, 1.0);

    bool is_face = v_glaze > 0.75;
    vec3 col;
    if (is_face && u_face_mode == 2) {
        // Solid logo: the front is the logo artwork itself, under a clear coat
        vec2 uv = vec2(v_local_pos.x, -v_local_pos.y) / (2.0 * u_face_r) + 0.5;
        vec3 art = to_lin(texture(u_face, uv).rgb);
        col = art * (0.8 + 0.4 * max(dot(n, normalize(KEY)), 0.0));
        float fc = 0.04 + 0.96 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
        col += env(reflect(-v, n), 0.08) * fc * 0.7;
        vec3 h = normalize(normalize(KEY) + v);
        col += vec3(1.0) * pow(max(dot(n, h), 0.0), 220.0) * 1.2;
    } else if (is_face && u_face_mode == 1) {
        // Dark face with the official logo printed under a clear coat
        vec3 face = shade(n, v, to_lin(vec3(0.07, 0.075, 0.09)), 0.6, 0.38, 0.5);
        vec2 uv = vec2(v_local_pos.x, -v_local_pos.y) / (2.0 * u_face_r) + 0.5;
        vec4 logo = texture(u_face, uv);
        vec3 lit_logo = to_lin(logo.rgb) * (0.85 + 0.35 * max(dot(n, normalize(KEY)), 0.0));
        col = mix(face, lit_logo, logo.a);
        float fc = 0.04 + 0.96 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
        col += env(reflect(-v, n), 0.08) * fc * 0.6;
    } else if (v_glaze > 0.25) {
        vec3 base = to_lin(u_acc.rgb);
        col = shade(n, v, base, u_acc.a, u_acc_rce.x, u_acc_rce.y);
        col += base * u_acc_rce.z * (1.0 + 2.2 * u_hover);
    } else {
        col = shade(n, v, to_lin(u_body.rgb), u_body.a, u_body_rc.x, u_body_rc.y);
    }

    // Sky rim on hover / focus, flash when the panel is absorbed
    float rim = pow(1.0 - max(dot(n, v), 0.0), 3.0);
    col += to_lin(vec3(0.6118, 0.7647, 1.0)) * rim * (0.35 * u_hover + 0.6 * u_flash);

    col = aces(col * 1.05);
    col = pow(col, vec3(1.0 / 2.2));
    fragColor = vec4(col * u_opacity, u_opacity);
}
