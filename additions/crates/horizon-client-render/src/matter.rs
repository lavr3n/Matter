//! Matter: liquid the player pours is simulated on the GPU near them and drawn in place of the
//! blocks' own look. The world itself is untouched: the game's blocks, physics and saves stay as
//! they are. The game's tick says what is around ([`tell`]); the renderer steps and draws it.
pub use matter_gpu::Kind;
use matter_gpu::{BODIES, Body, FINE, SUBSTEP, Solver};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::Instant;

/// The simulated box in blocks.
pub const BLOCKS: [i32; 3] = [20, 18, 20];
/// The box in cells, with a closed layer round it.
const DIMS: [u32; 3] = [
    BLOCKS[0] as u32 * FINE + 2,
    BLOCKS[1] as u32 * FINE + 2,
    BLOCKS[2] as u32 * FINE + 2,
];
/// How many particles of liquid there can be, by the setting's level; the last is the default.
const LEVELS: [(u32, &str); 4] = [
    (60_000, "horizon.matter.particles.low"),
    (120_000, "horizon.matter.particles.medium"),
    (240_000, "horizon.matter.particles.high"),
    (400_000, "horizon.matter.particles.ultra"),
];
static LEVEL: AtomicUsize = AtomicUsize::new(LEVELS.len() - 1);
static RESTART: AtomicBool = AtomicBool::new(false);

fn set_level(level: usize) {
    if LEVEL.swap(level, Ordering::AcqRel) != level {
        RESTART.store(true, Ordering::Release);
    }
}
/// Whether the setting changed since the last call: the liquid there is starts over.
pub fn take_restart() -> bool {
    RESTART.swap(false, Ordering::AcqRel)
}

/// The liquid's line in `horizon-extras.txt` and its page in Horizon's settings.
struct Setting;
static SETTING: Setting = Setting;
const KEY: &str = "matterParticles";

impl horizon_hooks::settings::Store for Setting {
    fn file(&self) -> &'static str {
        "horizon-extras.txt"
    }
    fn owns(&self, key: &str) -> bool {
        key == KEY
    }
    fn defaults(&self) {
        set_level(LEVELS.len() - 1);
    }
    fn load(&self, _key: &str, value: &str) {
        if let Some(level) = value.parse().ok().and_then(|n: u32| LEVELS.iter().position(|l| l.0 == n)) {
            set_level(level);
        }
    }
    fn save(&self, line: &mut dyn FnMut(&str, &str)) {
        line(KEY, &LEVELS[LEVEL.load(Ordering::Acquire)].0.to_string());
    }
    fn is_default(&self) -> bool {
        LEVEL.load(Ordering::Acquire) == LEVELS.len() - 1
    }
}
impl horizon_hooks::pages::Page for Setting {
    fn id(&self) -> &'static str {
        "matter.liquids"
    }
    fn title(&self) -> &'static str {
        "horizon.matter.title"
    }
    fn place(&self) -> horizon_hooks::pages::Place {
        horizon_hooks::pages::Place::HorizonSettings
    }
    fn rows(&self, rows: &mut Vec<horizon_hooks::pages::Row>) {
        rows.push(horizon_hooks::pages::Row::Cycle {
            label: "horizon.matter.particles",
            value: horizon_hooks::pages::Label::Key(LEVELS[LEVEL.load(Ordering::Acquire)].1),
        });
    }
    fn act(&self, row: usize, act: horizon_hooks::pages::Act) {
        use horizon_hooks::pages::Act;
        let (n, now) = (LEVELS.len(), LEVEL.load(Ordering::Acquire));
        match act {
            Act::Press if row == 0 => set_level((now + 1) % n),
            Act::PressBack if row == 0 => set_level((now + n - 1) % n),
            _ => {}
        }
    }
    fn tooltip(&self, _row: usize) -> Option<horizon_hooks::pages::Label> {
        Some(horizon_hooks::pages::Label::Key("horizon.matter.particles.tooltip"))
    }
}
/// Adds both; before the game starts.
pub fn register() {
    if horizon_hooks::settings::register(&SETTING).is_err() || horizon_hooks::pages::register(&SETTING).is_err() {
        log::warn!("Matter: the liquid's settings did not register");
    }
}
/// The pipeline's id, its shader file and its buffers' sizes.
pub const PIPELINE: &str = "matter:liquid";
pub const SHADER_FILE: &str = "assets/matter/shaders/pipeline/liquid.wgsl";
pub const SHADER: &str = include_str!("matter_liquid.wgsl");
/// The 4 x 4 x 4 blocks of cells, one `u32` each.
const USED: u32 = DIMS[0].div_ceil(4) * DIMS[1].div_ceil(4) * DIMS[2].div_ceil(4);
pub const USED_BYTES: u32 = (USED * 4).next_multiple_of(16);
/// For work on the look and the physics without a build: `HORIZON_MATTER_DIR` names a folder whose
/// `liquid.wgsl` and `solver.wgsl` are read instead of the ones built in.
fn written(name: &str, built_in: &str) -> String {
    std::env::var_os("HORIZON_MATTER_DIR")
        .and_then(|dir| std::fs::read_to_string(std::path::Path::new(&dir).join(name)).ok())
        .unwrap_or_else(|| built_in.to_owned())
}
pub fn shader() -> String {
    written("liquid.wgsl", SHADER)
}
pub const FIELD_BYTES: u32 = (DIMS[0] * DIMS[1] * DIMS[2] * 4).next_multiple_of(16);
pub const INFO_BYTES: u32 = 48;

