// Draws the simulated water, lava and slime by marching each pixel's ray through their density.
// field: one u32 per cell, as bytes, 127.5 a full cell: water, lava, slime, foam (heat in lava).
// blocks: one u32 per 4 x 4 x 4 cells, 0 where nothing is.
// beads: one u32 per cell, one of its bubbles or drops: chance, radius, place in the cell, kind.
// info[0]: the box's corner relative to the camera, and the cell size in blocks.
// info[1]: cells per axis. info[2]: the corner in the world, mod 1024.

// How full a cell is at the surface.
const LEVEL = 0.28;
const SUN = vec3<f32>(0.4402, 0.7826, 0.4402);

fn cell(c: vec3<i32>) -> vec4<f32> {
    let n = vec3<i32>(info[1].xyz);
    if any(c < vec3(0)) || any(c >= n) { return vec4(0.0); }
    let i = u32(c.x + n.x * (c.y + n.y * c.z));
    return 2.0 * unpack4x8unorm(bitcast<u32>(field[i / 4u][i % 4u]));
}
// Where the ray meets the round bubble or drop of cell `c`: the distance, how far from its middle
// (0 to 1) and its kind; kind 0 for a miss.
struct Round { at: f32, off: f32, kind: u32, normal: vec3<f32> }
fn bead(c: vec3<i32>, eye: vec3<f32>, ray: vec3<f32>) -> Round {
    let n = vec3<i32>(info[1].xyz);
    if any(c < vec3(0)) || any(c >= n) { return Round(0.0, 0.0, 0u, vec3(0.0)); }
    let i = u32(c.x + n.x * (c.y + n.y * c.z));
    let b = bitcast<u32>(beads[i / 4u][i % 4u]);
    if b == 0u { return Round(0.0, 0.0, 0u, vec3(0.0)); }
    let place = vec3<f32>(vec3(b >> 14u, b >> 8u, b >> 2u) & vec3(63u)) / 63.0;
    let radius = f32(b >> 20u & 63u) / 126.0 * info[0].w;
    let to = info[0].xyz + (vec3<f32>(c) + place) * info[0].w - eye;
    let along = dot(to, ray);
    let off = dot(to, to) - along * along;
    if off >= radius * radius { return Round(0.0, 0.0, 0u, vec3(0.0)); }
    let at = along - sqrt(radius * radius - off);
    return Round(at, sqrt(max(off, 0.0)) / radius, b & 3u, (ray * at - to) / radius);
}
fn cell_at(p: vec3<f32>) -> vec3<i32> { return vec3<i32>(floor((p - info[0].xyz) / info[0].w)); }

