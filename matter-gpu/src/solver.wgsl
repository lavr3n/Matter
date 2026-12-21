// MLS-MPM for water, lava and slime in one grid. Lengths are cells, times seconds, every
// particle has mass 1. Node n sits at the centre of cell n.
struct Params {
    dims: vec3<u32>,
    count: u32,
    shift: vec3<i32>,
    dt: f32,
    gravity: f32,
    rest: f32,
    // Seconds since the last picture, and a new number for each.
    frame: f32,
    seed: u32,
    // 1 when liquid leaves the box at its edges instead of meeting a wall there.
    open: u32,
    // Seconds simulated so far.
    time: f32,
}
struct Particle {
    pos: vec3<f32>,
    kind: u32, // 0 unused, 1 water, 2 lava, 3 slime
    vel: vec3<f32>,
    foam: f32,
    c: mat3x3<f32>,
    // Elastic stretch of slime (symmetric): the diagonal, then xy, yz, zx.
    stretch: vec3<f32>,
    heat: f32,
    shear: vec3<f32>,
    density: f32,
    // Where a slime block was put: it gives way and comes back there, as a block stays a block.
    home: vec3<f32>,
    spare: f32,
}
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> grid: array<atomic<i32>>;
// The same grid once it only needs reading: plain loads are cached, atomic ones aren't.
@group(0) @binding(6) var<storage, read> settled: array<vec4<i32>>;
@group(0) @binding(3) var<storage, read> walls: array<u32>;
@group(0) @binding(4) var<storage, read_write> picture: array<atomic<u32>>;
@group(0) @binding(7) var<storage, read_write> packed: array<u32>;

// Air mixed into the water: 1 spray, 2 foam, 3 bubble, 0 unused.
struct Air { pos: vec3<f32>, kind: u32, vel: vec3<f32>, life: f32 }
struct Airs { next: atomic<u32>, pad_a: u32, pad_b: u32, pad_c: u32, all: array<Air> }
@group(0) @binding(8) var<storage, read_write> airs: Airs;
// One bubble or drop of each cell, for the renderer.
@group(0) @binding(9) var<storage, read_write> beads: array<atomic<u32>>;

// Mobs and players: boxes the liquid flows round, with the velocity they carry it at.
struct Body { low: vec4<f32>, high: vec4<f32>, vel: vec4<f32> }
struct Bodies { count: vec4<u32>, all: array<Body, 32> }
@group(0) @binding(5) var<uniform> bodies: Bodies;

// The nearest way out of a body, and how deep `p` is in it (below 0 outside).
fn way_out(p: vec3<f32>, b: Body) -> vec4<f32> {
    let below = p - b.low.xyz;
    let above = b.high.xyz - p;
    var out = vec4(0.0, 0.0, 0.0, 1e9);
    for (var a = 0; a < 3; a++) {
        if below[a] < out.w { out = vec4(0.0, 0.0, 0.0, below[a]); out[a] = -1.0; }
        if above[a] < out.w { out = vec4(0.0, 0.0, 0.0, above[a]); out[a] = 1.0; }
    }
    return out;
}

// How the materials behave; viscosity in cells²/s.
// Stiffer water keeps its volume: at 260 a four-block depth packs by 4%, waves keep their period.
const SOUND = 260.0;
// How far each resists being pulled apart, as a share of its density: falling lava necks
// instead of breaking into slices, slime hangs on.
const WATER_GRIP = 0.0;
const LAVA_GRIP = 0.12;
const SLIME_GRIP = 0.35;
const WATER_VISCOSITY = 0.3;
// Wind over open water, cells/s²: it keeps waves alive as wind does outdoors.
const WIND = 22.0;
const LAVA_HOT = 80.0;
const LAVA_COLD = 110.0;
const SLIME_STIFF = 4000.0;
const SLIME_THICK = 6.0;
// How fast a wall stops the slime on it, per second.
// How strongly slime is drawn back to its place, 1/s², and how fast its wobble dies, 1/s.
const SLIME_HOME = 420.0;
const SLIME_CALM = 3.0;
// Water this far below full is in drops, drawn one by one and small instead of as a blob.
const DROPS = 0.30;
const SLIME_HOLD = 400.0;

