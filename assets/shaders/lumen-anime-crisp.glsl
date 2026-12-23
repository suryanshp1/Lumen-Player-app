// Lumen Player Anime Line-Art Enhancement Hook (lightweight unsharp + luma edge clarity for Apple Silicon)
//!HOOK LUMA
//!BIND HOOKED
//!DESC Lumen Player Anime Line Crisp

vec4 hook() {
    float c = HOOKED_tex(HOOKED_pos).r;
    vec2 p = HOOKED_pt;
    float n = HOOKED_tex(HOOKED_pos + vec2(0.0, -p.y)).r;
    float s = HOOKED_tex(HOOKED_pos + vec2(0.0,  p.y)).r;
    float e = HOOKED_tex(HOOKED_pos + vec2( p.x, 0.0)).r;
    float w = HOOKED_tex(HOOKED_pos + vec2(-p.x, 0.0)).r;
    float lap = 4.0 * c - (n + s + e + w);
    float out_luma = max(c + lap * 0.35, 0.0);
    return vec4(out_luma, 0.0, 0.0, 1.0);
}
