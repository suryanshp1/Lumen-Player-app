// Lumen Player Soft Film Grain / Debanding Companion Hook
//!HOOK MAIN
//!BIND HOOKED
//!DESC Lumen Player Subtle Film Grain

float lumen_hash(vec2 p) {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453123);
}

vec4 hook() {
    vec4 color = HOOKED_tex(HOOKED_pos);
    float t = float(frame % 256);
    float grain = (lumen_hash(HOOKED_pos * HOOKED_size + vec2(t * 17.3, t * 31.7)) - 0.5) * 0.012;
    return vec4(max(color.rgb + vec3(grain), vec3(0.0)), color.a);
}
