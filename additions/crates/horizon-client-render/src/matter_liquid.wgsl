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
    return (bitcast<u32>(blocks[i / 4u][i % 4u]) & 3u) != 0u;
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
// Build a camera basis from three points on one depth plane. All three
// samples use the same pixel for depth, varying only the unprojected ray.
struct Lens { front: vec3<f32>, right: vec3<f32>, up: vec3<f32> }
fn lens(input: PipelineInput) -> Lens {
    var q = input;
    q.screen = vec2(0.0);
    let center = pipeline_scene_position(q);
    q.screen = vec2(1.0,0.0);
    let right = pipeline_scene_position(q) - center;
    q.screen = vec2(0.0,1.0);
    let up = pipeline_scene_position(q) - center;
    let depth = max(length(center - frame.eye), 0.0001);
    return Lens((center - frame.eye) / depth, right * depth / max(dot(right,right),1e-8), up * depth / max(dot(up,up),1e-8));
}
// First visible world surface crossed by the secondary ray. A miss leaves
// the sky or the original refraction lookup in charge. No edge clamping.
fn scene_hit(input: PipelineInput, cam: Lens, p: vec3<f32>, ray: vec3<f32>, limit: f32) -> f32 {
    var q = input;
    var distance_on_ray = 0.085;
    var previous = 0.0;
    var end = 0.0;
    for (var i = 0; i < 13; i++) {
        if i >= 10 && end == 0.0 { break; }
        let v = p + ray * distance_on_ray - frame.eye;
        let depth = dot(cam.front, v);
        if depth < 0.05 { return 0.0; }
        q.screen = vec2(dot(cam.right,v),dot(cam.up,v)) / depth;
        if any(abs(q.screen) > vec2(0.988)) { break; }
        q.pixel = (vec2(0.5) + q.screen * vec2(0.5,-0.5)) * frame.viewport;
        let gap = length(v) - pipeline_scene_distance(q);
        if gap > 0.0 {
            if gap > 0.21 + (distance_on_ray - previous) * 1.3 && end == 0.0 { break; }
            end = distance_on_ray;
        } else {
            previous = distance_on_ray;
        }
        if end > 0.0 {
            if end - previous < 0.036 { break; }
            distance_on_ray = (previous + end) * 0.5;
        } else {
            if distance_on_ray >= limit { break; }
            distance_on_ray = min(limit, distance_on_ray * 1.54 + 0.058);
        }
    }
    return end;
}
fn mirrored(input: PipelineInput, start: vec3<f32>, way: vec3<f32>) -> vec3<f32> {
    if pipeline_scene_distance(input) < 1e5 && way.y < 0.86 {
        let t = scene_hit(input, lens(input), start, way, 9.0);
        if t > 0.0 { return pipeline_scene_toward(input, start, way, t); }
    }
    let low = 1.0 - smoothstep(-0.10, 0.06, way.y);
    if low <= 0.0 { return surroundings(way); }
    let world = pipeline_scene_toward(input, start, way, clamp(1.2 / max(-way.y, 0.15), 0.3, 6.0));
    return mix(surroundings(vec3(way.x, max(way.y, 0.0), way.z)), world, low);
}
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

// Per-tile overlap comes from the two density fields, even when the stream
// moves. No readback to the CPU and no steam when the fluids are separate.
fn contact_at(slot: u32) -> vec4<f32> {
    let sums = vec4<f32>(bitcast<vec4<u32>>(blocks[1u + slot]) >> vec4(2u));
    let center = info[0].xyz + (sums.xyz / max(sums.w, 1.0) + 0.5) * info[0].w;
    return vec4(center, smoothstep(1.0, 28.0, sums.w));
}

