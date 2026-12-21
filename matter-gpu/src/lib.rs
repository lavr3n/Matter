//! Water, lava and slime simulated on the GPU. The host gives the device; nothing is read back
//! while playing: the renderer binds [`Solver::picture`] directly.
use bytemuck::{Pod, Zeroable};

/// Cells along a block's edge.
pub const FINE: u32 = 8;
/// Particles in a full cell.
pub const PER_CELL: u32 = 4;
/// The longest step that stays stable at the speed of sound below.
pub const SUBSTEP: f32 = 1.0 / 600.0;
pub const SOURCE: &str = include_str!("solver.wgsl");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    Water = 1,
    Lava = 2,
    Slime = 3,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Particle {
    pub pos: [f32; 3],
    pub kind: u32,
    pub vel: [f32; 3],
    pub foam: f32,
    pub c: [[f32; 4]; 3],
    pub stretch: [f32; 3],
    pub heat: f32,
    pub shear: [f32; 3],
    pub density: f32,
    /// Where it was put; slime is drawn back here.
    pub home: [f32; 3],
    pub spare: f32,
}
impl Particle {
    pub fn new(kind: Kind, pos: [f32; 3], vel: [f32; 3]) -> Self {
        Self {
            pos, kind: kind as u32, vel, foam: 0.0, c: [[0.0; 4]; 3],
            stretch: [1.0; 3], heat: 1.0, shear: [0.0; 3], density: PER_CELL as f32, home: pos, spare: 0.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 3],
    count: u32,
    shift: [i32; 3],
    dt: f32,
    gravity: f32,
    rest: f32,
    frame: f32,
    seed: u32,
    open: u32,
    time: f32,
    pad: [u32; 2],
}

/// A mob or a player, in cells and cells per second.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub vel: [f32; 3],
}
/// The most bodies the liquid flows round at once; give the nearest first.
pub const BODIES: usize = 32;
const BODIES_BYTES: u64 = 16 + BODIES as u64 * 48;

/// Spray, foam and bubbles there can be at once; new ones replace the oldest.
pub const AIRS: u32 = 49_152;

/// Air in the water, as the solver holds it: 1 spray, 2 foam, 3 bubble, 0 unused.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Air {
    pub pos: [f32; 3],
    pub kind: u32,
    pub vel: [f32; 3],
    pub life: f32,
}

struct Passes {
    clear: wgpu::ComputePipeline,
    scatter: wgpu::ComputePipeline,
    grid: wgpu::ComputePipeline,
    particles: wgpu::ComputePipeline,
    shift: wgpu::ComputePipeline,
    buried: wgpu::ComputePipeline,
    clear_picture: wgpu::ComputePipeline,
    picture: wgpu::ComputePipeline,
    pack: wgpu::ComputePipeline,
    make_air: wgpu::ComputePipeline,
    move_air: wgpu::ComputePipeline,
    shift_air: wgpu::ComputePipeline,
    clear_beads: wgpu::ComputePipeline,
    draw_air: wgpu::ComputePipeline,
    unmark: wgpu::ComputePipeline,
    mark: wgpu::ComputePipeline,
    mark_air: wgpu::ComputePipeline,
    list: wgpu::ComputePipeline,
}

/// Substeps one list of blocks serves.
const SERVES: u32 = 5;

#[derive(Clone, Copy)]
enum Over {
    Items(u32),
    /// The blocks in use.
    Blocks,
}

pub struct Solver {
    /// Seconds per substep.
    pub substep: f32,
    /// Whether liquid leaves the box at its edges instead of meeting a wall there.
    pub open: bool,
    /// Where the next particle goes once every place has been used.
    next: u32,
    // [start, end) slots owned by an elastic block, keyed by its first grid cell.
    elastic: Vec<(u32, u32, [i32; 3])>,
    dims: [u32; 3],
    capacity: u32,
    count: u32,
    walls: Vec<u32>,
    params: wgpu::Buffer,
    particles: wgpu::Buffer,
    wall_bits: wgpu::Buffer,
    packed: wgpu::Buffer,
    airs: wgpu::Buffer,
    beads: wgpu::Buffer,
    blocks: wgpu::Buffer,
    indirect: wgpu::Buffer,
    frame: std::cell::Cell<f32>,
    time: std::cell::Cell<f32>,
    seed: std::cell::Cell<u32>,
    bodies: wgpu::Buffer,
    group: wgpu::BindGroup,
    /// For `move_particles`, which only reads the grid.
    reading: wgpu::BindGroup,
    passes: Passes,
}

