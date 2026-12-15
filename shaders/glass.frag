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

// Liquid glass hero name (signed distance field texture, see tools/build_hero_sdf.py)
uniform sampler2D u_hero_tex;
uniform vec4 u_hero_rect;       // line box on screen, CSS px: x, y, w, h
uniform vec4 u_hero_map;        // texture uv of the line box: origin xy, size zw
uniform vec4 u_hero_ink;        // ink box in line box coordinates (0..1, y down): x0, y0, x1, y1
uniform vec4 u_hero_p;          // alpha (0 = skip), pour 0..1, time (s), motion 0/1
uniform vec4 u_hero_q;          // em in CSS px, spread in em, pointer xy in CSS px
uniform vec3 u_hero_rip[4];     // ripple sources: x, y (CSS px), start time (s)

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


// Depth inside the name in CSS px (positive inside, 0 on the glyph edge).
float hero_depth(vec2 p) {
    vec2 l = (p - u_hero_rect.xy) / u_hero_rect.zw;
    float v = texture(u_hero_tex, u_hero_map.xy + l * u_hero_map.zw).r;
    return (v - 0.50196) * 2.00787 * u_hero_q.y * u_hero_q.x;
}

// Circular dome: 0 on the edge, 1 once the bevel width is passed.
float hero_dome(float dd, float bevel) {
    float t = clamp(dd / bevel, 0.0, 1.0);
    return sqrt(1.0 - (1.0 - t) * (1.0 - t));
}

float hero_band(float y, float c, float w) {
    float x = (y - c) / w;
    return exp(-x * x);
}

// Procedural studio: soft horizontal light bands plus a warm key light, indexed by the reflected ray.
vec3 hero_env(vec3 r, vec3 key) {
    float y = r.y * 0.5 + 0.5;
    vec3 c = vec3(0.05, 0.07, 0.13);
    c += vec3(0.85, 0.92, 1.00) * hero_band(y, 0.20, 0.10) * 1.10;
    c += vec3(0.70, 0.82, 1.00) * hero_band(y, 0.42, 0.030) * 0.85;
    c += vec3(0.45, 0.50, 0.85) * hero_band(y, 0.62, 0.060) * 0.50;
    c += vec3(1.00, 0.62, 0.42) * hero_band(y, 0.90, 0.100) * 0.65;
    c *= (0.80 + 0.20 * sin(r.x * 3.0 + 1.3)) * 1.35;
    c += vec3(1.00, 0.80, 0.58) * pow(max(dot(normalize(r), key), 0.0), 18.0) * 1.7;
    return c;
}

