// Liquid glass: the passes of "liquid-dom" by Andras Prifer (MIT, see NOTICE.md), turned from
// WGSL into GLSL. One file, a pass at a time: FIELD, BLUR, HALVE or GLASS is defined above it.
precision highp float;
uniform vec2 size;   // pixels of the window
uniform float dpr;   // pixels in a point
uniform int pane_count;
uniform vec4 pane_at[64];
uniform vec3 pane_look[64];
uniform vec3 pane_tint[64];
uniform sampler2D sharp;
uniform sampler2D blurred;
uniform sampler2D field;
uniform vec2 blur_step;  // between taps, in this picture's uv
out vec4 color_out;

const float EPS = 0.0001;
// liquid-dom's own defaults.
const float BEZEL = 14.0, THICKNESS = 90.0, IOR = 1.5, REFLECTION = 18.0;
const float SPECULAR_SHARPNESS = 2.0, SPECULAR_OPACITY = 0.45, SPECULAR_FALLOFF = 1.0;
const float SHADOW_DOWN = 10.0, SHADOW_BLUR = 24.0, SHADOW = 0.55;

float sd_smooth_round_rect(vec2 p, vec2 half_size, float radius) {
    float limit = min(half_size.x, half_size.y), r = min(radius, limit);
    vec2 q = abs(p) - half_size + r;
    float smoothing = min(0.6, max(limit / max(radius, EPS) - 1.0, 0.0));
    float e = 2.0 + smoothing * (2.0 / 0.6);
    vec2 a = max(q, 0.0);
    return pow(pow(a.x, e) + pow(a.y, e), 1.0 / e) + min(max(q.x, q.y), 0.0) - r;
}
float pane_distance(int n, vec2 at) {
    vec4 b = pane_at[n];
    return sd_smooth_round_rect(at - b.xy - b.zw * 0.5, b.zw * 0.5, min(pane_look[n].x, min(b.z, b.w) * 0.5));
}
vec2 pane_gradient(int n, vec2 at) {
    vec2 e = vec2(1.0, 0.0);
    vec2 g = vec2(pane_distance(n, at + e.xy) - pane_distance(n, at - e.xy), pane_distance(n, at + e.yx) - pane_distance(n, at - e.yx));
    float m = length(g);
    return m < EPS ? vec2(0.0, -1.0) : g / m;
}
int nearest(vec2 at, out float d) {
    int which = -1;
    d = 1e5;
    for (int n = 0; n < pane_count; n++) {
        float x = pane_distance(n, at);
        if (x < d) { d = x; which = n; }
    }
    return which;
}
// A small button has no room for the full slope.
float bezel_of(int n) { return min(BEZEL * dpr, min(pane_at[n].z, pane_at[n].w) * 0.40); }
vec2 convex_squircle(float x) {
    float u = 1.0 - clamp(x, 0.0, 1.0), inside = max(1.0 - pow(u, 4.0), 0.0001);
    return vec2(sqrt(inside), 2.0 * pow(u, 3.0) / sqrt(inside));
}

void main() {
#ifdef HALVE
    vec2 uv = gl_FragCoord.xy / floor(size * 0.5), t = 1.0 / size;
    color_out = (texture(sharp, uv + t * vec2(-0.5, -0.5)) + texture(sharp, uv + t * vec2(0.5, -0.5))
               + texture(sharp, uv + t * vec2(-0.5, 0.5)) + texture(sharp, uv + t * vec2(0.5, 0.5))) * 0.25;
#endif
#ifdef BLUR
    vec2 uv = gl_FragCoord.xy / vec2(textureSize(sharp, 0));
    vec3 off = vec3(1.4584295, 3.4039848, 5.3518057), weight = vec3(0.23933733, 0.1394403, 0.052710965);
    vec4 c = texture(sharp, uv) * 0.13702282;
    for (int n = 0; n < 3; n++) c += (texture(sharp, uv + blur_step * off[n]) + texture(sharp, uv - blur_step * off[n])) * weight[n];
    color_out = c;
#endif
#ifdef FIELD
    vec2 at = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y);
    float d;
    int n = nearest(at, d);
    color_out = vec4(0.0);
    if (n < 0 || d > 2.0) return;
    float fill = 1.0 - smoothstep(0.0, 1.4, d), inward = max(-d, 0.0), bezel = bezel_of(n);
    float slope = inward > bezel ? 0.0 : min(convex_squircle(inward / bezel).y, tan(1.4835298));
    color_out = vec4(pane_gradient(n, at) * slope * fill, 0.0, fill);