/// What one game tick tells the renderer.
#[derive(Default)]
pub struct Tick {
    /// Another world, or nothing left to simulate: forget all liquid.
    pub reset: bool,
    /// The box's lowest block.
    pub origin: [i32; 3],
    /// Blocks that changed, with their collision boxes in the block's own units.
    pub blocks: Vec<([i32; 3], Vec<[f64; 6]>)>,
    /// Blocks to fill, once each.
    pub pours: Vec<(Kind, [i32; 3])>,
    /// The sources there are: each runs for as long as it stands.
    pub sources: Vec<(Kind, [i32; 3])>,
    /// Blocks whose liquid or slime goes: the block was taken away.
    pub digs: Vec<[i32; 3]>,
    /// Mobs and players: their box, and their velocity in blocks per second.
    pub bodies: Vec<([[f64; 3]; 2], [f64; 3])>,
    pub paused: bool,
}

static INBOX: Mutex<Vec<Tick>> = Mutex::new(Vec::new());
static HIDDEN: RwLock<Option<HashSet<[i32; 3]>>> = RwLock::new(None);
static HIDES: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Whether there is liquid to draw.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

pub fn tell(tick: Tick) {
    let mut inbox = INBOX.lock().unwrap_or_else(|e| e.into_inner());
    if tick.reset {
        inbox.clear();
        ACTIVE.store(false, Ordering::Release);
    }
    if !tick.pours.is_empty() {
        ACTIVE.store(true, Ordering::Release);
    }
    inbox.push(tick);
}
/// Replace the blocks the mesher leaves out because the liquid is drawn instead.
pub fn hide(blocks: HashSet<[i32; 3]>) {
    HIDES.store(!blocks.is_empty(), Ordering::Release);
    *HIDDEN.write().unwrap_or_else(|e| e.into_inner()) = Some(blocks);
}
/// What the game's tick last saw round the player, so a block that turns into liquid is hidden the
/// moment it does, before it can be drawn once.
struct Watch {
    from: [i32; 3],
    size: [i32; 3],
    known: Vec<u32>,
}
static WATCH: RwLock<Option<Watch>> = RwLock::new(None);
/// By block state: whether it is a liquid or slime.
static LIQUID: OnceLock<Vec<bool>> = OnceLock::new();
static EARLY: Mutex<Vec<[i32; 3]>> = Mutex::new(Vec::new());

/// `known` is in the order x, z, y and holds `u32::MAX` for what was never seen.
pub fn watch(from: [i32; 3], size: [i32; 3], known: Vec<u32>, liquid: impl FnOnce() -> Vec<bool>) {
    LIQUID.get_or_init(liquid);
    *WATCH.write().unwrap_or_else(|e| e.into_inner()) = Some(Watch { from, size, known });
}
pub fn unwatch() {
    *WATCH.write().unwrap_or_else(|e| e.into_inner()) = None;
}
/// The world's block at `at` is `state` now: called for every change, so the common answer is quick.
pub fn changed(at: [i32; 3], state: u32) {
    let is_liquid = |s: u32| LIQUID.get().and_then(|l| l.get(s as usize)).copied().unwrap_or(false);
    if !is_liquid(state) {
        return;
    }
    let before = {
        let watch = WATCH.read().unwrap_or_else(|e| e.into_inner());
        let Some(w) = watch.as_ref() else { return };
        let b: [i32; 3] = std::array::from_fn(|a| at[a] - w.from[a]);
        if (0..3).any(|a| !(0..w.size[a]).contains(&b[a])) {
            return;
        }
        w.known.get((b[0] + w.size[0] * (b[2] + w.size[2] * b[1])) as usize).copied()
    };
    if before.is_none_or(|b| b == u32::MAX || is_liquid(b)) {
        return;
    }
    HIDDEN.write().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(at);
    HIDES.store(true, Ordering::Release);
    EARLY.lock().unwrap_or_else(|e| e.into_inner()).push(at);
}
/// What [`changed`] hid since the last call; the tick keeps it hidden or shows it again.
pub fn take_early() -> Vec<[i32; 3]> {
    std::mem::take(&mut *EARLY.lock().unwrap_or_else(|e| e.into_inner()))
}
/// Asked for every fluid cell meshed, so it costs one load while nothing is simulated.
#[inline]
pub fn hides(block: [i32; 3]) -> bool {
    HIDES.load(Ordering::Acquire)
        && HIDDEN
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|h| h.contains(&block))
}