// The box in blocks of 4 x 4 x 4 cells. Only blocks near liquid or air are worked on: first their
// state (1 marked, 2 in use), then the list of those in use, which is the size of the dispatch.
struct Blocks { count: atomic<u32>, y: u32, z: u32, pad: u32, all: array<atomic<u32>> }
@group(0) @binding(10) var<storage, read_write> blocks: Blocks;
fn block_dims() -> vec3<u32> { return (params.dims + 3u) / 4u; }
fn block_total() -> u32 { let d = block_dims(); return d.x * d.y * d.z; }
fn block_of(pos: vec3<f32>) -> u32 {
    let d = block_dims();
    let b = min(vec3<u32>(max(pos, vec3(0.0))) / 4u, d - 1u);
    return b.x + d.x * (b.y + d.y * b.z);
}
// Cell `local` of the `n`th block in use.
fn listed(n: u32, local: vec3<u32>) -> vec3<u32> {
    let d = block_dims();
    let b = atomicLoad(&blocks.all[block_total() + n]);
    return vec3(b % d.x, b / d.x % d.y, b / (d.x * d.y)) * 4u + local;
}

const FIXED = 65536.0;
const WATER = 1u;
const LAVA = 2u;
const SLIME = 3u;

fn at(c: vec3<i32>) -> u32 {
    return u32(c.x) + params.dims.x * (u32(c.y) + params.dims.y * u32(c.z));
}
fn solid(c: vec3<i32>) -> bool {
    if any(c < vec3(1)) || any(c >= vec3<i32>(params.dims) - 1) { return params.open == 0u; }
    let i = at(c);
    return (walls[i / 32u] >> (i % 32u) & 1u) == 1u;
}
// Too near an open edge to be followed any further.
fn gone(pos: vec3<f32>) -> bool {
    return params.open == 1u && (any(pos < vec3(2.0)) || any(pos >= vec3<f32>(params.dims) - 2.0));
}
struct Kernel { base: vec3<i32>, w: array<vec3<f32>, 3> }
fn kernel(pos: vec3<f32>) -> Kernel {
    let cell = floor(pos);
    let d = pos - cell - 0.5;
    return Kernel(vec3<i32>(cell) - 1, array(0.5 * (0.5 - d) * (0.5 - d), 0.75 - d * d, 0.5 * (0.5 + d) * (0.5 + d)));
}
fn offset(k: i32) -> vec3<i32> { return vec3(k % 3, k / 3 % 3, k / 9); }
fn weight(k: ptr<function, Kernel>, o: vec3<i32>) -> f32 { return (*k).w[o.x].x * (*k).w[o.y].y * (*k).w[o.z].z; }

@compute @workgroup_size(4, 4, 4)
fn clear(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_id) local: vec3<u32>) {
    let here_cell = listed(group.x, local);
    if any(here_cell >= params.dims) { return; }
    let cell = at(vec3<i32>(here_cell));
    for (var a = 0u; a < 4u; a++) { atomicStore(&grid[cell * 4u + a], 0); }
}

// One pass over the grid: the density comes from the last step, carried on by the flow.
@compute @workgroup_size(64)
fn scatter(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.count { return; }
    let p = particles[id.x];
    if p.kind == 0u { return; }
    let squeeze = p.density / params.rest - 1.0;
    let grip = -select(select(WATER_GRIP, LAVA_GRIP, p.kind == LAVA), SLIME_GRIP, p.kind == SLIME);
    let pressure = SOUND * SOUND * max(squeeze, grip) / max(p.density / params.rest, 0.3);
    var stress = mat3x3(vec3(-pressure, 0.0, 0.0), vec3(0.0, -pressure, 0.0), vec3(0.0, 0.0, -pressure));
    let rate = p.c + transpose(p.c);
    if p.kind == LAVA {
        stress += rate * mix(LAVA_COLD, LAVA_HOT, p.heat);
    } else if p.kind == SLIME {
        let mean = (p.stretch.x + p.stretch.y + p.stretch.z) / 3.0;
        let d = p.stretch - mean;
        let s = p.shear;
        stress += SLIME_STIFF * mat3x3(vec3(d.x, s.x, s.z), vec3(s.x, d.y, s.y), vec3(s.z, s.y, d.z)) + rate * SLIME_THICK;
    } else {
        stress += rate * WATER_VISCOSITY;
    }
    let spread = p.c + stress * (-4.0 * params.dt);
    var k = kernel(p.pos);
    for (var n = 0; n < 27; n++) {
        let o = offset(n);
        let node = k.base + o;
        let v = vec4<i32>(round(vec4(p.vel + spread * (vec3<f32>(node) + 0.5 - p.pos), 1.0) * (weight(&k, o) * FIXED)));
        let i = at(node) * 4u;
        atomicAdd(&grid[i], v.x);
        atomicAdd(&grid[i + 1u], v.y);
        atomicAdd(&grid[i + 2u], v.z);
        atomicAdd(&grid[i + 3u], v.w);
    }
}

