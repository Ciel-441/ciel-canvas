#version 300 es
precision highp float;
precision highp int;

in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_tex;
uniform vec2 u_texel_size;
uniform float u_offset;
uniform int u_mode; // 0 = downsample, 1 = upsample

void main() {
    vec2 halfpixel = u_texel_size * u_offset;
    if (u_mode == 0) {
        // Dual Kawase downsample (5 taps)
        vec4 sum = texture(u_tex, v_uv) * 4.0;
        sum += texture(u_tex, v_uv - halfpixel);
        sum += texture(u_tex, v_uv + halfpixel);
        sum += texture(u_tex, v_uv + vec2(halfpixel.x, -halfpixel.y));
        sum += texture(u_tex, v_uv - vec2(halfpixel.x, -halfpixel.y));
        fragColor = sum / 8.0;
    } else {
        // Dual Kawase upsample (8 taps)
        vec4 sum = texture(u_tex, v_uv + vec2(-halfpixel.x * 2.0, 0.0));
        sum += texture(u_tex, v_uv + vec2(-halfpixel.x, halfpixel.y)) * 2.0;
        sum += texture(u_tex, v_uv + vec2(0.0, halfpixel.y * 2.0));
        sum += texture(u_tex, v_uv + vec2(halfpixel.x, halfpixel.y)) * 2.0;
        sum += texture(u_tex, v_uv + vec2(halfpixel.x * 2.0, 0.0));
        sum += texture(u_tex, v_uv + vec2(halfpixel.x, -halfpixel.y)) * 2.0;
        sum += texture(u_tex, v_uv + vec2(0.0, -halfpixel.y * 2.0));
        sum += texture(u_tex, v_uv + vec2(-halfpixel.x, -halfpixel.y)) * 2.0;
        fragColor = sum / 12.0;
    }
}
