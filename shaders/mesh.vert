#version 300 es
precision highp float;
precision highp int;

layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_norm;
layout(location = 2) in float a_glaze;

out vec3 v_norm_view;
out vec3 v_local_pos;
out float v_glaze;

uniform mat3 u_rot;
uniform vec2 u_center_px;  // screen center in physical pixels (top-left origin)
uniform float u_radius_px; // screen radius in physical pixels
uniform float u_center_y;  // local vertical midpoint of mesh
uniform vec2 u_resolution;

void main() {
    vec3 p = a_pos;
    p.y -= u_center_y;
    v_local_pos = p;
    v_glaze = a_glaze;

    vec3 pr = u_rot * p;
    vec3 nr = normalize(u_rot * a_norm);
    v_norm_view = nr;

    // 30 deg vertical FOV perspective centered on object
    // d = 1 / tan(15 deg) = 3.7320508
    float d = 3.7320508;
    float denom = max(d - pr.z, 0.25) * 0.26794919; // * tan(15 deg)
    vec2 proj = pr.xy / denom;

    // Convert Y-up local projection to top-left pixel space
    vec2 px = u_center_px + vec2(proj.x, -proj.y) * u_radius_px;
    vec2 ndc = vec2(
        (px.x / u_resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / u_resolution.y) * 2.0
    );
    // Preserve depth ordering inside mesh [-0.9, 0.9]
    float depth_z = clamp(-pr.z * 0.35, -0.9, 0.9);
    gl_Position = vec4(ndc, depth_z, 1.0);
}