@compute @workgroup_size(4, 4, 4)
fn move_grid(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_id) local: vec3<u32>) {
    let here_cell = listed(group.x, local);
    if any(here_cell >= params.dims) { return; }
    let cell = at(vec3<i32>(here_cell));
    let i = cell * 4u;
    let mass = f32(atomicLoad(&grid[i + 3u])) / FIXED;
    if mass <= 0.0 { return; }
    var v = vec3(f32(atomicLoad(&grid[i])), f32(atomicLoad(&grid[i + 1u])), f32(atomicLoad(&grid[i + 2u]))) / (FIXED * max(mass, 1e-4));
    v.y += params.gravity * params.dt;
    let c = vec3<i32>(here_cell);
    if solid(c) {
        // Nothing goes deeper into a wall; sliding along it and leaving it are free.
        for (var a = 0; a < 3; a++) {
            var e = vec3(0);
            e[a] = 1;
            if !solid(c - e) { v[a] = min(v[a], 0.0); }
            if !solid(c + e) { v[a] = max(v[a], 0.0); }
        }
    } else {
        // Stopping only inside the wall feeds energy into liquid at rest on it.
        for (var a = 0; a < 3; a++) {
            var e = vec3(0);
            e[a] = 1;
            if solid(c - e) { v[a] = max(v[a], 0.0); }
            if solid(c + e) { v[a] = min(v[a], 0.0); }
        }
    }
    for (var n = 0u; n < bodies.count.x; n++) {
        let out = way_out(vec3<f32>(c) + 0.5, bodies.all[n]);
        if out.w > 0.0 {
            v -= out.xyz * min(dot(v - bodies.all[n].vel.xyz, out.xyz), 0.0);
        }
    }
    let fastest = 0.45 / params.dt;
    v *= min(1.0, fastest / max(length(v), 1e-6));
    // The grid holds velocity from here on.
    for (var a = 0u; a < 3u; a++) { atomicStore(&grid[i + a], i32(round(v[a] * FIXED))); }
}

// Gusts press on the surface in three trains of waves, each running at the speed deep water gives
// its length: w² = g k.
fn wind(p: vec3<f32>) -> vec3<f32> {
    var push = vec3(0.0);
    for (var n = 0; n < 3; n++) {
        let k = array(0.22, 0.37, 0.61)[n];
        let turn = array(0.4, 1.5, -0.7)[n];
        let way = vec3(cos(turn), 0.0, sin(turn));
        let at = k * dot(way, p) - sqrt(-params.gravity * k) * params.time;
        push += vec3(way.x * cos(at) * 0.35, sin(at), way.z * cos(at) * 0.35) * array(1.0, 0.6, 0.35)[n];
    }
    return push * WIND * (0.65 + 0.35 * sin(params.time * 0.37));
}