fn in_use(c: vec3<i32>) -> bool {
    let n = vec3<i32>(info[1].xyz);
    if any(c < vec3(0)) || any(c >= n) { return false; }
    let d = (n + 3) / 4;
    let b = c / 4;
    let i = u32(b.x + d.x * (b.y + d.y * b.z));
    return bitcast<u32>(blocks[i / 4u][i % 4u]) != 0u;
}
// How far the ray at `p` runs before it leaves the block it is in.
fn rest_of_block(p: vec3<f32>, inv: vec3<f32>) -> f32 {
    let size = info[0].w * 4.0;
    let q = (p - info[0].xyz) / size;
    let to = select(floor(q), floor(q) + 1.0, inv > vec3(0.0));
    let t = (to - q) * size * inv;
    return max(min(t.x, min(t.y, t.z)), 0.0);
}
fn liquid(p: vec3<f32>) -> vec4<f32> {
    // A block in use has one cell of nothing round what it shows, so the nearest cell decides.
    if !in_use(cell_at(p)) { return vec4(0.0); }
    let g = (p - info[0].xyz) / info[0].w - 0.5;
    let b = vec3<i32>(floor(g));
    let f = fract(g);
    var sum = vec4(0.0);
    for (var k = 0; k < 8; k++) {
        let o = vec3(k & 1, (k >> 1) & 1, (k >> 2) & 1);
        let w = mix(1.0 - f, f, vec3<f32>(o));
        sum += cell(b + o) * (w.x * w.y * w.z);
    }
    return sum;
}
fn fullness(p: vec3<f32>) -> f32 {
    let l = liquid(p);
    return l.x + l.y + l.z;
}
// The way out of the liquid, and how far the surface bulges here: above 0 on ridges, below in folds.
fn shape(p: vec3<f32>, reach: f32) -> vec4<f32> {
    let e = vec2(info[0].w * reach, 0.0);
    let a = vec3(fullness(p + e.xyy), fullness(p + e.yxy), fullness(p + e.yyx));
    let b = vec3(fullness(p - e.xyy), fullness(p - e.yxy), fullness(p - e.yyx));
    let out = b - a;
    let bulge = 6.0 * fullness(p) - dot(a + b, vec3(1.0));
    return vec4(out / max(length(out), 1e-5), bulge);
}
fn hash(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yxz + 33.33);
    return fract((r.x + r.y) * r.z);
}
fn noise(p: vec3<f32>) -> f32 {
    let b = floor(p);
    let f = fract(p) * fract(p) * (3.0 - 2.0 * fract(p));
    var sum = 0.0;
    for (var k = 0; k < 8; k++) {
        let o = vec3<f32>(vec3(k & 1, (k >> 1) & 1, (k >> 2) & 1));
        let w = mix(1.0 - f, f, o);
        sum += hash(b + o) * (w.x * w.y * w.z);
    }
    return sum;
}

// The sky and its sun; low ways see the world itself.
fn surroundings(way: vec3<f32>) -> vec3<f32> {
    let up = clamp(way.y, 0.0, 1.0);
    let sky = mix(vec3(0.62, 0.72, 0.84), vec3(0.13, 0.30, 0.70), sqrt(up));
    let cloud = smoothstep(0.52, 0.70, noise(way * vec3(3.0, 6.0, 3.0))) * smoothstep(0.0, 0.25, way.y);
    let near_sun = max(dot(way, SUN), 0.0);
    let sun = pow(near_sun, 1800.0) * 60.0 + pow(near_sun, 160.0) * 2.2 + pow(near_sun, 12.0) * 0.25;
    return mix(sky, vec3(1.35), cloud * 0.8) + sun;
}
// What a mirror at `from` shows: the sky, or the world where the ray goes down into it.
fn mirrored(input: PipelineInput, start: vec3<f32>, way: vec3<f32>) -> vec3<f32> {
    let low = smoothstep(0.06, -0.10, way.y);
    if low <= 0.0 { return surroundings(way); }
    let world = pipeline_scene_toward(input, start, way, clamp(1.2 / max(-way.y, 0.15), 0.3, 6.0));
    return mix(surroundings(vec3(way.x, max(way.y, 0.0), way.z)), world, low);
}
// Schlick's reflectance of a surface between air and a refractive index.
fn schlick(cosine: f32, index: f32) -> f32 {
    let f = pow((index - 1.0) / (index + 1.0), 2.0);
    return f + (1.0 - f) * pow(1.0 - clamp(cosine, 0.0, 1.0), 5.0);
}
const GEL = 1.42;
const WATER = 1.333;
const GEL_DARKENS = vec3<f32>(1.9, 0.26, 2.3);
const WATER_DARKENS = vec3<f32>(0.95, 0.24, 0.17);

// The sun's light that reaches `at` through the liquid above it: gel colours it, the surface of
// water gathers and spreads it as a lens does.
fn sunlight(at: vec3<f32>) -> vec3<f32> {
    let pace = info[0].w * 1.3;
    var gel = 0.0;
    var wet = 0.0;
    var top = -1.0;
    for (var n = 1; n <= 34; n++) {
        let q = liquid(at + SUN * pace * f32(n));
        gel += min(q.z, 1.0) * pace;
        wet += min(q.x, 1.0) * pace;
        if q.x > LEVEL { top = f32(n) * pace; }
    }
    var light = exp(-gel * GEL_DARKENS * 0.75) * exp(-wet * WATER_DARKENS * 0.6);
    if gel > 0.01 { light *= 0.80; }
    if top > 0.0 {
        let place = at + SUN * top - info[0].xyz + info[2].xyz;
        let lens = shape(at + SUN * top, 1.6).w;
        let wave = 1.0 - abs(2.0 * noise(place * 3.2 + vec3(frame.time * 0.5, 0.0, frame.time * 0.35)) - 1.0);
        light *= 0.72 + clamp(lens * 1.1, -0.3, 1.4) + 1.1 * pow(wave, 7.0);
    }
    return light;
}