// Integrate extinction through a rising, expanding plume. End the integral
// at the first opaque surface. Density is advected in world space.
fn steam(eye: vec3<f32>, ray: vec3<f32>, stop: f32, bits: u32) -> vec4<f32> {
    var mask = bits;
    var fog = vec4(0.0);
    while mask != 0u {
        let index = countTrailingZeros(mask);
        mask &= mask - 1u;
        let src = contact_at(index);
        if src.w < 0.01 { continue; }
        let scale = 0.65 + 0.35 * src.w;
        let center = src.xyz + vec3(0.0, 1.25 * scale, 0.0);
        let span = vec3(1.20, 1.65, 1.20) * scale;
        let dir = ray / span;
        let o = (eye - center) / span;
        let mid = -dot(o, dir) / dot(dir, dir);
        let closest = o + dir * mid;
        let chord = 1.0 - dot(closest, closest);
        if chord <= 0.0 { continue; }
        let half_len = sqrt(chord / dot(dir, dir));
        let start = max(0.0, mid - half_len);
        let finish = min(stop, mid + half_len);
        if finish <= start { continue; }
        let stride = (finish - start) / 10.0;
        for (var i = 0; i < 10; i++) {
            let q = (eye + ray * (start + (f32(i)+0.5)*stride) - src.xyz) / scale;
            let h = q.y;
            let rise = frame.time * 1.34;
            let drift = vec2(sin(h * 3.2 - rise), cos(h * 2.7 - rise * 0.88)) * (0.045 + h * 0.052);
            let radial = length(q.xz - drift);
            let width = 0.56 + h * 0.19;
            if radial > width + 0.14 { continue; }
            let field_pos = vec3(q.x - drift.x, h - rise, q.z - drift.y);
            let billow = noise(field_pos * 2.15) * 0.72 + noise(field_pos * 5.1 + vec3(4.5, 0.4 * rise, 1.4)) * 0.28;
            let envelope = smoothstep(-0.24, 0.17, h) * (1.0 - smoothstep(0.48, 2.78, h));
            let density = (1.0 - smoothstep(0.18, 1.0, radial / width + (0.5 - billow) * 0.75))
                        * envelope * (0.25 + 1.55 * billow);
            let alpha = 1.0 - exp(-1.8 * density * stride * src.w);
            let glow = exp(-max(h, 0.0)*2.7) * (1.0 - smoothstep(0.2,0.86,radial));
            let scatter = mix(vec3(0.25,0.26,0.28),vec3(0.76,0.78,0.80),billow) + vec3(0.64,0.15,0.032)*glow;
            fog += vec4(scatter,1.0) * ((1.0-fog.w)*alpha);
        }
    }
    return fog;
}
fn mist(color: vec3<f32>, fog: vec4<f32>) -> vec4<f32> {
    return vec4(color * (1.0 - fog.w) + fog.rgb, 1.0);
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
    let t = clamp(0.32 + 0.14 * steep + 0.72 * fold + 0.22 * ridge + 0.45 * rim + 0.25 * (heat - 0.7) + 0.35 * fleck, 0.0, 1.0);
    let dark = vec3(0.30, 0.022, 0.004);
    let orange = vec3(1.35, 0.17, 0.004);
    let yellow = vec3(3.2, 1.45, 0.10);
    var glow = mix(mix(dark, orange, smoothstep(0.0, 0.5, t)), yellow, smoothstep(0.5, 1.0, t));
    // A little grain, and a thin skin that has begun to cool in soft patches.
    let slide = place + vec3(0.0, frame.time * 0.35, 0.0);
    let bumps = rough(slide, normalize(fine.xyz * 0.3 + broad.xyz * 0.7), vec3(9.0, 6.0, 9.0), 0.7);
    let shade = 0.80 + 0.20 * max(dot(bumps, SUN), 0.0);
    glow *= shade * (0.86 + 0.30 * grain(slide * vec3(22.0, 15.0, 22.0)));
    let skin = smoothstep(0.50, 0.72, grain(slide * vec3(3.2, 1.5, 3.2))) * (1.0 - smoothstep(0.45, 0.85, t));
    let cold = 1.0 - smoothstep(0.13, 0.65, heat);
    let crust = clamp(skin * (0.36 + 0.49 * cold) + cold * 0.32, 0.0, 0.92);
    glow = mix(glow, vec3(0.16, 0.039, 0.018) * shade, crust);
    let wet = pow(max(dot(reflect(ray, bumps), SUN), 0.0), 30.0) * 0.22;
    // Glassy basalt wherever hot lava meets the pool. A thin orange seam
    // separates the incandescent interior from newly quenched folds.
    let around = cell_at(p);
    let water = max(l.x, max(cell(around - vec3(0,1,0)).x,
        max(max(cell(around + vec3(1,0,0)).x, cell(around - vec3(1,0,0)).x),
            max(cell(around + vec3(0,0,1)).x, cell(around - vec3(0,0,1)).x))));
    let quench = max(smoothstep(0.025,0.28,water), 1.0 - smoothstep(0.035,0.18,heat));
    let basalt = vec3(0.012,0.011,0.018) * (0.63 + grain(place * 15.0)) + wet * 0.28;
    let edge = 4.0 * quench * (1.0 - quench);
    return mix(glow + wet, basalt, quench) + vec3(1.25,0.20,0.009) * edge;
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
    let contact_bits = (bitcast<u32>(blocks[0].x) >> 2u) & 511u;
    var fog = vec4(0.0);
    if contact_bits != 0u {
        let stop = min(select(far,hit,hit >= 0.0),select(far,drop.at,drop.kind != 0u));
        fog = steam(eye,ray,stop,contact_bits);
    }
    if drop.kind != 0u && (hit < 0.0 || drop.at < hit) {
        // A drop turns the view upside down and catches the sun.
        let back = pipeline_scene_toward(input, eye + ray * drop.at, refract(ray, drop.normal, 0.75), 2.0);
        let edge = 0.04 + 0.96 * pow(drop.off, 6.0);
        let sun = pow(max(dot(reflect(ray, drop.normal), SUN), 0.0), 60.0) * 3.0;
        return mist(mix(back * 0.92, surroundings(reflect(ray, drop.normal)), edge * 0.8) + sun, fog);
    }
    if hit < 0.0 {
        if wall >= leave {
            if fog.w < 0.002 { discard; }
            return mist(pipeline_scene_toward(input, eye, ray, far), fog);
        }
        // The ground: shade and coloured light under gel, bright lines under water, glow by lava.
        let ground = eye + ray * (wall - 0.02);
        let light = spill(ground);
        let sun = sunlight(ground);
        if fog.w < 0.002 && light < 0.004 && all(sun > vec3(0.985)) { discard; }
        let world = pipeline_scene_toward(input, ground, ray, 0.02);
        return mist(world * mix(vec3(1.0), sun, 0.62) * (1.0 - light * 0.6) + vec3(1.5, 0.26, 0.03) * light * 0.6, fog);
    }
    var lo = max(hit - pace, near);
    var hi = hit;
    for (var n = 0; n < 6; n++) {
        let m = (lo + hi) * 0.5;
        if fullness(eye + ray * m) > LEVEL { hi = m; } else { lo = m; }
    }
    let p = eye + ray * hi;
    let l = liquid(p);
    if l.y >= max(l.x, l.z) { return mist(lava(p, ray, l), fog); }

    // What the ray crosses before it leaves the liquid or meets the terrain.
    var depth = 0.0;
    var white = 0.0;
    let stride = pace * 1.5;
    for (var s = hi + stride * 0.5; s < min(far, hi + stride * 48.0); s += stride) {
        let q = liquid(eye + ray * s);
        depth += min(q.x + q.z, 1.0) * stride;
        white += min(q.w, 1.0) * stride * smoothstep(0.0, 0.35, q.x - max(q.y, q.z));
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
    var ring_foam = 0.0;
    var firelight = vec3(0.0);
    if !goo && contact_bits != 0u {
        var bits = contact_bits;
        while bits != 0u {
            let src = contact_at(countTrailingZeros(bits));
            bits &= bits - 1u;
            let delta = p.xz - src.xz;
            let radius = max(length(delta), 0.001);
            let strength = src.w * exp(-radius * 0.65) * (1.0-smoothstep(0.32,1.12,abs(p.y-src.y)));
            if strength < 0.01 { continue; }
            let phi = radius * 11.2 - frame.time * 10.5 + noise(place * 2.0) * 1.5;
            let curl = sin(phi) + 0.42 * sin(1.71 * phi + radius);
            let d = delta / radius;
            normal = normalize(normal + vec3(d.x,0.0,d.y) * (0.24 * curl * strength));
            let grains = noise(place * 76.0 + vec3(0.0,frame.time,0.0));
            ring_foam += (0.12 + 0.78 * smoothstep(0.56,1.0,cos(phi))) * strength * smoothstep(0.28,0.72,grains);
            let reflection = reflect(ray,normal);
            let center = src.xyz + vec3(0.0,1.25,0.0) - p;
            let align = max(0.0,dot(reflection,normalize(center + vec3(0.0,0.001,0.0))));
            firelight += vec3(1.3,0.18,0.008) * strength * (0.12 + 1.8 * pow(align, 17.0));
        }
    }
    let shine = reflect(ray, normal);
    let facing = clamp(dot(-ray, normal), 0.0, 1.0);
    if goo {
        // A wet coat over the gel: sharp sun, the sky and the world in it.
        let smooth_coat = rough(place, normalize(shape(p, 1.8).xyz + vec3(0.0, 1e-4, 0.0)), vec3(5.0), 0.16);
        let coat = mirrored(input, p, reflect(ray, smooth_coat));
        let gloss = clamp(schlick(dot(-ray, smooth_coat), 1.6) * 1.25, 0.0, 1.0);
        return mist(mix(gel(input, p, ray, rough(place, normal, vec3(3.0), 0.22), max(far - hi, 0.05)), coat, gloss), fog);
    }
    let fresnel = schlick(facing, WATER);
    let mirror = mirrored(input, p, shine);
    let glint = firelight;
    // Bent by the surface, the ray meets the bottom somewhere else.
    let inward = refract(ray, normal, 1.0 / WATER);
    var reach = clamp(select(depth, wall - hi, wall < leave), 0.05, 8.0);
    if wall < 1e5 && reach > 0.17 {
        let across = scene_hit(input,lens(input),p,inward,min(reach*1.75+0.4,9.0));
        if across > 0.0 { reach = across; }
    }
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
        let cover = (1.0 - smoothstep(0.76, 1.0, b.off)) * (0.24 + 0.63 * smoothstep(0.25, 0.8, b.off)) * exp(-under * 1.6);
        let dim = exp(-under * WATER_DARKENS);
        let lit = 0.52 + 0.28 * max(dot(b.normal, SUN), 0.0) + 0.58 * pow(max(dot(reflect(ray, b.normal), SUN), 0.0), 12.0);
        bubbles += clear * cover * dim * vec3(0.93, 0.96, 0.98) * lit;
        clear *= 1.0 - cover;
    }
    // Limit absorption to the optical path before the refracted hit.
    let path_length = min(depth / max(0.65,dot(inward,ray)),reach);
    let through = behind * exp(-path_length * WATER_DARKENS);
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
    foam = min(0.88, foam + ring_foam);
    return mist(mix(water, vec3(0.86, 0.90, 0.94) * (0.62 + 0.38 * max(dot(normal, SUN), 0.0)), foam), fog);
}