@compute @workgroup_size(64)
fn move_particles(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.count { return; }
    var p = particles[id.x];
    if p.kind == 0u { return; }
    var k = kernel(p.pos);
    var v = vec3(0.0);
    var c = mat3x3<f32>();
    var open = 0.0;
    var mass = 0.0;
    for (var n = 0; n < 27; n++) {
        let o = offset(n);
        let node = k.base + o;
        let w = weight(&k, o);
        let here = vec4<f32>(settled[at(node)]) / FIXED;
        var g = here.xyz;
        // Slime sticks to what it touches and lava half does; water slides off.
        if p.kind != WATER && solid(node) { g *= select(0.5, 0.0, p.kind == SLIME); }
        let away = vec3<f32>(node) + 0.5 - p.pos;
        mass += w * here.w;
        v += w * g;
        c += mat3x3(g * away.x, g * away.y, g * away.z) * (4.0 * w);
        if !solid(node) { open += w; }
    }
    let dt = params.dt;
    let drag = select(select(0.3, 12.0, p.kind == LAVA), SLIME_HOLD, p.kind == SLIME);
    v *= exp(-drag * (1.0 - open) * dt);
    if p.kind == SLIME { v = (v + (p.home - p.pos) * SLIME_HOME * dt) * exp(-SLIME_CALM * dt); }
    if p.kind == WATER && params.open == 1u && p.density < params.rest * 0.90 {
        // Apply waves to connected free surfaces, not free-falling spray or submerged walls.
        let surface_band = smoothstep(0.28, 0.62, p.density / params.rest);
        let sheltered = smoothstep(0.68, 0.98, open);
        v += wind(p.pos) * dt * surface_band * sheltered;
    }
    if p.kind == SLIME {
        let stretch = p.home - p.pos;
        v += stretch * smoothstep(0.7, 2.5, length(stretch)) * (dt * 1200.0);
    }
    // Body velocities can spike on teleport. Advance by less than one voxel.
    v *= min(1.0, 0.45 / max(length(v) * dt, 1e-6));
    p.vel = v;
    p.c = c;
    // A wall counts as full of liquid: empty, it would let the liquid pack down against it.
    let density = mass + params.rest * (1.0 - open);
    p.density = density * clamp(1.0 - dt * (c[0].x + c[1].y + c[2].z), 0.8, 1.25);
    for (var a = 0; a < 3; a++) {
        var next = p.pos;
        next[a] += v[a] * dt;
        if solid(vec3<i32>(floor(next))) { p.vel[a] = 0.0; } else { p.pos = next; }
    }

    for (var n = 0u; n < bodies.count.x; n++) {
        let out = way_out(p.pos, bodies.all[n]);
        if out.w <= 0.0 { continue; }
        // A step at most half a cell, so a mob walking in pushes instead of teleporting liquid.
        let next = p.pos + out.xyz * min(out.w + 0.01, 0.5);
        if !solid(vec3<i32>(floor(next))) { p.pos = next; }
        p.vel -= out.xyz * min(dot(p.vel - bodies.all[n].vel.xyz, out.xyz), 0.0);
    }

    if gone(p.pos) { p.kind = 0u; }
    let surface = p.density < params.rest * 0.8;
    if p.kind == LAVA {
        // Read the last completed density field. Water quenches the exposed skin.
        let other = unpack4x8unorm(packed[at(vec3<i32>(floor(p.pos)))]);
        let contact = smoothstep(0.035, 0.23, other.x);
        let motion = smoothstep(1.5, 12.0, length(p.vel));
        let target_heat = mix(select(1.0, 0.24 + motion * 0.35, surface), 0.03, contact);
        p.heat = mix(p.heat, target_heat, 1.0 - exp(-(0.35 + 7.0 * contact) * dt));
        p.vel *= exp(-dt * contact * 6.0);
    } else if p.kind == SLIME {
        let f = mat3x3(vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), vec3(0.0, 0.0, 1.0)) + c * dt;
        let s = p.shear;
        let b = f * mat3x3(vec3(p.stretch.x, s.x, s.z), vec3(s.x, p.stretch.y, s.y), vec3(s.z, s.y, p.stretch.z)) * transpose(f);
        // Volume is the pressure's work; the rest is remembered, so a dent springs back.
        let size = pow(max(determinant(b), 1e-6), -1.0 / 3.0);
        p.stretch = clamp(vec3(b[0].x, b[1].y, b[2].z) * size, vec3(0.02), vec3(12.0));
        p.shear = clamp(vec3(b[0].y, b[1].z, b[2].x) * size, vec3(-6.0), vec3(6.0));
    }
    particles[id.x] = p;
}

// The box followed the player: keep every particle's place in the world.
@compute @workgroup_size(64)
fn shift_box(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.count || particles[id.x].kind == 0u { return; }
    let pos = particles[id.x].pos - vec3<f32>(params.shift);
    particles[id.x].pos = pos;
    particles[id.x].home -= vec3<f32>(params.shift);
    if any(pos < vec3(1.0)) || any(pos >= vec3<f32>(params.dims) - 1.0) { particles[id.x].kind = 0u; }
}
// A block was placed on the liquid.
@compute @workgroup_size(64)
fn drop_buried(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.count || particles[id.x].kind == 0u { return; }
    if solid(vec3<i32>(floor(particles[id.x].pos))) { particles[id.x].kind = 0u; }
}