/// The renderer's side.
#[derive(Default)]
pub struct Matter {
    solver: Option<Solver>,
    /// Whether there is liquid; the solver itself is made once and kept.
    running: bool,
    capacity: u32,
    origin: [i32; 3],
    /// The sources, and how much of a layer each owes.
    sources: Vec<(Kind, [i32; 3], f32)>,
    paused: bool,
    last: Option<Instant>,
    owed: f32,
}

impl Matter {
    fn cell(&self, v: f64, a: usize) -> f32 {
        ((v - f64::from(self.origin[a])) * f64::from(FINE) + 1.0) as f32
    }
    fn first_cell(&self, block: [i32; 3]) -> Option<[u32; 3]> {
        let b: [i32; 3] = std::array::from_fn(|a| block[a] - self.origin[a]);
        (0..3)
            .all(|a| (0..BLOCKS[a]).contains(&b[a]))
            .then(|| b.map(|v| v as u32 * FINE + 1))
    }

    fn obey(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, tick: Tick) {
        if tick.reset {
            self.running = false;
            self.sources.clear();
            return;
        }
        self.paused = tick.paused;
        let Some(mut solver) = self.solver.take() else { return };
        if !self.running {
            if tick.pours.is_empty() {
                self.solver = Some(solver);
                return;
            }
            let mut encoder = device.create_command_encoder(&Default::default());
            solver.clear(&mut encoder);
            queue.submit([encoder.finish()]);
            (self.running, self.origin, self.owed) = (true, tick.origin, 0.0);
        }
        let by: [i32; 3] =
            std::array::from_fn(|a| (tick.origin[a] - self.origin[a]) * FINE as i32);
        if by != [0; 3] {
            let mut encoder = device.create_command_encoder(&Default::default());
            solver.move_homes(by);
            solver.shift(queue, &mut encoder, by);
            queue.submit([encoder.finish()]);
            self.origin = tick.origin;
        }
        if !tick.blocks.is_empty() {
            for (block, boxes) in &tick.blocks {
                let Some(first) = self.first_cell(*block) else { continue };
                for k in 0..FINE.pow(3) {
                    let c = [k % FINE, k / FINE % FINE, k / FINE / FINE];
                    let p = c.map(|v| (f64::from(v) + 0.5) / f64::from(FINE));
                    let full = boxes
                        .iter()
                        .any(|b| (0..3).all(|a| p[a] > b[a] && p[a] < b[a + 3]));
                    solver.set_solid(std::array::from_fn(|a| first[a] + c[a]), full);
                }
            }
            solver.send_walls(queue);
            let mut encoder = device.create_command_encoder(&Default::default());
            solver.drop_buried(queue, &mut encoder);
            queue.submit([encoder.finish()]);
        }
        if !tick.digs.is_empty() {
            for &block in &tick.digs {
                if let Some(first) = self.first_cell(block) { solver.release_gel(queue, first); }
            }
            // Walls for a moment: what is buried in them is dropped.
            let cells: Vec<[u32; 3]> = tick
                .digs
                .iter()
                .filter_map(|b| self.first_cell(*b))
                .flat_map(|f| (0..FINE.pow(3)).map(move |k| [f[0] + k % FINE, f[1] + k / FINE % FINE, f[2] + k / FINE / FINE]))
                .filter(|c| !solver.is_solid(*c))
                .collect();
            cells.iter().for_each(|c| solver.set_solid(*c, true));
            solver.send_walls(queue);
            let mut encoder = device.create_command_encoder(&Default::default());
            solver.drop_buried(queue, &mut encoder);
            queue.submit([encoder.finish()]);
            cells.iter().for_each(|c| solver.set_solid(*c, false));
            solver.send_walls(queue);
        }
        for (kind, block) in tick.pours {
            let Some(from) = self.first_cell(block) else { continue };
            solver.pour(queue, kind, from, from.map(|v| v + FINE), [0.0; 3]);
        }
        self.sources = tick
            .sources
            .into_iter()
            .map(|(kind, at)| (kind, at, self.sources.iter().find(|s| s.1 == at).map_or(0.0, |s| s.2)))
            .collect();
        let bodies: Vec<Body> = tick
            .bodies
            .iter()
            .take(BODIES)
            .map(|(b, v)| Body {
                low: std::array::from_fn(|a| self.cell(b[0][a], a)),
                high: std::array::from_fn(|a| self.cell(b[1][a], a)),
                vel: v.map(|v| v as f32 * FINE as f32),
            })
            .collect();
        solver.send_bodies(queue, &bodies);
        self.solver = Some(solver);
    }

