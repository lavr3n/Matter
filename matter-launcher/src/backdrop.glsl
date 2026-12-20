// The living background. Two passes, SCENE or LETTERS defined above: a small picture of a scene in
// three dimensions, then that picture written out in characters.
precision highp float;
uniform vec2 size;     // pixels of the window
uniform vec2 box;      // a character, in pixels
uniform float time;
uniform float mix_to;  // 0..1 while one scene gives way to the next
uniform int scene_from;
uniform int scene_to;
uniform uint glyphs[24];
uniform sampler2D sharp;
out vec4 color_out;

float hash(vec2 p) { vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }

#ifdef SCENE
uniform vec2 small;    // pixels of this picture
// Always 1. A browser on Windows turns this into DirectX's language, whose compiler would write
// every loop of a known length out in full, for a minute; it can't know this one.
uniform int one;
float noise(vec2 p) {
    vec2 b = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(b), hash(b + vec2(1, 0)), f.x), mix(hash(b + vec2(0, 1)), hash(b + vec2(1, 1)), f.x), f.y);
}
float fbm(vec2 p) {
    float s = 0.0, a = 0.5;
    for (int n = 0; n < 5 * one; n++) { s += a * noise(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p + 7.3; a *= 0.5; }
    return s;
}
float square(vec2 p) { return max(abs(p.x), abs(p.y)); }
// A far ridge built of blocks: its height over the horizon at `x`.
float ridge(float x, float block, float seed, float high) {
    float c = floor(x / block);
    return floor(high * (0.35 + 0.65 * noise(vec2(c * 0.13, seed))) * (0.7 + 0.5 * noise(vec2(c * 0.45, seed + 9.0))) / block) * block;
}

// ---- The sea at dusk, under Minecraft's square sun.
const vec3 SUN = vec3(0.56, 0.26, 1.0);
vec3 dusk(vec3 rd, bool whole) {
    float up = max(rd.y, 0.0);
    vec3 c = mix(vec3(0.98, 0.60, 0.40), vec3(0.22, 0.50, 0.68), smoothstep(0.0, 0.20, up));
    c = mix(c, vec3(0.03, 0.10, 0.27), smoothstep(0.12, 0.62, up));
    if (rd.z > 0.05) {
        vec2 s = rd.xy / rd.z - SUN.xy;
        c += vec3(1.0, 0.62, 0.34) * exp(-length(s) * 3.6) * 0.75;
        if (whole) {
            float x = rd.x / rd.z, y = rd.y / rd.z;
            float far = ridge(x, 0.016, 3.0, 0.16), near = ridge(x, 0.026, 21.0, 0.10) * smoothstep(0.25, -0.35, x);
            if (y < far) c = mix(vec3(0.30, 0.36, 0.50), vec3(0.72, 0.52, 0.48), smoothstep(far, 0.0, y));
            if (y < near) c = vec3(0.08, 0.17, 0.22) * (0.8 + 0.5 * hash(floor(vec2(x, y) / 0.026))) + vec3(0.16, 0.10, 0.04) * step(near - 0.026, y);
        }
    }
    if (whole && rd.y > 0.045) {
        // Flat square clouds drifting by.
        vec2 q = rd.xz / rd.y * 3.0 + vec2(time * 0.16, 0.0);
        float there = step(0.56, noise(floor(q) * 0.31) * 0.75 + 0.25 * noise(floor(q) * 0.9));
        c = mix(c, mix(vec3(1.0, 0.82, 0.72), vec3(0.70, 0.80, 0.92), smoothstep(0.1, 0.5, up)), there * 0.62 * smoothstep(0.045, 0.13, rd.y));
        vec2 st = floor(rd.xy * 170.0);
        c += (1.0 - there) * step(0.9975, hash(st)) * smoothstep(0.25, 0.6, up) * (0.6 + 0.4 * sin(time * 2.0 + st.x));
    }
    if (rd.z > 0.05) c = mix(c, vec3(1.0, 0.95, 0.80), 1.0 - smoothstep(0.066, 0.072, square(rd.xy / rd.z - SUN.xy)));
    return c;
}
float swell(vec2 p, int octaves) {
    float h = 0.0, a = 1.0, total = 0.0, f = 0.42, turn = 0.4, speed = 1.0;
    for (int n = 0; n < octaves * one; n++) {
        vec2 d = vec2(sin(turn), cos(turn));
        float x = dot(d, p) * f + time * speed, w = exp(sin(x) - 1.0);
        p -= d * w * cos(x) * a * 0.34;  // crests draw together
        h += w * a; total += a;
        a *= 0.79; f *= 1.21; speed *= 1.07; turn += 2.39996;
    }
    return h / total;
}
vec3 sea(vec2 q) {
    const float HIGH = 1.5;
    vec3 ro = vec3(time * 0.25, 2.7, time * 0.5), rd = normalize(vec3(q.x, q.y - 0.17, 1.45));
    if (rd.y > -0.004) return dusk(rd, true);
    float t = (ro.y - HIGH) / -rd.y, last = ro.y / -rd.y;
    for (int n = 0; n < 44 * one; n++) {
        vec3 p = ro + rd * t;
        float over = p.y - swell(p.xz, 9) * HIGH;
        if (over < 0.004 * t || t > last) break;
        t += over * 0.85 + 0.002 * t;
    }
    vec3 p = ro + rd * t;
    float e = 0.015 + 0.004 * t, h = swell(p.xz, 20) * HIGH;
    vec3 n = normalize(vec3(h - swell(p.xz + vec2(e, 0.0), 20) * HIGH, e, h - swell(p.xz + vec2(0.0, e), 20) * HIGH));
    n = normalize(mix(n, vec3(0, 1, 0), 0.75 * min(1.0, sqrt(t * 0.011))));
    float facing = max(dot(-rd, n), 0.0), mirror = 0.03 + 0.97 * pow(1.0 - facing, 5.0);
    vec3 r = reflect(rd, n); r.y = abs(r.y);
    vec3 body = mix(vec3(0.010, 0.15, 0.22), vec3(0.06, 0.56, 0.55), smoothstep(0.25, 0.95, h / HIGH));
    vec3 c = mix(body, dusk(r, false), mirror);
    float foam = smoothstep(0.62, 0.86, h / HIGH + 0.30 * (fbm(p.xz * 3.0) - 0.5)) * smoothstep(40.0, 6.0, t);
    c = mix(c, vec3(0.92, 0.97, 0.98), foam * 0.75);
    return mix(c, dusk(vec3(rd.x, 0.004, rd.z), false), 1.0 - exp(-t * 0.012));
}

// ---- A basalt cave with lava falling into a lake of it.
vec3 molten(float f) {
    vec3 c = mix(vec3(0.16, 0.02, 0.012), vec3(0.80, 0.13, 0.015), smoothstep(0.28, 0.46, f));
    c = mix(c, vec3(1.0, 0.46, 0.05), smoothstep(0.44, 0.60, f));
    return mix(c, vec3(1.0, 0.86, 0.36), smoothstep(0.60, 0.78, f));
}
const vec3 FALLS = vec3(-7.0, 2.0, 11.0), WIDE = vec3(1.5, 2.5, 2.0);
vec3 lit(vec2 p) {
    vec3 c = vec3(0.0);
    for (int n = 0; n < 3; n++) c += vec3(1.0, 0.34, 0.07) * 1.9 * exp(-max(abs(p.x - FALLS[n]) - WIDE[n], 0.0) * 0.62);
    return c + vec3(0.95, 0.26, 0.05) * exp(-max(p.y, 0.0) * 0.50) * 1.1;
}
vec3 basalt(vec2 p, float depth) {
    vec2 b = floor(p), dot16 = floor(p * 8.0), in_block = fract(p);
    float grain = 0.55 + 0.45 * hash(dot16 + 3.0) + 0.25 * (hash(vec2(dot16.x, b.y)) - 0.5);
    float seam = smoothstep(0.0, 0.07, min(min(in_block.x, in_block.y), min(1.0 - in_block.x, 1.0 - in_block.y)));
    float out_by = 0.65 + 0.5 * hash(b + 17.0);
    return vec3(0.125, 0.115, 0.135) * grain * mix(0.45, 1.0, seam) * out_by * depth;
}
vec3 cave(vec2 q) {
    vec3 ro = vec3(sin(time * 0.06) * 0.8, 3.0, 0.0), rd = normalize(vec3(q.x, q.y - 0.10, 1.25));
    const float WALL = 15.0;
    vec3 c;
    float t = WALL / rd.z;
    if (rd.y < 0.0 && ro.y / -rd.y < t) {
        t = ro.y / -rd.y;
        vec2 p = (ro + rd * t).xz, w = p * vec2(0.55, 0.75) + vec2(0.0, time * 0.10);
        float near = 0.0;
        for (int n = 0; n < 3; n++) near += exp(-length(vec2(max(abs(p.x - FALLS[n]) - WIDE[n], 0.0), WALL - p.y)) * 0.55);
        vec2 warp = vec2(fbm(w + time * 0.05), fbm(w + 5.2 - time * 0.04));
        float f = fbm(w * 1.3 + warp * 2.6);
        float fold = 1.0 - abs(2.0 * fbm(w * 2.3 + warp * 3.4) - 1.0);
        c = molten(f * 0.78 + fold * 0.16 + near * 0.26) * (0.75 + 0.35 * fold);
    } else {
        vec2 p = (ro + rd * t).xy;
        c = basalt(p, 1.0) * (0.35 + lit(p));
        for (int n = 0; n < 3; n++) {
            float x = p.x - FALLS[n] + 0.10 * sin(p.y * 1.3 + time * 0.8 + float(n));
            float edge = WIDE[n] - abs(x);
            if (edge > 0.0) {
                float strand = fbm(vec2(p.x * 2.4 + fbm(vec2(p.x, p.y * 0.4 + time * 0.5)), p.y * 0.30 + time * 0.75 + float(n) * 4.0));
                c = molten(strand * 0.72 + 0.24 - 0.20 * exp(-edge * 4.0)) * 1.05;
            }
        }
        c += vec3(1.0, 0.40, 0.10) * exp(-max(p.y, 0.0) * 1.6) * 0.35;
    }
    // Pillars before the falls, dark but for their lit edges.
    for (int n = 0; n < 2; n++) {
        float z = n == 0 ? 10.0 : 6.5, at = n == 0 ? -2.0 : 6.6, half_wide = n == 0 ? 1.0 : 1.0;
        vec3 p = ro + rd * (z / rd.z);
        float lean = floor(hash(vec2(floor(p.y), float(n))) * 1.4) * 0.5;
        float edge = half_wide + lean * 0.5 + max(0.0, floor(p.y - 6.0)) * 0.5 + max(0.0, 1.0 - floor(p.y)) * 0.5 - abs(p.x - at);
        if (edge > 0.0 && p.y > 0.0) {
            c = basalt(p.xy, 0.75) * (0.35 + 0.8 * vec3(1.0, 0.30, 0.06) * exp(-p.y * 0.5)) + vec3(0.95, 0.32, 0.06) * exp(-edge * 7.0) * 0.55;
        }
    }
    for (int n = 0; n < 3; n++) {
        float k = 7.0 + 5.0 * float(n);
        vec2 p = q * k + vec2(sin(time * 0.5 + q.y * 3.0 + float(n)) * 0.4, -time * (0.8 + 0.3 * float(n))), b = floor(p);
        vec2 o = fract(p) - 0.2 - 0.6 * vec2(hash(b), hash(b + 9.0));
        c += vec3(1.0, 0.55, 0.16) * step(0.80, hash(b + 31.0)) * smoothstep(0.10, 0.02, length(o)) * (0.6 + 0.4 * sin(time * 6.0 + b.x));
    }
    return c;
}

// ---- Slimes hopping about at night: clear jelly round a darker heart.
const int SLIMES = 5;
const vec4 WHERE[SLIMES] = vec4[](vec4(3.3, 8.4, 1.45, 0.0), vec4(-0.6, 10.8, 0.95, 0.37), vec4(6.9, 12.5, 1.2, 0.62), vec4(0.9, 6.6, 0.52, 0.80), vec4(-5.2, 12.0, 1.5, 0.15));
void slime_at(int n, out vec3 mid, out vec3 half_size) {
    vec4 s = WHERE[n];
    float turn = fract(time / (2.6 + 0.5 * float(n)) + s.w), fly = clamp(turn / 0.36, 0.0, 1.0), rest = max(turn - 0.36, 0.0) * 4.0;
    float up = 4.0 * fly * (1.0 - fly) * (0.7 + s.z * 0.5);
    float tall = 1.0 + 0.16 * sin(fly * 3.14159) - step(0.36, turn) * 0.30 * exp(-rest * 2.2) * cos(rest * 9.0);
    half_size = s.z * vec3(1.0 / sqrt(tall), tall, 1.0 / sqrt(tall));
    mid = vec3(s.x, half_size.y + up, s.y);
}
float jelly(vec3 p, vec3 b) { float r = 0.16 * b.x; vec3 q = abs(p) - b + r; return length(max(q, 0.0)) + min(max(q.x, max(q.y, q.z)), 0.0) - r; }
// In and out of a box; x > y means missed.
vec2 through(vec3 ro, vec3 rd, vec3 b) {
    vec3 k = 1.0 / rd, n = k * ro, s = abs(k) * b, a = -n - s, z = -n + s;
    return vec2(max(a.x, max(a.y, a.z)), min(z.x, min(z.y, z.z)));
}
vec3 night(vec3 ro, vec3 rd) {
    if (rd.y < 0.0) {
        float t = ro.y / -rd.y;
        vec3 p = ro + rd * t;
        vec2 texel = floor(p.xz * 8.0), b = floor(p.xz);
        vec3 c = vec3(0.13, 0.33, 0.12) * (0.55 + 0.5 * hash(texel) + 0.25 * hash(b)) * (0.8 + 0.3 * noise(p.xz * 0.5));
        c += vec3(0.5, 0.45, 0.1) * step(0.9985, hash(texel + 40.0));
        for (int n = 0; n < SLIMES * one; n++) {
            vec3 m, h; slime_at(n, m, h);
            float low = m.y - h.y, d = square((p.xz - m.xz) / (h.xz * (1.0 + low * 0.25)));
            c *= 1.0 - 0.60 / (1.0 + low) * smoothstep(1.35, 0.75, d);
            c += vec3(0.05, 0.22, 0.04) * exp(-max(d - 1.0, 0.0) * 2.5) / (1.0 + low * 2.0);
        }
        return mix(c, vec3(0.07, 0.20, 0.20), 1.0 - exp(-t * 0.030));
    }
    float x = rd.x / rd.z, y = rd.y / rd.z;
    vec3 c = mix(vec3(0.14, 0.36, 0.34), vec3(0.025, 0.07, 0.15), smoothstep(0.0, 0.5, y));
    vec2 moon = vec2(x, y) - vec2(0.60, 0.43);
    c += vec3(0.45, 0.75, 0.62) * exp(-length(moon) * 5.0) * 0.5;
    if (square(moon) < 0.052) c = vec3(0.90, 0.97, 0.90) * (0.86 + 0.14 * step(0.5, hash(floor(moon * 60.0))));
    vec2 st = floor(vec2(x, y) * 130.0);
    c += step(0.996, hash(st)) * smoothstep(0.08, 0.3, y) * (0.5 + 0.4 * sin(time * 1.7 + st.y));
    for (int n = 0; n < 3; n++) {
        // Trees of leaves in blocks, three rows deep.
        float block = 0.040 - 0.010 * float(2 - n), k = float(n), cell = block * 7.0, id = floor((x + k * 0.07) / cell);
        vec2 p = vec2(mod(x + k * 0.07, cell) - cell * 0.5, y);
        float trunk = block * (3.0 + floor(3.0 * hash(vec2(id, k)))), wide = block * (2.5 - step(trunk + block, y) - step(trunk + 2.0 * block, y));
        bool leaf = y > trunk - block && y < trunk + 3.0 * block && abs(p.x) < wide, bark = y < trunk && abs(p.x) < block * 0.5;
        vec3 paint = mix(vec3(0.06, 0.19, 0.17), vec3(0.025, 0.085, 0.05), k * 0.5);
        if (leaf) c = paint * (0.7 + 0.7 * hash(floor(vec2(x + k * 0.07, y) / block * 4.0))) + vec3(0.03, 0.07, 0.05) * step(trunk + 2.0 * block, y);
        if (bark && !leaf) c = paint * 0.6;
    }
    return c;
}
vec3 meadow(vec2 q) {
    vec3 ro = vec3(0.0, 2.6, 0.0), rd = normalize(vec3(q.x, q.y - 0.17, 1.35));
    vec3 c = night(ro, rd);
    // Far ones first, so a near one shows those behind it through itself.
    const int ORDER[SLIMES] = int[](2, 4, 1, 0, 3);
    for (int k = 0; k < SLIMES * one; k++) {
        vec3 m, h; slime_at(ORDER[k], m, h);
        vec3 o = ro - m;
        vec2 span = through(o, rd, h);
        if (span.x > span.y || span.y < 0.0) continue;
        float t = span.x, d = 1.0;
        for (int n = 0; n < 24 * one && t < span.y; n++) { d = jelly(o + rd * t, h); if (d < 0.004) break; t += d; }
        if (d > 0.02) continue;
        vec3 p = o + rd * t; vec2 e = vec2(0.01, 0.0);
        vec3 n = normalize(vec3(jelly(p + e.xyy, h) - d, jelly(p + e.yxy, h) - d, jelly(p + e.yyx, h) - d));
        vec3 in_dir = refract(rd, n, 0.75);
        vec2 inside = through(p, in_dir, h * 1.001);
        vec3 gel = mix(c, night(m + p + in_dir * 0.2, in_dir), 0.6);
        gel = mix(gel, vec3(0.20, 0.82, 0.24), 1.0 - exp(-max(inside.y, 0.0) * 0.62 / h.x));
        vec2 heart = through(p, in_dir, h * 0.58);
        if (heart.x < heart.y && heart.y > 0.0) {
            vec3 a = (p + in_dir * heart.x) / h;
            vec3 dark = vec3(0.05, 0.40, 0.10) * (0.8 + 0.35 * step(0.575, a.y));
            if (a.z < -0.57) {
                float eyes = min(square(vec2(abs(a.x) - 0.32, a.y - 0.20)) - 0.14, square(a.xy - vec2(0.10, -0.24)) - 0.08);
                if (eyes < 0.0) dark = vec3(0.004, 0.05, 0.015);
            }
            gel = mix(gel, dark, 0.80);
        }
        float rim = pow(1.0 - max(dot(-rd, n), 0.0), 3.0);
        vec3 moon = normalize(vec3(0.45, 0.75, -0.35));
        gel += vec3(0.50, 1.0, 0.58) * rim * 0.55 + vec3(0.9, 1.0, 0.9) * pow(max(dot(reflect(rd, n), moon), 0.0), 40.0) * 0.9;
        c = gel + vec3(0.10, 0.22, 0.10) * max(n.y, 0.0);
    }
    for (int n = 0; n < 2; n++) {
        vec2 p = q * (5.0 + 3.0 * float(n)) + vec2(sin(time * 0.3 + float(n)), time * 0.10), b = floor(p);
        vec2 o = fract(p) - 0.5 - 0.3 * vec2(sin(time * 0.9 + hash(b) * 40.0), cos(time * 0.7 + hash(b) * 60.0));
        c += vec3(0.75, 1.0, 0.35) * step(0.78, hash(b + 5.0)) * smoothstep(0.09, 0.01, length(o)) * (0.5 + 0.5 * sin(time * 2.0 + hash(b) * 30.0));
    }
    return c;
}
// ONLY names the one scene a program is for; without it a program holds all three.
#ifndef ONLY
vec3 scene(int which, vec2 q) { return which == 0 ? sea(q) : which == 1 ? cave(q) : meadow(q); }
#elif ONLY == 0
vec3 scene(int which, vec2 q) { return sea(q); }
#elif ONLY == 1
vec3 scene(int which, vec2 q) { return cave(q); }
#else
vec3 scene(int which, vec2 q) { return meadow(q); }
#endif
void main() {
    vec2 at = vec2(gl_FragCoord.x, small.y - gl_FragCoord.y) / small * size, q = (at * 2.0 - size) / size.y * vec2(1.0, -1.0);
    vec3 c;
    if (mix_to < 1.0) {
        // The next scene spreads as scattered characters, not as a fade.
        float turn = mix_to * 1.18 - hash(floor(at / box)) * 0.55 - 0.45 * at.x / size.x;
#ifdef ONLY
        // The scene it takes over from is in the picture already.
        if (turn <= 0.09) discard;
        c = scene(scene_to, q);
#else
        c = scene(turn > 0.09 ? scene_to : scene_from, q);
#endif
    } else c = scene(scene_to, q);
    vec2 v = at / size - 0.5;
    color_out = vec4(min(c, 1.0) * (1.0 - dot(v, v) * 0.45), 1.0);
}
#endif

#ifdef LETTERS
void main() {
    vec2 at = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y), index = floor(at / box);
    vec2 uv = at / size, quarter = box * 0.25 / size, middle = (index + 0.5) * box / size;
    uv.y = 1.0 - uv.y; middle.y = 1.0 - middle.y;
    vec3 under = texture(sharp, uv).rgb;
    vec3 s = (texture(sharp, middle + quarter).rgb + texture(sharp, middle - quarter).rgb
            + texture(sharp, middle + quarter * vec2(1, -1)).rgb + texture(sharp, middle + quarter * vec2(-1, 1)).rgb) * 0.25;
    float level = clamp(pow(dot(s, vec3(0.30, 0.55, 0.15)), 0.72) * 1.05, 0.0, 0.999);
    int glyph = int(level * 12.0);
    ivec2 dot_at = ivec2(floor(fract(at / box) * vec2(6.0, 10.0))) - ivec2(0, 1);
    float ink = 0.0;
    if (dot_at.x >= 0 && dot_at.x < 5 && dot_at.y >= 0 && dot_at.y < 7) {
        int bit = dot_at.x + dot_at.y * 5;
        ink = float((glyphs[glyph * 2 + (bit >= 32 ? 1 : 0)] >> uint(bit & 31)) & 1u);
    }
    // Keep the sky visible while shading the area behind the title and controls.
    float shade = 1.0 - 0.52 * (1.0 - smoothstep(0.36,0.88,uv.x)) * smoothstep(0.30,0.64,uv.y);
    color_out = vec4((under * 0.59 + s * ink * 0.36) * shade, 1.0);
}
#endif