// What the renderer marches through: water, lava, slime and foam (or heat) in each cell.
@compute @workgroup_size(4, 4, 4)
fn clear_picture(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_id) local: vec3<u32>) {
    let here_cell = listed(group.x, local);
    if any(here_cell >= params.dims) { return; }
    let cell = at(vec3<i32>(here_cell));
    for (var a = 0u; a < 4u; a++) { atomicStore(&picture[cell * 4u + a], 0u); }
}
@compute @workgroup_size(64)
fn draw_picture(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.count { return; }
    let p = particles[id.x];
    if p.kind == 0u { return; }
    if p.kind == WATER && p.density < params.rest * DROPS {
        let radius = 0.075 + 0.105 * fract(f32(id.x) * 0.61803399);
        let place = vec3<u32>(round(clamp(fract(p.pos), vec3(radius), vec3(1.0 - radius)) * 63.0));
        let turn = u32(fract(f32(id.x) * 0.75487766) * 63.0);
        atomicMax(&beads[at(vec3<i32>(floor(p.pos)))], turn << 26u | u32(radius * 126.0) << 20u | place.x << 14u | place.y << 8u | place.z << 2u | 1u);
        return;
    }
    var k = kernel(p.pos);
    // Broaden the quadratic kernel along the motion of a fast, thin stream.
    // Each axis retains unit integral and the same center of mass. Keep the
    // simulation grid unchanged: this is a surface reconstruction filter.
    if p.kind != SLIME && p.density < params.rest * 0.92 {
        let speed2 = dot(p.vel,p.vel);
        let thin = 1.0 - smoothstep(0.45,0.92,p.density / params.rest);
        let axis = p.vel * p.vel / max(speed2,1e-5);
        let spread = axis * (0.155 * thin * smoothstep(36.0,420.0,speed2));
        k.w[0] += spread;
        k.w[1] -= spread * 2.0;
        k.w[2] += spread;
    }
    let extra = select(p.foam, p.heat, p.kind == LAVA);
    for (var n = 0; n < 27; n++) {
        let o = offset(n);
        let w = weight(&k, o) * 4096.0;
        let i = at(k.base + o) * 4u;
        atomicAdd(&picture[i + p.kind - 1u], u32(w));
        atomicAdd(&picture[i + 3u], u32(w * extra));
    }
}

fn splat(cell: u32) -> vec4<f32> {
    let i = cell * 4u;
    return vec4<f32>(vec4(atomicLoad(&picture[i]), atomicLoad(&picture[i + 1u]), atomicLoad(&picture[i + 2u]), atomicLoad(&picture[i + 3u])));
}
// One u32 a cell for the renderer, as bytes: 127.5 is a full cell.
@compute @workgroup_size(4, 4, 4)
fn pack_picture(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_id) local: vec3<u32>) {
    let here_cell = listed(group.x, local);
    if any(here_cell >= params.dims) { return; }
    let cell = at(vec3<i32>(here_cell));
    // A little blur closes the gaps thin sheets have between particles.
    let row = params.dims.x;
    let layer = row * params.dims.y;
    let total = layer * params.dims.z;
    var v = splat(cell) * 0.4;
    for (var s = 0u; s < 3u; s++) {
        let by = select(select(layer, row, s == 1u), 1u, s == 0u);
        let prev = select(cell, cell - by, here_cell[s] > 0u);
        let next = select(cell, cell + by, here_cell[s] + 1u < params.dims[s]);
        v += 0.1 * (splat(prev) + splat(next));
    }
    let den = v / (4096.0 * params.rest);
    packed[cell] = pack4x8unorm(den * 0.5);
    // Keep the lower two list bits intact. unmark clears the upper bits every
    // frame. Nine local contact centroids go to the shader with the block map.
    if min(den.x, den.y) > 0.046 && den.z < 0.10 && block_total() >= 40u {
        let tile = here_cell.xz * 3u / params.dims.xz;
        let slot = tile.x + tile.y * 3u;
        let first = 4u + slot * 4u;
        atomicOr(&blocks.all[0], 4u << slot);
        atomicAdd(&blocks.all[first], here_cell.x << 2u);
        atomicAdd(&blocks.all[first + 1u], here_cell.y << 2u);
        atomicAdd(&blocks.all[first + 2u], here_cell.z << 2u);
        atomicAdd(&blocks.all[first + 3u], 4u);
    }
}