// A ray traced through the gel: bent going in, thrown back inside where it meets the surface too
// flat, bent going out. Gives the light that comes back along it.
fn gel(input: PipelineInput, p: vec3<f32>, ray: vec3<f32>, normal: vec3<f32>, room: f32) -> vec3<f32> {
    let pace = info[0].w * 0.55;
    var way = refract(ray, normal, 1.0 / GEL);
    var at = p - normal * info[0].w * 0.5;
    var left = vec3(1.0);
    var light = vec3(0.0);
    var gone = 0.0;
    var turns = 0;
    for (var n = 0; n < 72; n++) {
        at += way * pace;
        gone += pace;
        let g = liquid(at);
        if g.z < LEVEL {
            let wall = -shape(at, 1.4).xyz; // into the gel
            let out = refract(way, wall, GEL);
            if dot(out, out) > 0.0 || turns >= 2 {
                let leaving = select(way, out, dot(out, out) > 0.0);
                return light + left * pipeline_scene_toward(input, at, leaving, max(room - gone, 0.15));
            }
            way = reflect(way, wall);
            at += wall * pace * 1.5;
            turns += 1;
            continue;
        }
        if gone > room { break; } // the ground it stands on
        // The core: darker and denser, with light of its own side.
        let core = smoothstep(0.42, 0.58, g.w / max(g.z, 1e-3)) * step(0.3, g.z);
        let dark = mix(GEL_DARKENS, vec3(16.0, 9.0, 17.0), core);
        // Cloudy swirls set in the jelly, and small bubbles that never got out.
        let set_at = at - info[0].xyz + info[2].xyz;
        let swirl = noise(set_at * 4.5 + noise(set_at * 2.1) * 2.0);
        let q = set_at * 7.0;
        let b = floor(q);
        let size = 0.05 + 0.17 * hash(b + 3.0);
        let middle = 0.25 + 0.5 * vec3(hash(b), hash(b + 13.0), hash(b + 29.0));
        let bubble = smoothstep(size, size * 0.6, distance(q - b, middle)) * step(0.72, hash(b + 41.0)) * (1.0 - core);
        light += left * bubble * vec3(0.30, 0.62, 0.26) * 0.55;
        left *= 1.0 - bubble * 0.45;
        let step_left = exp(-dark * pace * (0.60 + 0.85 * swirl));
        // Sun scattered inside reaches here through what is above.
        let over = liquid(at + SUN * 0.16).z + liquid(at + SUN * 0.34).z + liquid(at + SUN * 0.55).z;
        let sun = exp(-over * 0.17 * GEL_DARKENS);
        let glow = mix(vec3(0.16, 0.95, 0.10), vec3(0.020, 0.155, 0.016), core) * (0.30 + 1.05 * sun);
        light += left * (1.0 - step_left) * glow * vec3(0.55, 0.95, 0.55);
        left *= step_left;
        if max(left.x, max(left.y, left.z)) < 0.02 { return light; }
    }
    return light + left * pipeline_scene_toward(input, at, way, 0.05) * sunlight(at);
}