vec3 shade_hero(vec2 css_p, vec2 uv, vec3 bg) {
    float alpha = u_hero_p.x;
    if (alpha <= 0.001) return bg;

    vec4 rc = u_hero_rect;
    float em = u_hero_q.x;
    vec2 q = (css_p - (rc.xy + 0.5 * rc.zw)) / (0.5 * rc.zw);
    vec2 lim = vec2(1.0) + vec2(0.16 * em) / (0.5 * rc.zw);
    if (any(greaterThan(abs(q), lim))) return bg;

    float pour = u_hero_p.y;
    float time = u_hero_p.z;
    float motion = u_hero_p.w;

    float dd = hero_depth(css_p);
    float aa = clamp(fwidth(dd), 0.35, 1.5);
    float cover = clamp(dd / aa + 0.5, 0.0, 1.0);

    // Pour: the fill line rises through the ink box with a wavy meniscus.
    vec2 loc = (css_p - rc.xy) / rc.zw;
    float fill_y = mix(u_hero_ink.w + 0.05, u_hero_ink.y - 0.12, pour);
    float wob = (sin(loc.x * 19.0 + time * 3.1) * 0.030 + sin(loc.x * 8.0 - time * 2.3) * 0.022) * (1.0 - pour);
    float line = loc.y - (fill_y + wob);
    cover *= smoothstep(-0.012, 0.012, line);
    if (cover <= 0.002) return bg;

    // Height field: dome over a 0.06 em bevel, normal from 4 taps (central differences).
    float bevel = 0.06 * em;
    float eps = max(0.02 * em, 0.6);
    float h0 = hero_dome(dd, bevel);
    float hx = hero_dome(hero_depth(css_p + vec2(eps, 0.0)), bevel) - hero_dome(hero_depth(css_p - vec2(eps, 0.0)), bevel);
    float hy = hero_dome(hero_depth(css_p + vec2(0.0, eps)), bevel) - hero_dome(hero_depth(css_p - vec2(0.0, eps)), bevel);
    vec2 g = vec2(hx, hy) * (bevel / (2.0 * eps));

    // Surface motion: slow travelling waves and damped ripple rings from the pointer.
    vec2 qe = (css_p - (rc.xy + 0.5 * rc.zw)) / em;
    vec2 k1 = vec2(2.3, 1.1);
    vec2 k2 = vec2(-1.4, 2.6);
    vec2 wg = (cos(dot(qe, k1) * 3.0 - time * 0.8) * k1 + cos(dot(qe, k2) * 3.0 + time * 0.6) * k2) * 0.034;
    for (int i = 0; i < 4; i++) {
        vec3 rp = u_hero_rip[i];
        float age = time - rp.z;
        if (age > 0.0 && age < 1.4) {
            vec2 dv = (css_p - rp.xy) / em;
            float r = length(dv);
            float front = age * 1.4;
            float env = exp(-pow((r - front) / 0.30, 2.0)) * exp(-age * 2.2) * (1.0 - age / 1.4);
            wg += dv / max(r, 1e-3) * cos((r - front) * 18.0) * 18.0 * 0.030 * env;
        }
    }
    g += wg * motion * (0.3 + 0.7 * h0);
    vec3 n3 = normalize(vec3(-g * 1.15, 1.0));

    // Refraction with chromatic dispersion.
    vec2 css_res = u_resolution / u_dpr;
    vec2 off = n3.xy * h0 * (0.55 * em);
    vec2 duv = vec2(off.x, -off.y) / css_res;
    vec3 refr = vec3(
        texture(u_scene, clamp(uv + duv * 0.90, 0.001, 0.999)).r,
        texture(u_scene, clamp(uv + duv, 0.001, 0.999)).g,
        texture(u_scene, clamp(uv + duv * 1.10, 0.001, 0.999)).b
    );
    // Slightly tinted body, deeper toward the thin edge.
    refr = refr * mix(vec3(0.70, 0.80, 0.95), vec3(1.0), h0) + vec3(0.035, 0.045, 0.075);

    // Light: drifts slowly and leans toward the pointer.
    float la = 2.3 + time * 0.12 * motion;
    vec2 ld = vec2(cos(la), sin(la) * 0.6 - 0.55);
    if (u_hero_q.z > -1000.0) {
        vec2 pv = (vec2(u_hero_q.z, u_hero_q.w) - (rc.xy + 0.5 * rc.zw)) / (3.0 * em);
        ld = mix(ld, pv, 0.55 * min(length(pv), 1.0));
    }
    ld = normalize(ld);
    vec3 L = normalize(vec3(ld, 0.65));

    vec3 refl = 2.0 * n3.z * n3 - vec3(0.0, 0.0, 1.0);
    vec3 env = hero_env(refl, L);
    float fres = 0.08 + 0.92 * pow(1.0 - n3.z, 3.0);
    vec3 col = refr * (1.0 - fres) + env * (fres + 0.62);
    // Iridescent glow inside the liquid, brighter where it is thick.
    vec3 irid = mix(vec3(0.35, 0.55, 1.0), vec3(0.95, 0.60, 0.85), 0.5 + 0.5 * sin(qe.x * 4.0 + qe.y * 2.0 + time * 0.3 * motion));
    col += irid * (0.10 + 0.24 * h0);

    // Thin bright rim along the edge and the specular highlight.
    float rw = 0.016 * em + 0.6;
    float rim = exp(-pow(dd / rw, 2.0));
    vec3 fringe = vec3(exp(-pow((dd - 0.9) / rw, 2.0)), rim, exp(-pow((dd + 0.9) / rw, 2.0)));
    vec2 nd = length(g) > 1e-4 ? normalize(-g) : vec2(0.0);
    col += (vec3(0.88, 0.94, 1.0) * 0.55 + fringe * 0.55) * rim * (0.55 + 0.45 * max(dot(nd, ld), 0.0)) * 1.5;
    vec3 hv = normalize(L + vec3(0.0, 0.0, 1.0));
    float nh = max(dot(n3, hv), 0.0);
    col += vec3(1.0, 0.94, 0.86) * (pow(nh, 90.0) * 1.3 + pow(nh, 14.0) * 0.12);

    // Meniscus glint while pouring.
    col += vec3(0.8, 0.9, 1.0) * exp(-pow(line / 0.018, 2.0)) * (1.0 - pour) * 0.8;

    return mix(bg, col, cover * alpha);
}

void main() {
    vec3 col = texture(u_scene, v_uv).rgb;
    vec2 px_phys = vec2(gl_FragCoord.x, u_resolution.y - gl_FragCoord.y);
    vec2 css_p = px_phys / u_dpr;

    col = shade_hero(css_p, v_uv, col);
    col = shade_glass(css_p, v_uv, col, u_rect, u_radius, u_drop, u_alpha);
    col = shade_glass(css_p, v_uv, col, u_sheet_rect, u_sheet_radius, u_sheet_drop, u_sheet_alpha);

    fragColor = vec4(col, 1.0);
}