// Spray, foam and bubbles after Ihmsen, Akinci, Akinci and Teschner, "Unified Spray, Foam and
// Bubbles for Particle-Based Fluids" (2012); the numbers in brackets are its equations. The grid's
// nodes stand in for a particle's neighbours, and sums are divided by their weights, so the
// thresholds are plain metres and seconds. Runs once a picture on the grid of the last step.
const TRAPPED = vec2(0.5, 3.0);   // m/s
const CREST = vec2(0.10, 0.45);
const ENERGY = vec2(1.5, 14.0);   // J/kg
const TRAPPED_RATE = 4.0;        // per particle and second
const CREST_RATE = 6.0;
const LIFE = vec2(0.8, 4.0);      // s
const BUOYANCY = 1.0;
const DRAG = 0.6;                 // bubbles then rise at 0.27 m/s, as real ones of 2 to 10 mm do
const CELLS = 8.0;                // a metre

fn clamped(v: f32, limits: vec2<f32>) -> f32 { // (1)
    return (min(v, limits.y) - min(v, limits.x)) / (limits.y - limits.x);
}
fn random(a: u32, b: u32) -> f32 {
    var h = a * 747796405u + b * 2891336453u + params.seed * 277803737u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return f32((h >> 22u) ^ h) / 4294967296.0;
}
fn mass_at(c: vec3<i32>) -> f32 {
    if solid(c) { return params.rest; }
    if any(c < vec3(0)) || any(c >= vec3<i32>(params.dims)) { return 0.0; }
    return f32(settled[at(c)].w) / FIXED;
}
// Out of the liquid; zero where there is no surface.
fn out_of(c: vec3<i32>) -> vec3<f32> {
    let g = vec3(mass_at(c - vec3(1, 0, 0)) - mass_at(c + vec3(1, 0, 0)),
        mass_at(c - vec3(0, 1, 0)) - mass_at(c + vec3(0, 1, 0)),
        mass_at(c - vec3(0, 0, 1)) - mass_at(c + vec3(0, 0, 1)));
    let l = length(g);
    if l < params.rest * 0.35 { return vec3(0.0); }
    return g / l;
}

