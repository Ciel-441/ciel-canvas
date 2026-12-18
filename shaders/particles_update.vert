#version 300 es
// Particle simulation step, run with RASTERIZER_DISCARD and captured by transform feedback.
// State lives in anchor space: unit radius around the anchor, x right, y up, z toward the viewer.
precision highp float;
precision highp int;

layout(location = 0) in vec4 a_pos; // xyz, seed
layout(location = 1) in vec4 a_vel; // xyz, unused

out vec4 v_pos;
out vec4 v_vel;

uniform highp sampler2D u_shape;      // current target shape, RGBA32F 128 x 128
uniform highp sampler2D u_shape_prev; // shape before the last anchor change
uniform mat3 u_rot;                   // current shape rotation
uniform mat3 u_rot_prev;
uniform vec3 u_prev_map;              // previous shape: scale, offset x, offset y into this anchor space
uniform vec3 u_remap;                 // one-shot remap of the state after an anchor change (scale, x, y)
uniform float u_morph_t;              // seconds since the anchor changed
uniform float u_dt;
uniform float u_time;
uniform float u_noise;                // curl noise strength (0 with reduced motion)
uniform float u_snap;                 // 1: sit on the target (reduced motion)
uniform vec3 u_pointer;               // pointer xy in anchor space, z = 1 when active

float hash11(uint n) {
    n = (n << 13u) ^ n;
    n = n * (n * n * 15731u + 789221u) + 1376312589u;
    return float(n & 0x7fffffffu) / float(0x7fffffff);
}

vec3 fetch_shape(highp sampler2D s, int idx) {
    return texelFetch(s, ivec2(idx & 127, (idx >> 7) & 127), 0).xyz;
}

// Analytic curl of a sum of sine potentials: divergence free and cheap.
vec3 curl(vec3 p, float t) {
    vec3 c = vec3(
        -1.3 * cos(1.3 * p.z + 0.8 * t),
        -1.5 * cos(1.5 * p.x + 1.1 * t),
        -1.7 * cos(1.7 * p.y + t)
    );
    // Second octave: curl of (sin y sin z, sin z sin x, sin x sin y), which mixes the axes.
    float k = 2.3;
    vec3 sn = sin(p * k + vec3(1.3, 0.4, 2.1) * t);
    vec3 cs = k * cos(p * k + vec3(1.3, 0.4, 2.1) * t);
    c += 0.45 * vec3(sn.x * (cs.y - cs.z), sn.y * (cs.z - cs.x), sn.z * (cs.x - cs.y));
    return c;
}

void main() {
    uint id = uint(gl_VertexID);
    float h = hash11(id * 3u + 7u);
    int idx = int((id + uint(h * 16384.0)) % 16384u);

    vec3 p = a_pos.xyz * u_remap.x + vec3(u_remap.yz, 0.0);
    vec3 v = a_vel.xyz * u_remap.x;

    vec3 target;
    if (u_morph_t < h * 0.7) {
        target = (u_rot_prev * fetch_shape(u_shape_prev, idx)) * u_prev_map.x + vec3(u_prev_map.yz, 0.0);
    } else {
        target = u_rot * fetch_shape(u_shape, idx);
    }

    if (u_snap > 0.5) {
        v_pos = vec4(target, a_pos.w);
        v_vel = vec4(0.0);
        return;
    }

    float dt = min(u_dt, 1.0 / 30.0);
    vec3 acc = (target - p) * (5.0 + 3.0 * h) - v * 2.6;
    acc += curl(p * 1.6 + h, u_time * 0.12) * u_noise;

    if (u_pointer.z > 0.5) {
        vec2 d = p.xy - u_pointer.xy;
        float r = length(d);
        if (r < 0.25 && r > 1e-4) {
            acc.xy += (d / r) * (1.0 - r / 0.25) * 34.0;
            acc.z += (1.0 - r / 0.25) * 6.0 * (h - 0.5);
        }
    }

    v += acc * dt;
    float sp = length(v);
    if (sp > 3.0) v *= 3.0 / sp;
    p += v * dt;

    v_pos = vec4(p, a_pos.w);
    v_vel = vec4(v, 0.0);
}