fn grain(p: vec3<f32>) -> f32 {
    return noise(p) * 0.55 + noise(p * 2.13 + 7.0) * 0.28 + noise(p * 4.41 + 19.0) * 0.17;
}
// `normal` roughened by the relief `grain` has at this scale.
fn rough(p: vec3<f32>, normal: vec3<f32>, scale: vec3<f32>, much: f32) -> vec3<f32> {
    let q = p * scale;
    let o = grain(q);
    let slope = vec3(grain(q + vec3(0.22, 0.0, 0.0)), grain(q + vec3(0.0, 0.22, 0.0)), grain(q + vec3(0.0, 0.0, 0.22))) - o;
    return normalize(normal - (slope - normal * dot(slope, normal)) * much);
}

fn lava(p: vec3<f32>, ray: vec3<f32>, l: vec4<f32>) -> vec3<f32> {
    let fine = shape(p, 1.0);
    let broad = shape(p, 2.5);
    let facing = clamp(dot(-ray, broad.xyz), 0.0, 1.0);
    let heat = clamp(l.w / max(l.y, 1e-3), 0.0, 1.0);
    // Thin edges and ridges glow yellow, folds sink to a dark red.
    let rim = pow(1.0 - facing, 2.2);
    let ridge = clamp(broad.w * 0.55 + fine.w * 0.25, -1.0, 1.0);
    let fleck = smoothstep(0.80, 0.90, noise((p - info[0].xyz + info[2].xyz) * vec3(9.0, 3.5, 9.0) + vec3(0.0, frame.time * 1.5, 0.0)));
    // Folds run down the flow and slide with it.
    let place = p - info[0].xyz + info[2].xyz;
    let wave = noise(place * vec3(3.2, 0.45, 3.2) + vec3(0.0, frame.time * 0.5, 0.0));
    let thread = noise(place * vec3(8.0, 0.9, 8.0) + vec3(5.0, frame.time * 0.9, 0.0));
    let steep = 1.0 - abs(broad.y) * 0.7;
    let fold = ((wave - 0.5) * 1.5 + (thread - 0.5) * 0.7) * steep;
    let t = clamp(0.27 + fold + 0.30 * ridge + 0.50 * rim + 0.25 * (heat - 0.7) + 0.35 * fleck, 0.0, 1.0);
    let dark = vec3(0.30, 0.022, 0.004);
    let orange = vec3(1.45, 0.20, 0.012);
    let yellow = vec3(3.2, 1.45, 0.10);
    var glow = mix(mix(dark, orange, smoothstep(0.0, 0.5, t)), yellow, smoothstep(0.5, 1.0, t));
    // A little grain, and a thin skin that has begun to cool in soft patches.
    let slide = place + vec3(0.0, frame.time * 0.35, 0.0);
    let bumps = rough(slide, normalize(fine.xyz * 0.3 + broad.xyz * 0.7), vec3(9.0, 6.0, 9.0), 0.7);
    let shade = 0.80 + 0.20 * max(dot(bumps, SUN), 0.0);
    glow *= shade * (0.86 + 0.30 * grain(slide * vec3(22.0, 15.0, 22.0)));
    let skin = smoothstep(0.50, 0.72, grain(slide * vec3(3.2, 1.5, 3.2))) * (1.0 - smoothstep(0.45, 0.85, t));
    glow = mix(glow, vec3(0.20, 0.026, 0.008) * shade, skin * 0.55);
    let wet = pow(max(dot(reflect(ray, bumps), SUN), 0.0), 30.0) * 0.22;
    return glow + wet;
}

// Light the lava throws on the opaque world round it.
fn spill(at: vec3<f32>) -> f32 {
    var sum = 0.0;
    for (var k = 0; k < 14; k++) {
        let y = 1.0 - (f32(k) + 0.5) / 7.0;
        let turn = f32(k) * 2.39996;
        let way = vec3(cos(turn) * sqrt(1.0 - y * y), y, sin(turn) * sqrt(1.0 - y * y));
        for (var d = 0.35; d < 2.0; d *= 1.9) {
            sum += min(liquid(at + way * d).y, 1.0) / (1.0 + 5.0 * d * d);
        }
    }
    return 1.0 - exp(-sum * 0.45);
}

fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    let eye = frame.eye;
    let ray = normalize(input.position - eye);
    let low = info[0].xyz;
    let high = low + info[1].xyz * info[0].w;
    let inv = 1.0 / select(ray, vec3(1e-6), abs(ray) < vec3(1e-6));
    let a = (low - eye) * inv;
    let b = (high - eye) * inv;
    let wall = pipeline_scene_distance(input);
    let near = max(max(min(a.x, b.x), min(a.y, b.y)), max(min(a.z, b.z), 0.0));
    let leave = min(min(max(a.x, b.x), max(a.y, b.y)), max(a.z, b.z));
    let far = min(leave, wall);
    if near >= far { discard; }

    let pace = info[0].w * 0.8;
    var t = near + pace * fract(52.9829189 * fract(dot(input.pixel, vec2(0.06711056, 0.00583715))));
    var hit = -1.0;
    var drop = Round(0.0, 0.0, 0u, vec3(0.0));
    for (var n = 0; n < 300 && t < far; n++) {
        if !in_use(cell_at(eye + ray * t)) {
            t += rest_of_block(eye + ray * t, inv) + info[0].w * 0.02;
            continue;
        }
        let full = fullness(eye + ray * t);
        if full > LEVEL { hit = t; break; }
        if drop.kind == 0u {
            let b = bead(cell_at(eye + ray * t), eye, ray);
            if b.kind == 1u && b.at > 0.0 && b.at < far { drop = b; }
        }
        t += pace;
    }
    if drop.kind != 0u && (hit < 0.0 || drop.at < hit) {
        // A drop turns the view upside down and catches the sun.
        let back = pipeline_scene_toward(input, eye + ray * drop.at, refract(ray, drop.normal, 0.75), 2.0);
        let edge = 0.04 + 0.96 * pow(drop.off, 6.0);
        let sun = pow(max(dot(reflect(ray, drop.normal), SUN), 0.0), 60.0) * 3.0;
        return vec4(mix(back * 0.92, surroundings(reflect(ray, drop.normal)), edge * 0.8) + sun, 1.0);
    }
    if hit < 0.0 {
        if wall >= leave { discard; }
        // The ground: shade and coloured light under gel, bright lines under water, glow by lava.
        let ground = eye + ray * (wall - 0.02);
        let light = spill(ground);
        let sun = sunlight(ground);
        if light < 0.004 && all(sun > vec3(0.985)) { discard; }
        let world = pipeline_scene_toward(input, ground, ray, 0.02);
        return vec4(world * mix(vec3(1.0), sun, 0.62) * (1.0 - light * 0.6) + vec3(1.5, 0.26, 0.03) * light * 0.6, 1.0);
    }
    var lo = max(hit - pace, near);
    var hi = hit;
    for (var n = 0; n < 6; n++) {
        let m = (lo + hi) * 0.5;
        if fullness(eye + ray * m) > LEVEL { hi = m; } else { lo = m; }
    }
    let p = eye + ray * hi;
    let l = liquid(p);
    if l.y >= max(l.x, l.z) { return vec4(lava(p, ray, l), 1.0); }

    // What the ray crosses before it leaves the liquid or meets the terrain.
    var depth = 0.0;
    var white = 0.0;
    let stride = pace * 1.5;
    for (var s = hi + stride * 0.5; s < min(far, hi + stride * 48.0); s += stride) {
        let q = liquid(eye + ray * s);
        depth += min(q.x + q.z, 1.0) * stride;
        white += min(q.w, 1.0) * stride;
    }
    let goo = l.z > l.x;
    let place = p - low + info[2].xyz;
    var normal = normalize(shape(p, 1.0).xyz * 0.45 + shape(p, 2.2).xyz * 0.55 + vec3(0.0, 1e-4, 0.0));
    if !goo {
        // Ripples finer than the grid, livelier where the water is churned.
        let q = place * 9.0 + vec3(frame.time * 0.7, frame.time * 0.4, -frame.time * 0.5);
        let r = vec3(noise(q), noise(q + 17.0), noise(q + 41.0)) - 0.5;
        normal = rough(place + vec3(frame.time * 0.22, 0.0, frame.time * 0.15), normal, vec3(2.6), 0.55);
        normal = normalize(normal + r * (0.10 + 0.16 * min(l.w, 1.0)));
    }
    let shine = reflect(ray, normal);
    let facing = clamp(dot(-ray, normal), 0.0, 1.0);
    if goo {
        // A wet coat over the gel: sharp sun, the sky and the world in it.
        let smooth_coat = rough(place, normalize(shape(p, 1.8).xyz + vec3(0.0, 1e-4, 0.0)), vec3(5.0), 0.16);
        let coat = mirrored(input, p, reflect(ray, smooth_coat));
        let gloss = clamp(schlick(dot(-ray, smooth_coat), 1.6) * 1.25, 0.0, 1.0);
        return vec4(mix(gel(input, p, ray, rough(place, normal, vec3(3.0), 0.22), max(far - hi, 0.05)), coat, gloss), 1.0);
    }
    let fresnel = schlick(facing, WATER);
    let mirror = mirrored(input, p, shine);
    let glint = 0.0;
    // Bent by the surface, the ray meets the bottom somewhere else.
    let inward = refract(ray, normal, 1.0 / WATER);
    let reach = clamp(select(depth, wall - hi, wall < leave), 0.05, 8.0);
    let floor_at = p + inward * reach;
    let behind = pipeline_scene_toward(input, p, inward, reach) * mix(vec3(1.0), sunlight(floor_at), 0.75);
    // Bubbles in the water, nearest first: small white balls, lit from above.
    var bubbles = vec3(0.0);
    var clear = 1.0;
    var last = vec3(-1);
    for (var n = 0; n < 48 && clear > 0.1; n++) {
        let q = hi - info[0].w + f32(n) * info[0].w * 0.6;
        if q > far { break; }
        let c = cell_at(eye + ray * q);
        if all(c == last) { continue; }
        last = c;
        let b = bead(c, eye, ray);
        if b.kind < 2u || b.at < hi - info[0].w || b.at > far { continue; }
        // Fainter with depth, until the cloud has them.
        let under = max(b.at - hi, 0.0);
        let cover = smoothstep(1.0, 0.70, b.off) * 0.85 * exp(-under * 1.6);
        let dim = exp(-under * WATER_DARKENS);
        let lit = 0.58 + 0.30 * max(dot(b.normal, SUN), 0.0) + 0.12 * b.normal.y;
        bubbles += clear * cover * dim * vec3(0.93, 0.96, 0.98) * lit;
        clear *= 1.0 - cover;
    }
    let through = behind * exp(-depth * WATER_DARKENS);
    // Bubbles too fine to see scatter light back: a pale cloud where the water is beaten.
    let cloud = 1.0 - exp(-white * 0.28);
    let haze = vec3(0.008, 0.050, 0.062) * (1.0 - exp(-depth * 0.9));
    // Foam: a soft scatter of fine bubbles, thick only where the water is beaten.
    let air = clamp(1.0 - exp(-max(min(l.w, 2.0) - 0.12, 0.0) * 0.50), 0.0, 1.0);
    var foam = 0.0;
    if air > 0.02 {
        let drift = vec3(frame.time * 0.12, 0.0, frame.time * 0.08);
        let patches = air * (0.35 + 1.0 * noise(place * 2.4 + drift));
        let speck = noise(place * 34.0 + drift) * 0.55 + noise(place * 71.0 - drift) * 0.45;
        foam = smoothstep(0.92 - patches, 1.45 - patches, speck + 0.18) * 0.82;
    }
    let water = mix(mix(through + haze, vec3(0.34, 0.50, 0.54), cloud * 0.45) * clear + bubbles, mirror, clamp(0.03 + fresnel * 1.25, 0.0, 1.0)) + glint;
    return vec4(mix(water, vec3(0.86, 0.90, 0.94) * (0.62 + 0.38 * max(dot(normal, SUN), 0.0)), foam), 1.0);
}