    /// Each source runs as a tap does: every frame lets out what that frame owes, spread over the
    /// height it has sunk by meanwhile, so one frame's water joins the last one's.
    fn run_sources(&mut self, queue: &wgpu::Queue, seconds: f32) {
        let mut sources = std::mem::take(&mut self.sources);
        for (kind, block, owed) in &mut sources {
            let speed = if *kind == Kind::Water { 13.0 } else { 9.0 };
            let width = FINE as f32 - if *kind == Kind::Water { 1.30 } else { 0.90 };
            *owed += speed * seconds * width * width * matter_gpu::PER_CELL as f32;
            let Some(from) = self.first_cell(*block) else { continue };
            let many = *owed as u32;
            if let Some(solver) = &mut self.solver
                && many > 0
            {
                *owed -= many as f32;
                let to = from.map(|v| (v + FINE) as f32);
                // A narrower continuous jet avoids re-filling an entire horizontal slab.
                let inset = if *kind == Kind::Water { 0.65 } else { 0.45 };
                let low = [from[0] as f32 + inset, to[1] - speed * seconds, from[2] as f32 + inset];
                let to = [to[0] - inset, to[1], to[2] - inset];
                solver.run_out(queue, *kind, low, to, [0.0, -speed, 0.0], many);
            }
        }
        self.sources = sources;
    }

    /// Step the liquid to now and hand the shader what it draws: `field`, `info` and `beads` are
    /// the pipeline's buffers. Before the frame's own commands.
    pub fn frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: [f64; 3],
        field: &wgpu::Buffer,
        info: &wgpu::Buffer,
        beads: &wgpu::Buffer,
        used: &wgpu::Buffer,
    ) {
        // Made with the first frames of a world, not with the first bucket: building its passes
        // takes long enough to be felt.
        let capacity = LEVELS[LEVEL.load(Ordering::Acquire)].0;
        if self.solver.is_none() || self.capacity != capacity {
            (self.capacity, self.running) = (capacity, false);
            let mut solver = Solver::with_source(device, DIMS, capacity, &written("solver.wgsl", matter_gpu::SOURCE));
            solver.open = true;
            self.solver = Some(solver);
        }
        let ticks = std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
        for tick in ticks {
            self.obey(device, queue, tick);
        }
        let now = Instant::now();
        let passed = self.last.replace(now).map_or(0.0, |t| (now - t).as_secs_f32());
        if !self.running {
            return;
        }

        if !self.paused {
            // Never more than a 60th of a second and a bit: catching up after a hitch would make
            // the next frame late too, and so on. The liquid slows down instead.
            self.owed = (self.owed + passed).min(1.0 / 50.0);
        }
        let steps = if self.paused { 0 } else { (self.owed / SUBSTEP) as u32 };
        if steps > 0 { self.run_sources(queue, steps as f32 * SUBSTEP); }
        let Some(solver) = &self.solver else { return };
        if steps > 0 {
            self.owed -= steps as f32 * SUBSTEP;
            let mut encoder = device.create_command_encoder(&Default::default());
            solver.step(queue, &mut encoder, steps);
            encoder.copy_buffer_to_buffer(solver.picture(), 0, field, 0, field.size());
            encoder.copy_buffer_to_buffer(solver.beads(), 0, beads, 0, beads.size());
            encoder.copy_buffer_to_buffer(solver.blocks(), 16, used, 0, u64::from(USED) * 4);
            queue.submit([encoder.finish()]);
        }
        let h = 1.0 / FINE as f32;
        let corner: [f32; 3] = std::array::from_fn(|a| {
            (f64::from(self.origin[a]) - f64::from(h) - camera[a]) as f32
        });
        let place = self.origin.map(|v| v.rem_euclid(1024) as f32);
        let values: [[f32; 4]; 3] = [
            [corner[0], corner[1], corner[2], h],
            [DIMS[0] as f32, DIMS[1] as f32, DIMS[2] as f32, 0.0],
            [place[0], place[1], place[2], 0.0],
        ];
        queue.write_buffer(info, 0, bytemuck::cast_slice(&values));
    }
}