@compute @workgroup_size(64)
fn make_air(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.count { return; }
    let p = particles[id.x];
    if p.kind != WATER { return; }
    // Water carries a normalized heat load in its spare scalar. Integrate once
    // per simulated frame, so a slow pool can boil and cooler eddies carry the
    // last few bubbles away. No additional buffer or per-substep heat pass.
    let center = vec3<i32>(floor(p.pos));
    let field = 2.0 * unpack4x8unorm(packed[at(center)]);
    let below = 2.0 * unpack4x8unorm(packed[at(center - vec3(0,1,0))]);
    let fuel = max(min(field.y, field.w), min(below.y, below.w));
    if fuel > 0.012 || p.spare > 0.0 {
        let heating = smoothstep(0.012, 0.25, fuel) * 14.0;
        let rate = heating + 3.2;
        let hot = mix(p.spare, heating / rate, 1.0 - exp(-rate * params.frame));
        particles[id.x].spare = select(hot, 0.0, hot < 0.002);
        let boiling = smoothstep(0.18, 0.65, hot);
        if random(id.x, 92u) < params.frame * 3.0 * boiling {
            let index = atomicAdd(&airs.next, 1u) % arrayLength(&airs.all);
            let angle = random(id.x, 94u) * 6.283185;
            let kick = vec3(cos(angle), 3.0 + 3.0 * boiling, sin(angle));
            airs.all[index] = Air(p.pos, 3u, p.vel * 0.6 + kick, 0.48 + 0.35 * boiling);
        }
    }
    let energy = clamped(0.5 * dot(p.vel, p.vel) / (CELLS * CELLS), ENERGY);
    if energy <= 0.0 { return; }
    let base = vec3<i32>(floor(p.pos)) - 1;
    let mine = out_of(base + 1);
    var apart = 0.0;
    var bend = 0.0;
    var total = 0.0;
    for (var n = 0; n < 27; n++) {
        let node = base + offset(n);
        if solid(node) { continue; }
        let here = vec4<f32>(settled[at(node)]) / FIXED;
        let full = here.w / params.rest;
        if full < 0.02 { continue; }
        let x = p.pos - vec3<f32>(node) - 0.5;
        let d = max(length(x), 1e-4);
        let w = max(1.0 - d / 2.0, 0.0) * full; // (3)
        let v = p.vel - here.xyz;
        let speed = length(v);
        apart += (speed - dot(v, x) / d) * w; // (2)
        total += w;
        if dot(mine, mine) > 0.0 && dot(x, mine) > 0.0 { // (6): only where the surface is convex
            let other = out_of(node);
            if dot(other, other) > 0.0 { bend += (1.0 - dot(mine, other)) * w; } // (4)
        }
    }
    if total <= 0.0 { return; }
    let trapped = clamped(apart / total / CELLS, TRAPPED);
    let speed = length(p.vel);
    let leads = dot(p.vel, mine) >= 0.6 * speed; // (7)
    let crest = select(0.0, clamped(bend / total, CREST), leads);
    let made = energy * (TRAPPED_RATE * trapped + CREST_RATE * crest) * params.frame; // (8)
    let count = min(u32(made + random(id.x, 0u)), 4u);
    if count == 0u { return; }
    // Spread through the cylinder the particle swept in this frame.
    let along = p.vel / speed;
    let side = normalize(cross(along, select(vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), abs(along.x) > 0.7)));
    let up = cross(along, side);
    for (var n = 0u; n < count; n++) {
        let r = 0.5 * sqrt(random(id.x, 4u * n + 1u));
        let turn = 6.2831853 * random(id.x, 4u * n + 2u);
        let ring = r * (cos(turn) * side + sin(turn) * up);
        let pos = p.pos + ring + p.vel * params.frame * random(id.x, 4u * n + 3u);
        if solid(vec3<i32>(floor(pos))) || gone(pos) { continue; }
        let slot = atomicAdd(&airs.next, 1u) % arrayLength(&airs.all);
        airs.all[slot] = Air(pos, 1u, p.vel + ring * 3.0, mix(LIFE.x, LIFE.y, energy * max(trapped, crest)));
    }
}

@compute @workgroup_size(64)
fn move_air(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&airs.all) { return; }
    var a = airs.all[id.x];
    if a.kind == 0u { return; }
    let dt = params.frame;
    var k = kernel(a.pos);
    var flow = vec3(0.0);
    var full = 0.0;
    for (var n = 0; n < 27; n++) {
        let o = offset(n);
        let node = k.base + o;
        if solid(node) { continue; }
        let here = vec4<f32>(settled[at(node)]) / FIXED;
        let w = weight(&k, o) * here.w;
        flow += w * here.xyz;
        full += w;
    }
    flow /= max(full, 1e-4);
    full /= params.rest;
    // Six and twenty neighbours of the thirty or so a particle has inside the liquid.
    a.kind = select(select(2u, 3u, full > 0.66), 1u, full < 0.2);
    var step = flow;
    if a.kind == 1u {
        a.vel.y += params.gravity * dt;
        step = a.vel;
    } else if a.kind == 3u {
        a.vel += -BUOYANCY * vec3(0.0, params.gravity, 0.0) * dt + DRAG * (flow - a.vel);
        step = a.vel;
        // Fine bubbles dissolve on the way up.
        a.life -= dt * 0.7;
    } else {
        a.vel = flow;
        a.life -= dt;
    }
    for (var n = 0; n < 3; n++) {
        var next = a.pos;
        next[n] += clamp(step[n] * dt, -2.5, 2.5);
        if solid(vec3<i32>(floor(next))) {
            // A drop that reaches a wall or the floor is gone.
            if a.kind == 1u { a.life -= 0.5; }
            a.vel[n] = 0.0;
        } else { a.pos = next; }
    }
    if a.life <= 0.0 || gone(a.pos) { a.kind = 0u; }
    airs.all[id.x] = a;
}
@compute @workgroup_size(64)
fn shift_air(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&airs.all) || airs.all[id.x].kind == 0u { return; }
    let pos = airs.all[id.x].pos - vec3<f32>(params.shift);
    airs.all[id.x].pos = pos;
    if any(pos < vec3(1.0)) || any(pos >= vec3<f32>(params.dims) - 1.0) { airs.all[id.x].kind = 0u; }
}
@compute @workgroup_size(4, 4, 4)
fn clear_beads(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_id) local: vec3<u32>) {
    let here_cell = listed(group.x, local);
    if any(here_cell >= params.dims) { return; }
    let cell = at(vec3<i32>(here_cell));
    atomicStore(&beads[cell], 0u);
}
@compute @workgroup_size(64)
fn draw_air(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&airs.all) { return; }
    let a = airs.all[id.x];
    if a.kind == 0u { return; }
    // Small ones are common, large ones rare; each keeps its size for life.
    let h = fract(f32(id.x) * 0.61803399);
    let radius = select(0.07 + 0.15 * h * h, 0.05 + 0.13 * h * h, a.kind == 1u);
    let c = vec3<i32>(floor(a.pos));
    // Kept whole inside its cell, so one look at the cell finds it.
    let place = vec3<u32>(round(clamp(a.pos - floor(a.pos), vec3(radius), vec3(1.0 - radius)) * 63.0));
    // Which of a cell's is shown is chance, but the same one from frame to frame.
    let turn = u32(fract(f32(id.x) * 0.75487766) * 63.0);
    // Only some are big enough to be seen one by one; all of them together cloud the water.
    if a.kind == 1u || id.x % 6u == 0u { atomicMax(&beads[at(c)], turn << 26u | u32(radius * 126.0) << 20u | place.x << 14u | place.y << 8u | place.z << 2u | a.kind); }
    if a.kind >= 2u {
        let share = select(2.0, 5.0, a.kind == 2u) * 4096.0;
        var k = kernel(a.pos);
        for (var n = 0; n < 27; n++) {
            let o = offset(n);
            atomicAdd(&picture[at(k.base + o) * 4u + 3u], u32(weight(&k, o) * share));
        }
    }
}

