#version 300 es
precision highp float;

layout(location = 0) in vec2 a_pos; // local [-1, 1] quad inside frame opening
layout(location = 1) in vec2 a_uv;

out vec2 v_uv;

uniform mat3 u_rot;
uniform vec2 u_center_px;
uniform float u_radius_px;
uniform vec4 u_opening;    // cx, cy, hw, hh in centered mesh space
uniform float u_open_z;    // z plane of frame moulding
uniform vec2 u_resolution;
uniform vec2 u_drift_uv;

void main() {
    v_uv = a_uv + u_drift_uv;
    float tilt = -0.13962634; // -8 deg frame tilt
    float lx = u_opening.x + a_pos.x * u_opening.z;
    float ly = u_opening.y + a_pos.y * u_opening.w;
    // Account for -8 deg slight Z recess across top/bottom edges, sitting cleanly in front of easel struts
    float lz = u_open_z - a_pos.y * u_opening.w * sin(tilt) + 0.015;
    vec3 p = vec3(lx, ly, lz);

    vec3 pr = u_rot * p;
    float d = 3.7320508;
    float denom = max(d - pr.z, 0.25) * 0.26794919;
    vec2 proj = pr.xy / denom;
    vec2 px = u_center_px + vec2(proj.x, -proj.y) * u_radius_px;
    vec2 ndc = vec2(
        (px.x / u_resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / u_resolution.y) * 2.0
    );
    float depth_z = clamp(-pr.z * 0.35, -0.9, 0.9);
    gl_Position = vec4(ndc, depth_z, 1.0);
}
