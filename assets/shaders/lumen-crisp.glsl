// Lumen Player Cinema Subtle Deband & Micro-Contrast Hook (GLSL for mpv gpu-next / libplacebo)
//!HOOK MAIN
//!BIND HOOKED
//!DESC Lumen Player Reference Micro-Contrast

vec4 hook() {
    vec4 center = HOOKED_tex(HOOKED_pos);
    vec2 px = HOOKED_pt;
    vec4 blur = (
        HOOKED_tex(HOOKED_pos + vec2( px.x,  0.0)) +
        HOOKED_tex(HOOKED_pos + vec2(-px.x,  0.0)) +
        HOOKED_tex(HOOKED_pos + vec2( 0.0,  px.y)) +
        HOOKED_tex(HOOKED_pos + vec2( 0.0, -px.y))
    ) * 0.25;
    vec3 sharpened = center.rgb + (center.rgb - blur.rgb) * 0.22;
    return vec4(max(sharpened, vec3(0.0)), center.a);
}
