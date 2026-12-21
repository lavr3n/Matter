//! What the simulated liquid hears of the world each client tick (`horizon_client_render::matter`):
//! liquid and slime the player places near them, the blocks round it, and who wades in it. Only
//! the look changes. Liquid that was there before is left to the mesher.
use super::*;
use horizon_client_render::matter::{self, BLOCKS, Kind, Tick};
use horizon_world::registry::BlockStateId;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// How far from the player's feet a poured liquid or a placed slime block is noticed.
const REACH: [i32; 3] = [14, 14, 14];
const SEEN: [i32; 3] = [REACH[0] * 2 + 1, REACH[1] * 2 + 1, REACH[2] * 2 + 1];
/// The liquid's box stays where it is until the player is this far from its middle.
const LEAVE: f64 = 30.0;
/// Ticks liquid stays after its last source was taken away: ten minutes. Taking the source back
/// with a bucket takes the source, not what has already run out of it.
const STAYS: u32 = 12_000;
/// No block has this state.
const UNSEEN: u32 = u32::MAX;

#[derive(Default)]
struct Side {
    /// The blocks round the player as last seen, and the lowest of them.
    from: [i32; 3],
    known: Vec<u32>,
    /// The box's lowest block and its blocks, while there is liquid.
    active: bool,
    origin: [i32; 3],
    held: Vec<u32>,
    /// What was placed, and for how many ticks it has been there.
    placed: HashMap<[i32; 3], (Kind, u32)>,
    hidden: HashSet<[i32; 3]>,
    bodies: HashMap<u32, [f64; 3]>,
    /// Ticks since there was a source or a slime block.
    alone: u32,
}
/// Blocks of a box in order, x fastest, then z.
fn each(size: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (0..size[1]).flat_map(move |y| (0..size[2]).flat_map(move |z| (0..size[0]).map(move |x| [x, y, z])))
}
fn place(size: [i32; 3], b: [i32; 3]) -> Option<usize> {
    (0..3).all(|a| (0..size[a]).contains(&b[a])).then(|| (b[0] + size[0] * (b[2] + size[2] * b[1])) as usize)
}
fn minus(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
/// One window, one player's view: the integrated server's own `Game` never ticks this.
static SIDE: Mutex<Option<Side>> = Mutex::new(None);

impl Game<'_> {
    fn matter_kind(&self, state: u32) -> Option<Kind> {
        use horizon_world::fluid::FluidKind;
        let facts = self.res.facts().get(BlockStateId(state));
        if &*facts.name == "minecraft:slime_block" {
            return Some(Kind::Slime);
        }
        // A waterlogged stair or fence is still a collision shape, not an emitter.
        if !matches!(&*facts.name, "minecraft:water" | "minecraft:lava") { return None; }
        let fluid = self.res.behaviours().facts(BlockStateId(state)).fluid;
        // Spreading neighbours must never become independent infinite taps.
        if !fluid.is_source() { return None; }
        match fluid.kind() {
            FluidKind::Water => Some(Kind::Water),
            FluidKind::Lava => Some(Kind::Lava),
            _ => None,
        }
    }
    fn matter_flows(&self, state: u32) -> bool {
        use horizon_world::fluid::FluidKind;
        self.res.behaviours().facts(BlockStateId(state)).fluid.kind() != FluidKind::Empty
    }
    /// The boxes the liquid meets in `at`.
    fn matter_boxes(&self, side: &Side, at: [i32; 3], state: u32) -> Vec<[f64; 6]> {
        if side.hidden.contains(&at) {
            return Vec::new();
        }
        if self.matter_flows(state) && matches!(&*self.res.facts().get(BlockStateId(state)).name, "minecraft:water" | "minecraft:lava") {
            return vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        }
        self.block_collision(at)
    }

    fn matter_stop(&mut self, side: &mut Side) {
        if !side.active {
            return;
        }
        side.active = false;
        side.placed.clear();
        matter::hide(HashSet::new());
        for p in std::mem::take(&mut side.hidden) {
            self.world.mark_block_dirty(p[0], p[1], p[2]);
        }
        matter::tell(Tick { reset: true, ..Tick::default() });
    }

    /// Shows again what was hidden the moment it changed and turned out not to be the liquid's.
    fn matter_show(&mut self, side: &Side, early: Vec<[i32; 3]>) {
        if early.is_empty() {
            return;
        }
        matter::hide(side.hidden.clone());
        for p in early {
            self.world.mark_block_dirty(p[0], p[1], p[2]);
        }
    }

    /// After the tick's own work.
    pub(in crate::game) fn matter_tick(&mut self) {
        let mut kept = SIDE.lock().unwrap_or_else(|e| e.into_inner());
        let side = kept.get_or_insert_with(Side::default);
        if matter::take_restart() && side.active {
            // The replacement GPU buffers need the old walls, sources and gel homes again.
            side.held.fill(UNSEEN);
            for (_, age) in side.placed.values_mut() { *age = 0; }
            matter::tell(Tick { reset: true, ..Tick::default() });
        }
        let Some(bounds) = self.player.as_ref().filter(|_| self.title.is_none()).map(|p| p.bounds()) else {
            self.matter_stop(side);
            side.known.clear();
            matter::unwatch();
            return;
        };
        let (low, high) = (bounds.min_position(), bounds.max_position());
        let feet = [(low.x + high.x) / 2.0, low.y, (low.z + high.z) / 2.0];
        let block = |a: [i32; 3], b: [i32; 3]| -> [i32; 3] { std::array::from_fn(|i| a[i] + b[i]) };

        // What appeared round the player since the last tick.
        let from = minus(feet.map(|v| v.floor() as i32), REACH);
        let mut now = Vec::with_capacity(SEEN.iter().product::<i32>() as usize);
        let mut poured = Vec::new();
        for b in each(SEEN) {
            let at = block(from, b);
            let state = self.world.block(at[0], at[1], at[2]).0;
            let before = place(SEEN, minus(at, side.from)).and_then(|i| side.known.get(i)).copied().unwrap_or(UNSEEN);
            now.push(state);
            if state != before && before != UNSEEN && !side.placed.contains_key(&at)
                // Air that became a source: a bucket, a placed block, a dispenser.
                && let Some(kind) = self.matter_kind(state)
                && (kind == Kind::Slime || !self.matter_flows(before))
                && self.matter_kind(before) != Some(kind)
            {
                poured.push((at, kind));
            }
        }
        (side.from, side.known) = (from, now);
        matter::watch(from, SEEN, side.known.clone(), || {
            let states = self.pack.assets.registry.len() as u32;
            (0..states).map(|s| matches!(&*self.res.facts().get(BlockStateId(s)).name,
                "minecraft:water" | "minecraft:lava" | "minecraft:slime_block")).collect()
        });
        let early = matter::take_early();

        let middle = |o: [i32; 3]| -> [f64; 3] { std::array::from_fn(|a| f64::from(o[a]) + f64::from(BLOCKS[a]) / 2.0) };
        if side.active {
            let m = middle(side.origin);
            let far = (0..3).map(|a| (m[a] - feet[a]).powi(2)).sum::<f64>().sqrt() > LEAVE;
            side.alone = if side.placed.is_empty() && side.hidden.is_empty() { side.alone + u32::from(!self.pause) } else { 0 };
            if far || side.alone > STAYS {
                self.matter_stop(side);
            }
        }
        let starts = !side.active && !poured.is_empty();
        let mut tick = Tick { paused: self.pause, ..Tick::default() };
        if let Some(&(at, _)) = poured.first() {
            // Round the first of it, with more room below than above; later ones pull the box over.
            let around = minus(at, [BLOCKS[0] / 2, BLOCKS[1] * 3 / 4, BLOCKS[2] / 2]);
            if starts {
                side.origin = around;
                side.held = vec![UNSEEN; BLOCKS.iter().product::<i32>() as usize];
                side.active = true;
                side.alone = 0;
                side.bodies.clear();
            } else {
                for a in 0..3 {
                    let b = at[a] - side.origin[a];
                    if !(2..BLOCKS[a] - 2).contains(&b) {
                        side.origin[a] = around[a];
                        side.held.fill(UNSEEN);
                    }
                }
            }
        }
        if !side.active {
            self.matter_show(side, early);
            return;
        }
        let origin = side.origin;
        tick.origin = origin;
        let inside = |p: [i32; 3]| place(BLOCKS, minus(p, origin)).is_some();
        let mut redraw: Vec<[i32; 3]> = Vec::new();
        // What the box left behind looks as the game draws it again.
        side.placed.retain(|p, _| inside(*p));
        side.hidden.retain(|p| inside(*p) || { redraw.push(*p); false });
        for (at, kind) in poured.into_iter().filter(|(at, _)| inside(*at)) {
            side.placed.insert(at, (kind, 0));
            if side.hidden.insert(at) {
                redraw.push(at);
            }
        }

        let mut changed = Vec::new();
        // Do not leave stale collision boxes after changing the simulation origin.
        for (i, b) in each(BLOCKS).enumerate() {
            let at = block(origin, b);
            let state = self.world.block(at[0], at[1], at[2]).0;
            let before = std::mem::replace(&mut side.held[i], state);
            if before == state {
                continue;
            }
            changed.push((at, state));
            if let Some(&(kind, _)) = side.placed.get(&at)
                && self.matter_kind(state) != Some(kind)
            {
                side.placed.remove(&at);
                if kind == Kind::Slime {
                    tick.digs.push(at);
                }
            }
            let flows = self.matter_flows(state) && matches!(&*self.res.facts().get(BlockStateId(state)).name, "minecraft:water" | "minecraft:lava");
            // What runs from a placed source is drawn by the simulation; a lake's own is not.
            let ours = || side.placed.iter().any(|(p, (k, _))| *k != Kind::Slime &&
                &*self.res.facts().get(BlockStateId(state)).name == (if *k == Kind::Water { "minecraft:water" } else { "minecraft:lava" }) && p[1] >= at[1] && (p[0] - at[0]).abs() + (p[2] - at[2]).abs() <= 9);
            let flips = if side.placed.contains_key(&at) || (before != UNSEEN && flows && !self.matter_flows(before) && ours()) {
                side.hidden.insert(at)
            } else {
                !flows && side.hidden.remove(&at)
            };
            if flips {
                redraw.push(at);
            }
        }
        for (at, (kind, age)) in &mut side.placed {
            if *age == 0 {
                // A block takes the place of the liquid it is put in; both in one place would burst.
                tick.digs.push(*at);
                tick.pours.push((*kind, *at));
            }
            if *kind != Kind::Slime {
                tick.sources.push((*kind, *at));
            }
            *age = age.saturating_add(1);
        }
        redraw.extend(early.into_iter().filter(|p| !side.hidden.contains(p)));
        if !redraw.is_empty() {
            matter::hide(side.hidden.clone());
            for p in &redraw {
                self.world.mark_block_dirty(p[0], p[1], p[2]);
            }
        }
        tick.blocks = changed.into_iter().map(|(p, s)| (p, self.matter_boxes(side, p, s))).collect();

        let near = |b: &[[f64; 3]; 2]| (0..3).all(|a| b[1][a] > f64::from(origin[a]) && b[0][a] < f64::from(origin[a] + BLOCKS[a]));
        let mut seen = HashMap::new();
        let mut add = |id: u32, b: [[f64; 3]; 2]| {
            if near(&b) && !seen.contains_key(&id) {
                let vel = side.bodies.get(&id).map_or([0.0; 3], |old| std::array::from_fn(|a| (b[0][a] - old[a]) * 20.0));
                seen.insert(id, b[0]);
                tick.bodies.push((b, vel));
            }
        };
        add(u32::MAX, [[low.x, low.y, low.z], [high.x, high.y, high.z]]);
        self.for_each_debug_hitbox(1.0, |id, projectile, part_of, shape| {
            if !projectile && part_of.is_none() && shape.living {
                add(id, shape.bounds);
            }
        });
        side.bodies = seen;
        matter::tell(tick);
    }
}