#endif
#ifdef GLASS
    vec2 uv = gl_FragCoord.xy / size, at = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y);
    vec2 px = vec2(1.0, -1.0) / size;  // a step down the window is a step down in uv
    vec3 background = texture(sharp, uv).rgb;
    float d;
    int n = nearest(at, d);
    if (n < 0) { color_out = vec4(background, 1.0); return; }

    float under;
    int caster = nearest(at - vec2(0.0, SHADOW_DOWN * dpr), under);
    float shadow = (1.0 - smoothstep(-SHADOW_BLUR * dpr, SHADOW_BLUR * dpr, under)) * SHADOW * step(0.35, pane_look[caster].z);
    background *= 1.0 - shadow;
    if (d > 1.5) { color_out = vec4(background, 1.0); return; }

    float fill = 1.0 - smoothstep(0.0, 1.4, d), inward = max(-d, 0.0), bezel = bezel_of(n);
    float height = THICKNESS * dpr * clamp(min(pane_at[n].z, pane_at[n].w) / (52.0 * dpr), 0.4, 1.0)
                 + convex_squircle(inward / bezel).x * bezel;
    vec4 f = texture(field, uv);
    vec2 slope = f.a > EPS ? f.xy / f.a : vec2(0.0);
    vec3 normal = normalize(vec3(slope, 1.0));
    vec3 ray = refract(vec3(0.0, 0.0, -1.0), normal, 1.0 / IOR);
    vec2 moved = ray.xy / max(-ray.z, EPS) * height;
    vec2 seen = clamp(uv + moved * px, 0.001, 0.999);
    // Clear where it bends, frosted where words lie.
    vec3 refracted = mix(texture(blurred, seen).rgb, texture(sharp, seen).rgb, 0.60 * smoothstep(0.10, 0.90, length(slope)));
    refracted = mix(vec3(dot(refracted, vec3(0.2126, 0.7152, 0.0722))), refracted, 1.20) * 1.12;
    vec2 rim = pane_gradient(n, at);
    vec3 reflected = texture(blurred, clamp(uv + rim * REFLECTION * dpr * px, 0.001, 0.999)).rgb;
    vec3 glass = mix(refracted, pane_tint[n], clamp(pane_look[n].y, 0.0, 1.0));

    vec3 luma = vec3(0.2126, 0.7152, 0.0722);
    float blend = smoothstep(0.2, 0.85, dot(reflected, luma)) * (1.0 - smoothstep(0.35, 0.85, dot(refracted, luma)));
    vec3 edge_color = mix(refracted, reflected, blend);

    float width = max(dpr, 1.0), progress = clamp(inward / width, 0.0, 1.0);
    float band = (1.0 - smoothstep(0.0, 1.0, d)) * (1.0 - smoothstep(width, width + 1.0, inward));
    vec2 light = normalize(vec2(-0.6, -0.8));
    float strength = 1.0 - SPECULAR_FALLOFF * progress * progress * 0.5;
    float shine = (pow(max(dot(rim, light), 0.0), SPECULAR_SHARPNESS) + pow(max(dot(rim, -light), 0.0), SPECULAR_SHARPNESS)) * strength;
    shine = clamp(shine, 0.0, 1.0) * band;

    vec3 c = mix(background, glass, fill);
    c = mix(c, edge_color, shine) + shine * SPECULAR_OPACITY + band * 0.10;
    color_out = vec4(c, 1.0);
#endif
}
