#version 300 es
// Never runs: the update pass draws with RASTERIZER_DISCARD. A program still needs a fragment stage.
precision mediump float;
out vec4 fragColor;
void main() {
    fragColor = vec4(0.0);
}