// Which blocks are in use: each with a particle or a bit of air in it, and those next to them. A
// particle moves 2.3 cells at most in the five substeps a list serves, and writes 1.5 further.
@compute @workgroup_size(64)
fn unmark(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x == 0u {
        atomicStore(&blocks.count, 0u);
        blocks.y = 1u;
        blocks.z = 1u;
    }
    if id.x < block_total() { atomicAnd(&blocks.all[id.x], 2u); }
}
@compute @workgroup_size(64)
fn mark(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.count || particles[id.x].kind == 0u { return; }
    let b = block_of(particles[id.x].pos);
    if (atomicLoad(&blocks.all[b]) & 1u) == 0u { atomicOr(&blocks.all[b], 1u); }
}
@compute @workgroup_size(64)
fn mark_air(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&airs.all) || airs.all[id.x].kind == 0u { return; }
    let b = block_of(airs.all[id.x].pos);
    if (atomicLoad(&blocks.all[b]) & 1u) == 0u { atomicOr(&blocks.all[b], 1u); }
}
@compute @workgroup_size(64)
fn list_blocks(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= block_total() { return; }
    let d = vec3<i32>(block_dims());
    let b = vec3<i32>(vec3(id.x % u32(d.x), id.x / u32(d.x) % u32(d.y), id.x / u32(d.x * d.y)));
    var near = false;
    for (var n = 0; n < 27; n++) {
        let o = b + offset(n) - 1;
        if any(o < vec3(0)) || any(o >= d) { continue; }
        near = near || (atomicLoad(&blocks.all[u32(o.x + d.x * (o.y + d.y * o.z))]) & 1u) == 1u;
    }
    if near {
        atomicOr(&blocks.all[id.x], 2u);
        atomicStore(&blocks.all[block_total() + atomicAdd(&blocks.count, 1u)], id.x);
        return;
    }
    if (atomicAnd(&blocks.all[id.x], 1u) & 2u) == 0u { return; }
    // Left behind: nothing of it may be read again.
    for (var n = 0; n < 64; n++) {
        let c = b * 4 + vec3(n & 3, (n >> 2u) & 3, n >> 4u);
        if any(c >= vec3<i32>(params.dims)) { continue; }
        let i = at(c);
        for (var a = 0u; a < 4u; a++) {
            atomicStore(&grid[i * 4u + a], 0);
            atomicStore(&picture[i * 4u + a], 0u);
        }
        packed[i] = 0u;
        atomicStore(&beads[i], 0u);
    }
}
