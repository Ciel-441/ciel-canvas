#version 300 es
precision highp float;

in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_scene;      // sharp S
uniform sampler2D u_scene_blur; // frosted S_blur
uniform vec2 u_resolution;      // physical pixels
uniform float u_dpr;

// Main liquid glass panel + 3 droplets (in CSS pixels, top-left origin)
uniform vec4 u_rect;            // x, y, w, h
uniform float u_radius;         // 20 px
uniform vec3 u_drop[3];         // x, y, radius
uniform float u_alpha;          // 0..1

// Optional secondary glass sheet (keyboard help / full-size screenshot)
uniform vec4 u_sheet_rect;      // x, y, w, h
uniform float u_sheet_radius;   // 20 px
uniform vec3 u_sheet_drop[3];
uniform float u_sheet_alpha;

float sd_round_rect(vec2 p, vec2 center, vec2 half_ext, float r) {
    vec2 q = abs(p - center) - half_ext + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float smin(float a, float b, float k) {
    if (k <= 0.001) return min(a, b);
    float h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

float eval_glass_sdf(vec2 p, vec4 rect, float rad, vec3 drops[3]) {
    float k = 28.0; // smooth join k = 28 px (Section 11.1)
    float d = 1e6;
    if (rect.z > 0.5 && rect.w > 0.5) {
        vec2 half_e = rect.zw * 0.5;
        vec2 c = rect.xy + half_e;
        float r_eff = min(rad, min(half_e.x, half_e.y));
        d = sd_round_rect(p, c, half_e, r_eff);
    }
    for (int i = 0; i < 3; i++) {
        if (drops[i].z > 0.1) {
            float dc = length(p - drops[i].xy) - drops[i].z;
            d = (d > 1e5) ? dc : smin(d, dc, k);
        }
    }
    return d;
}

vec3 shade_glass(vec2 css_p, vec2 uv, vec3 bg, vec4 rect, float rad, vec3 drops[3], float alpha) {
    if (alpha <= 0.001) return bg;

    float d = eval_glass_sdf(css_p, rect, rad, drops);

    // Shadow outside shape (d > 0), offset 10 px down (Section 11.2)
    float d_shad = eval_glass_sdf(css_p - vec2(0.0, 10.0), rect, rad, drops);
    if (d_shad > -4.0) {
        float shad_a = 0.32 * (1.0 - smoothstep(0.0, 28.0, max(d_shad - 6.0, 0.0))) * alpha;
        bg *= (1.0 - shad_a);
    }

    float aa = max(fwidth(d), 0.75);
    float inside = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d);
    if (inside <= 0.001) return bg;

    // Gradient of SDF for bevel normal
    vec2 eps = vec2(1.0, 0.0);
    vec2 grad = vec2(
        eval_glass_sdf(css_p + eps.xy, rect, rad, drops) - eval_glass_sdf(css_p - eps.xy, rect, rad, drops),
        eval_glass_sdf(css_p + eps.yx, rect, rad, drops) - eval_glass_sdf(css_p - eps.yx, rect, rad, drops)
    );
    float glen = length(grad);
    vec2 n = (glen > 1e-4) ? (grad / glen) : vec2(0.0);

    // Bevel: 16 px edge band (Section 11.2)
    float t = clamp(1.0 + d / 16.0, 0.0, 1.0);
    float profile = t * t;

    // Refraction: offset = n * profile * 22 px (in CSS px -> UV)
    vec2 css_res = u_resolution / u_dpr;
    vec2 off_uv = (n * profile * 22.0) / css_res;
    // Flip Y for WebGL texture UV
    vec2 uv_off = vec2(off_uv.x, -off_uv.y);

    vec3 blurred = texture(u_scene_blur, clamp(uv + uv_off, 0.001, 0.999)).rgb;
    vec3 sharp = texture(u_scene, clamp(uv + uv_off * 0.6, 0.001, 0.999)).rgb;
    vec3 refr = mix(sharp, blurred, 0.85);

    // Tint: mix toward paper by 5%, then toward ink-0 by 34%,
    // and deepen bright porcelain background so paper-2 text stays >= 4.5:1 everywhere.
    vec3 paper_col = vec3(0.9333, 0.9412, 0.9608);
    vec3 ink0_col = vec3(0.0431, 0.0510, 0.0784);
    refr = mix(refr, paper_col, 0.05);
    refr = mix(refr, ink0_col, 0.34);
    float luma = dot(refr, vec3(0.2126, 0.7152, 0.0722));
    if (luma > 0.032) {
        float extra = clamp((luma - 0.032) / 0.12, 0.0, 0.94);
        refr = mix(refr, ink0_col, extra);
    }

    // Specular rim from top-left (-0.55, -0.83)
    vec2 light_dir = normalize(vec2(-0.55, -0.83));
    float rim = pow(max(dot(n, -light_dir), 0.0), 3.0) * profile;
    refr += paper_col * rim * 0.10;

    // Inner hairline: 1 px at d in [-1.5, -0.5], paper at 8%
    float hairline = (1.0 - smoothstep(0.0, 0.75, abs(d + 1.0))) * 0.08;
    refr = mix(refr, paper_col, hairline);

    return mix(bg, refr, inside * alpha);
}

void main() {
    vec3 col = texture(u_scene, v_uv).rgb;
    vec2 px_phys = vec2(gl_FragCoord.x, u_resolution.y - gl_FragCoord.y);
    vec2 css_p = px_phys / u_dpr;

    col = shade_glass(css_p, v_uv, col, u_rect, u_radius, u_drop, u_alpha);
    col = shade_glass(css_p, v_uv, col, u_sheet_rect, u_sheet_radius, u_sheet_drop, u_sheet_alpha);

    fragColor = vec4(col, 1.0);
}