impl Solver {
    /// `dims` in cells. `capacity` is the most particles there can ever be.
    pub fn new(device: &wgpu::Device, dims: [u32; 3], capacity: u32) -> Self {
        Self::with_source(device, dims, capacity, SOURCE)
    }
    /// For tuning: the same solver with an edited [`SOURCE`].
    pub fn with_source(device: &wgpu::Device, dims: [u32; 3], capacity: u32, source: &str) -> Self {
        let cells = u64::from(dims[0]) * u64::from(dims[1]) * u64::from(dims[2]);
        let buffer = |label, size: u64, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label), size, usage, mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as U;
        let params = buffer("matter params", size_of::<Params>() as u64, U::UNIFORM | U::COPY_DST);
        let particles = buffer(
            "matter particles",
            u64::from(capacity) * size_of::<Particle>() as u64,
            U::STORAGE | U::COPY_DST | U::COPY_SRC,
        );
        let grid = buffer("matter grid", cells * 16, U::STORAGE);
        let walls = vec![0u32; cells.div_ceil(32) as usize];
        let wall_bits = buffer("matter walls", walls.len() as u64 * 4, U::STORAGE | U::COPY_DST);
        let picture = buffer("matter picture", cells * 16, U::STORAGE);
        // Sixteen-byte steps, as the mod API sizes its buffers.
        let packed = buffer("matter packed picture", (cells * 4).next_multiple_of(16), U::STORAGE | U::COPY_SRC);
        let airs = buffer("matter air", 16 + u64::from(AIRS) * size_of::<Air>() as u64, U::STORAGE | U::COPY_SRC | U::COPY_DST);
        let beads = buffer("matter beads", (cells * 4).next_multiple_of(16), U::STORAGE | U::COPY_SRC);
        let total = dims.map(|d| d.div_ceil(4)).iter().product::<u32>();
        let blocks = buffer("matter blocks", 16 + u64::from(total) * 8, U::STORAGE | U::COPY_SRC);
        let indirect = buffer("matter dispatch", 16, U::INDIRECT | U::COPY_DST);
        // New buffers are zero: no bodies, no air.
        let bodies = buffer("matter bodies", BODIES_BYTES, U::UNIFORM | U::COPY_DST);

        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let storage = |read_only| wgpu::BufferBindingType::Storage { read_only };
        let binds = |grid_at: u32, read_only| {
            let uniform = wgpu::BufferBindingType::Uniform;
            let all = [
                (0, uniform, &params),
                (1, storage(false), &particles),
                (grid_at, storage(read_only), &grid),
                (3, storage(true), &wall_bits),
                (4, storage(false), &picture),
                (5, uniform, &bodies),
                (7, storage(false), &packed),
                (8, storage(false), &airs),
                (9, storage(false), &beads),
                (10, storage(false), &blocks),
            ];
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("matter"),
                entries: &all.map(|(binding, ty, _)| entry(binding, ty)),
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("matter"),
                layout: &layout,
                entries: &all.map(|(binding, _, b)| wgpu::BindGroupEntry { binding, resource: b.as_entire_binding() }),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("matter"),
                bind_group_layouts: &[Some(&layout)],
                ..Default::default()
            });
            (group, pipeline_layout)
        };
        let (group, writes) = binds(2, false);
        let (reading, reads) = binds(6, true);
        let descriptor = wgpu::ShaderModuleDescriptor {
            label: Some("matter"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        };
        let checks = wgpu::ShaderRuntimeChecks { force_loop_bounding: false, ..Default::default() };
        // SAFETY: every loop in the solver counts up to a constant or to the body count, so each
        // ends without the bound this leaves out. Bounds checks stay on.
        let module = unsafe { device.create_shader_module_trusted(descriptor, checks) };
        let pass_with = |layout: &wgpu::PipelineLayout, name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(layout),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let pass = |name| pass_with(&writes, name);
        let passes = Passes {
            clear: pass("clear"),
            scatter: pass("scatter"),
            grid: pass("move_grid"),
            particles: pass_with(&reads, "move_particles"),
            shift: pass("shift_box"),
            buried: pass("drop_buried"),
            clear_picture: pass("clear_picture"),
            picture: pass("draw_picture"),
            pack: pass("pack_picture"),
            make_air: pass_with(&reads, "make_air"),
            move_air: pass_with(&reads, "move_air"),
            shift_air: pass("shift_air"),
            clear_beads: pass("clear_beads"),
            draw_air: pass("draw_air"),
            unmark: pass("unmark"),
            mark: pass("mark"),
            mark_air: pass("mark_air"),
            list: pass("list_blocks"),
        };
        Self { substep: SUBSTEP, open: false, next: 0, elastic: Vec::new(), dims, capacity, count: 0, walls, params, particles, wall_bits, packed, airs, beads, blocks, indirect, frame: 0.0.into(), time: 0.0.into(), seed: 0.into(), bodies, group, reading, passes }
    }

    pub fn count(&self) -> u32 {
        self.count
    }
    /// Forget every particle and all air.
    pub fn clear(&mut self, encoder: &mut wgpu::CommandEncoder) {
        (self.count, self.next) = (0, 0);
        self.elastic.clear();
        encoder.clear_buffer(&self.airs, 0, None);
    }
    pub fn particles(&self) -> &wgpu::Buffer {
        &self.particles
    }
    /// One `u32` per cell, as bytes: water, lava, slime, foam or heat; 127.5 is a full cell.
    pub fn picture(&self) -> &wgpu::Buffer {
        &self.packed
    }
    /// One `u32` per cell: one of its bubbles or drops, from the top bit: chance (6 bits), radius
    /// in half cells (6 bits), place in the cell (three times 6 bits) and the [`Air`] kind (2 bits).
    pub fn beads(&self) -> &wgpu::Buffer {
        &self.beads
    }
    /// How many 4 x 4 x 4 blocks of cells the box has: x fastest, then y, rounded up.
    pub fn block_count(&self) -> u32 {
        self.dims.map(|d| d.div_ceil(4)).iter().product()
    }
    /// Sixteen bytes, then one `u32` per block: nonzero where there may be something to draw.
    pub fn blocks(&self) -> &wgpu::Buffer {
        &self.blocks
    }
    /// Sixteen bytes, then [`AIRS`] of [`Air`].
    pub fn airs(&self) -> &wgpu::Buffer {
        &self.airs
    }
    /// Takes effect with [`Self::send_walls`].
    pub fn set_solid(&mut self, c: [u32; 3], solid: bool) {
        assert!((0..3).all(|a| c[a] < self.dims[a]), "{c:?} is outside the box");
        let i = c[0] + self.dims[0] * (c[1] + self.dims[1] * c[2]);
        let bit = 1 << (i % 32);
        let word = &mut self.walls[(i / 32) as usize];
        if solid { *word |= bit } else { *word &= !bit }
    }
    pub fn is_solid(&self, c: [u32; 3]) -> bool {
        if (0..3).any(|a| c[a] == 0 || c[a] + 1 >= self.dims[a]) {
            return true;
        }
        let i = c[0] + self.dims[0] * (c[1] + self.dims[1] * c[2]);
        self.walls[(i / 32) as usize] >> (i % 32) & 1 == 1
    }
    pub fn send_walls(&self, queue: &wgpu::Queue) {
        queue.write_buffer(&self.wall_bits, 0, bytemuck::cast_slice(&self.walls));
    }
    /// Replaces the bodies of the last call; those past [`BODIES`] are left out.
    pub fn send_bodies(&self, queue: &wgpu::Queue, bodies: &[Body]) {
        let bodies = &bodies[..bodies.len().min(BODIES)];
        let mut bytes = bytemuck::bytes_of(&[bodies.len() as u32, 0, 0, 0]).to_vec();
        for b in bodies {
            for v in [b.low, b.high, b.vel] {
                bytes.extend_from_slice(bytemuck::bytes_of(&[v[0], v[1], v[2], 0.0]));
            }
        }
        queue.write_buffer(&self.bodies, 0, &bytes);
    }
    /// Fill the free cells of `from..to`. When every place is taken the oldest particles give
    /// way, so there is always liquid to pour. Returns how many were poured.
    pub fn pour(&mut self, queue: &wgpu::Queue, kind: Kind, from: [u32; 3], to: [u32; 3], vel: [f32; 3]) -> u32 {
        const SPOTS: [[f32; 3]; PER_CELL as usize] =
            [[0.25, 0.25, 0.25], [0.75, 0.75, 0.25], [0.75, 0.25, 0.75], [0.25, 0.75, 0.75]];
        let mut new = Vec::new();
        for z in from[2]..to[2] {
            for y in from[1]..to[1] {
                for x in from[0]..to[0] {
                    if !self.is_solid([x, y, z]) {
                        // The darker cube inside a slime block, carried by its own particles.
                        let core = kind == Kind::Slime
                            && [x, y, z].iter().all(|v| (2..6).contains(&((v - 1) % FINE)));
                        new.extend(SPOTS.map(|s| {
                            let at = [x as f32 + s[0], y as f32 + s[1], z as f32 + s[2]];
                            Particle { foam: f32::from(core), ..Particle::new(kind, at, vel) }
                        }));
                    }
                }
            }
        }
        self.put(queue, new, (kind == Kind::Slime).then(|| from.map(|v| v as i32)))
    }
    /// Let `many` particles out, spread evenly over `from..to`. Called every frame with the few
    /// that frame owes, it runs as a tap does: no rows, no slices, no beat.
    pub fn run_out(&mut self, queue: &wgpu::Queue, kind: Kind, from: [f32; 3], to: [f32; 3], vel: [f32; 3], many: u32) -> u32 {
        // Steps that never bunch up, however many are taken (the plastic number's, in 3D).
        const STEP: [f64; 3] = [0.819_172_513_396_164_4, 0.671_043_606_703_789_3, 0.549_700_477_901_970_2];
        let mut new = Vec::with_capacity(many as usize);
        for n in 0..many {
            let turn = f64::from(self.next) + f64::from(n) + 0.5;
            let at: [f32; 3] = std::array::from_fn(|a| from[a] + (to[a] - from[a]) * (turn * STEP[a]).fract() as f32);
            if !self.is_solid(at.map(|v| v.max(0.0) as u32)) {
                new.push(Particle::new(kind, at, vel));
            }
        }
        self.put(queue, new, None)
    }
    /// A flowing source can recycle old liquid but never a live jelly block.
    fn put(&mut self, queue: &wgpu::Queue, input: Vec<Particle>, gel: Option<[i32; 3]>) -> u32 {
        let mut remaining = self.capacity;
        let mut sent = 0;
        let mut claims = Vec::new();
        while remaining > 0 && sent < input.len() {
            let start = self.next;
            let mut len = remaining.min(self.capacity - start);
            let mut occupied = false;
            for &(lo, hi, _) in &self.elastic {
                if lo > start { len = len.min(lo - start); }
                if lo <= start && start < hi { len = len.min(hi - start); occupied = true; break; }
            }
            if !occupied {
                len = len.min((input.len() - sent) as u32);
                let end = sent + len as usize;
                queue.write_buffer(&self.particles, u64::from(start) * size_of::<Particle>() as u64, bytemuck::cast_slice(&input[sent..end]));
                self.count = self.count.max(start + len);
                if let Some(cell) = gel { claims.push((start, start + len, cell)); }
                sent = end;
            }
            remaining -= len;
            self.next = (start + len) % self.capacity;
        }
        self.elastic.extend(claims);
        sent as u32
    }
    pub fn release_gel(&mut self, queue: &wgpu::Queue, first: [u32; 3]) {
        self.elastic.retain(|&(lo, hi, cell)| {
            if cell != first.map(|x|x as i32) { return true; }
            queue.write_buffer(&self.particles, u64::from(lo) * size_of::<Particle>() as u64,
                &vec![0; (hi-lo) as usize * size_of::<Particle>()]);
            false
        });
    }
    pub fn move_homes(&mut self, by: [i32; 3]) {
        let dims = self.dims;
        self.elastic.retain_mut(|(_, _, cell)| {
            for a in 0..3 { cell[a] -= by[a]; }
            (0..3).all(|a|cell[a] >= 1 && cell[a] < dims[a] as i32 - 1)
        });
    }
    fn send_params(&self, queue: &wgpu::Queue, shift: [i32; 3], dt: f32) {
        let params = Params {
            dims: self.dims, count: self.count, shift, dt,
            gravity: -9.81 * FINE as f32, rest: PER_CELL as f32, frame: self.frame.get(), seed: self.seed.get(), open: u32::from(self.open), time: self.time.get(), pad: [0; 2],
        };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
    }
    fn run(&self, encoder: &mut wgpu::CommandEncoder, work: &[(&wgpu::ComputePipeline, Over)]) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("matter"), timestamp_writes: None,
        });
        for (pipeline, over) in work {
            let p = &self.passes;
            let reads = [&p.particles, &p.make_air, &p.move_air].iter().any(|r| std::ptr::eq(*r, *pipeline));
            pass.set_bind_group(0, if reads { &self.reading } else { &self.group }, &[]);
            pass.set_pipeline(pipeline);
            match over {
                Over::Items(n) => pass.dispatch_workgroups(n.div_ceil(64), 1, 1),
                Over::Blocks => pass.dispatch_workgroups_indirect(&self.indirect, 0),
            }
        }
    }
    /// Record `steps` substeps and the picture of the result. Submit before calling again: the
    /// parameters are written to the queue.
    pub fn step(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, steps: u32) {
        self.frame.set(steps as f32 * self.substep);
        // An hour is a whole number of nothing in particular, but keeps the sines exact.
        self.time.set((self.time.get() + self.frame.get()) % 3600.0);
        self.seed.set(self.seed.get().wrapping_add(1));
        self.send_params(queue, [0; 3], self.substep);
        let p = &self.passes;
        let (count, airs) = (Over::Items(self.count), Over::Items(AIRS));
        let mut left = steps;
        while left > 0 {
            self.list_blocks(encoder);
            let now = left.min(SERVES);
            left -= now;
            let step = [(&p.clear, Over::Blocks), (&p.scatter, count), (&p.grid, Over::Blocks), (&p.particles, count)];
            self.run(encoder, &step.repeat(now as usize));
        }
        self.list_blocks(encoder);
        self.run(
            encoder,
            &[
                (&p.make_air, count), (&p.move_air, airs), (&p.clear_beads, Over::Blocks),
                (&p.clear_picture, Over::Blocks), (&p.picture, count), (&p.draw_air, airs),
                (&p.pack, Over::Blocks),
            ],
        );
    }
    /// Find the blocks in use and size the dispatches over them.
    fn list_blocks(&self, encoder: &mut wgpu::CommandEncoder) {
        let p = &self.passes;
        let all = Over::Items(self.block_count());
        self.run(encoder, &[(&p.unmark, all), (&p.mark, Over::Items(self.count)), (&p.mark_air, Over::Items(AIRS)), (&p.list, all)]);
        encoder.copy_buffer_to_buffer(&self.blocks, 0, &self.indirect, 0, 12);
    }
    /// Move the box by whole cells and drop what is left outside. Submit before stepping.
    pub fn shift(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, by: [i32; 3]) {
        self.send_params(queue, by, self.substep);
        self.run(encoder, &[(&self.passes.shift, Over::Items(self.count)), (&self.passes.shift_air, Over::Items(AIRS))]);
    }
    /// After new walls were sent: drop the liquid inside them.
    pub fn drop_buried(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder) {
        self.send_params(queue, [0; 3], self.substep);
        self.run(encoder, &[(&self.passes.buried, Over::Items(self.count))]);
    }
}
