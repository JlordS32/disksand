use std::f32::consts::TAU;

pub const WIDTH: usize = 600;
pub const HEIGHT: usize = 300;
const GRAINS: f64 = 60_000.0;
const MIN_GRAINS: usize = 60;
const POUR_STEPS: usize = 900;
const HEAT: u8 = 120;
const FUSE: u32 = 110;
const GIVE_UP: u32 = 1700;
const PUSH_RADIUS: f32 = 11.0;
const GRAVITY: f32 = 0.09;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Fire,
    Acid,
    Dynamite,
    Hole,
    Worm,
}

pub const TOOLS: [Tool; 5] = [Tool::Fire, Tool::Acid, Tool::Dynamite, Tool::Hole, Tool::Worm];

#[derive(Clone, Copy)]
pub struct Doom {
    pub tool: Tool,
    pub x: f32,
    pub y: f32,
    pub age: u32,
}

pub struct Pile {
    pub left: usize,
    pub width: usize,
    pub grains: usize,
    pub doom: Option<Doom>,
    pub gone: bool,
    waiting: usize,
}

#[derive(Clone, Copy)]
pub struct Flying {
    pub x: f32,
    pub y: f32,
    pub pile: u8,
    pub life: u16,
    vx: f32,
    vy: f32,
    path: Path,
}

#[derive(Clone, Copy, PartialEq)]
enum Path {
    Lands,
    Dies,
    Orbits,
}

pub struct Worm {
    pub body: Vec<(f32, f32)>,
    pub radius: f32,
    pile: usize,
    heading: f32,
    target: Option<(f32, f32)>,
    hunting: u32,
    leaving: bool,
}

pub struct Sand {
    cells: Vec<u8>,
    heat: Vec<u8>,
    before: Vec<u8>,
    pub piles: Vec<Pile>,
    pub flying: Vec<Flying>,
    pub worms: Vec<Worm>,
    pub quake: f32,
    pub booms: u32,
    moved: bool,
    random: u32,
}

impl Sand {
    pub fn new(sizes: &[u64]) -> Self {
        let grains = grains_for(sizes);
        let roots: Vec<f64> = grains.iter().map(|&n| (n as f64).sqrt()).collect();
        let scale = WIDTH as f64 / roots.iter().sum::<f64>().max(1.0);
        let mut edge = 0.0;
        let piles = grains
            .iter()
            .zip(&roots)
            .map(|(&grains, root)| {
                let left = (edge as usize).min(WIDTH - 1);
                edge += root * scale;
                let width = (edge as usize).clamp(left + 1, WIDTH) - left;
                Pile { left, width, grains, waiting: grains, doom: None, gone: false }
            })
            .collect();
        Sand {
            cells: vec![0; WIDTH * HEIGHT],
            heat: vec![0; WIDTH * HEIGHT],
            before: vec![0; WIDTH * HEIGHT],
            piles,
            flying: Vec::new(),
            worms: Vec::new(),
            quake: 0.0,
            booms: 0,
            moved: true,
            random: 0x9E37_79B9,
        }
    }

    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    pub fn heat(&self) -> &[u8] {
        &self.heat
    }

    pub fn pile_at(&self, x: usize, y: usize) -> Option<usize> {
        self.cells[y * WIDTH + x].checked_sub(1).map(usize::from)
    }

    pub fn pouring(&self) -> bool {
        self.piles.iter().any(|pile| pile.waiting > 0)
    }

    pub fn doomed(&self, tool: Tool) -> bool {
        self.piles.iter().any(|pile| pile.doom.is_some_and(|doom| doom.tool == tool))
    }

    pub fn busy(&self) -> bool {
        self.moved
            || self.pouring()
            || !self.flying.is_empty()
            || !self.worms.is_empty()
            || self.piles.iter().any(|pile| pile.doom.is_some())
    }

    pub fn destroy(&mut self, pile: usize, tool: Tool, x: usize, y: usize) {
        let doomed = &mut self.piles[pile];
        doomed.waiting = 0;
        doomed.doom = Some(Doom { tool, x: x as f32, y: y as f32, age: 0 });
        if tool == Tool::Worm {
            let radius = ((doomed.grains as f32).sqrt() / 8.0).clamp(4.0, 28.0);
            let from_left = x < WIDTH / 2;
            let start = if from_left { -radius * 2.0 } else { WIDTH as f32 + radius * 2.0 };
            let heading = if from_left { 0.0 } else { TAU / 2.0 };
            let body = vec![(start, HEIGHT as f32 * 0.7)];
            self.worms.push(Worm { body, radius, pile, heading, target: None, hunting: 0, leaving: false });
        }
    }

    /// Pours a destroyed pile back in after an undo.
    pub fn refill(&mut self, pile: usize) {
        self.clear(pile);
        self.worms.retain(|worm| worm.pile != pile);
        let id = pile as u8 + 1;
        self.flying.retain(|grain| grain.pile != id);
        let pile = &mut self.piles[pile];
        pile.waiting = pile.grains;
        pile.doom = None;
        pile.gone = false;
    }

    /// Throws the grains around a point, like a hand going through the sand.
    pub fn push(&mut self, x: f32, y: f32, dx: f32, dy: f32) {
        for at in self.circle(x, y, PUSH_RADIUS) {
            if self.cells[at] != 0 && self.heat[at] == 0 && self.chance() < 0.4 {
                let (vx, vy) = (dx * 0.35 + self.spread(0.6), dy * 0.35 - 0.3 + self.spread(0.6));
                self.throw(at, vx, vy, Path::Lands);
            }
        }
    }

    pub fn shake(&mut self, dx: f32, dy: f32) {
        let strength = dx.hypot(dy).min(6.0);
        if strength < 0.2 {
            return;
        }
        for x in 0..WIDTH {
            let Some(top) = (0..HEIGHT).find(|y| self.cells[y * WIDTH + x] != 0) else { continue };
            for y in top..(top + (strength * 3.0) as usize).min(HEIGHT) {
                let at = y * WIDTH + x;
                if self.cells[at] != 0 && self.heat[at] == 0 && self.chance() < 0.5 {
                    let vx = dx.clamp(-4.0, 4.0) * self.chance() + self.spread(0.5);
                    let vy = -strength * (0.2 + self.chance() * 0.5);
                    self.throw(at, vx, vy, Path::Lands);
                }
            }
        }
    }

    pub fn step(&mut self) {
        self.quake *= 0.97;
        self.moved = false;
        self.pour();
        self.fall();
        if self.piles.iter().any(|pile| pile.doom.is_some()) {
            self.destroy_doomed();
        }
        self.move_worms();
        self.fly();
    }

    fn pour(&mut self) {
        for index in 0..self.piles.len() {
            let Pile { left, width, waiting, grains, .. } = self.piles[index];
            if waiting == 0 {
                continue;
            }
            let count = (grains as f32 / POUR_STEPS as f32 + self.chance()) as usize;
            for _ in 0..count.min(waiting) {
                // Two rolls make the middle likelier than the edges, so the pile grows as a cone.
                let x = (left + (self.below(width) + self.below(width)) / 2).min(WIDTH - 1);
                if self.cells[x] == 0 {
                    self.cells[x] = index as u8 + 1;
                    self.piles[index].waiting -= 1;
                }
            }
        }
    }

    fn fall(&mut self) {
        for y in (0..HEIGHT - 1).rev() {
            let leftwards = self.next() & 1 == 0;
            for i in 0..WIDTH {
                let x = if leftwards { WIDTH - 1 - i } else { i };
                let from = y * WIDTH + x;
                if self.cells[from] == 0 {
                    continue;
                }
                let below = from + WIDTH;
                if self.cells[below] == 0 {
                    self.shift(from, below);
                    continue;
                }
                let left = x > 0 && self.cells[below - 1] == 0 && self.cells[from - 1] == 0;
                let right = x + 1 < WIDTH && self.cells[below + 1] == 0 && self.cells[from + 1] == 0;
                match (left, right) {
                    (true, true) if self.next() & 1 == 0 => self.shift(from, below - 1),
                    (_, true) => self.shift(from, below + 1),
                    (true, false) => self.shift(from, below - 1),
                    (false, false) => {}
                }
            }
        }
    }

    fn shift(&mut self, from: usize, to: usize) {
        self.cells.swap(from, to);
        self.heat.swap(from, to);
        self.moved = true;
    }

    fn destroy_doomed(&mut self) {
        let burning = self.doomed(Tool::Fire) || self.doomed(Tool::Acid);
        if burning {
            self.before.copy_from_slice(&self.heat);
        }
        for index in 0..self.piles.len() {
            let Some(doom) = &mut self.piles[index].doom else { continue };
            doom.age += 1;
            let doom = *doom;
            match doom.tool {
                Tool::Fire | Tool::Acid => self.burn(index, doom),
                Tool::Dynamite => self.explode(index, doom),
                Tool::Hole => self.swallow(index, doom),
                Tool::Worm => {}
            }
            let id = index as u8 + 1;
            if doom.age > GIVE_UP {
                self.clear(index);
            }
            let eaten_first = !self.worms.iter().any(|worm| worm.pile == index);
            let in_air = self.flying.iter().any(|grain| grain.pile == id);
            if doom.age > FUSE && eaten_first && !in_air && !self.cells.contains(&id) {
                self.piles[index].doom = None;
                self.piles[index].gone = true;
            }
        }
    }

    fn burn(&mut self, pile: usize, doom: Doom) {
        let id = pile as u8 + 1;
        let acid = doom.tool == Tool::Acid;
        if doom.age == 1 && !acid {
            let start = doom.y as usize * WIDTH + doom.x as usize;
            if self.cells[start] == id {
                self.heat[start] = HEAT;
            }
        }
        let late = doom.age > 450;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = y * WIDTH + x;
                if self.cells[at] != id {
                    continue;
                }
                if self.before[at] > 0 {
                    self.heat[at] = self.heat[at].saturating_sub(if acid { 3 } else { 1 });
                    if self.heat[at] == 0 {
                        self.cells[at] = 0;
                        self.moved = true;
                        if self.chance() < 0.02 {
                            self.spark(x as f32, y as f32, pile);
                        }
                    }
                    continue;
                }
                let above = y > 0 && self.before[at - WIDTH] > 0;
                let beside = (x > 0 && self.before[at - 1] > 0) || (x + 1 < WIDTH && self.before[at + 1] > 0);
                let below = y + 1 < HEIGHT && self.before[at + WIDTH] > 0;
                let open = y > 0 && self.cells[at - WIDTH] == 0;
                let chance = match (acid, above, beside, below) {
                    (true, true, ..) => 0.2,
                    (true, _, true, _) => 0.05,
                    (true, ..) if open => 0.03,
                    (false, true, ..) | (false, _, true, _) | (false, _, _, true) => 0.07,
                    _ if late => 0.01,
                    _ => 0.00001,
                };
                if self.chance() < chance {
                    self.heat[at] = HEAT;
                }
            }
        }
        if acid && doom.age < 150 {
            let Pile { left, width, .. } = self.piles[pile];
            for _ in 0..(width / 12).max(1) {
                let x = (left + self.below(width)) as f32;
                self.flying.push(Flying { x, y: 0.0, vx: 0.0, vy: 2.0, pile: id, life: 90, path: Path::Dies });
            }
        }
    }

    fn explode(&mut self, pile: usize, doom: Doom) {
        let Some(age) = doom.age.checked_sub(FUSE) else { return };
        if age == 0 {
            self.quake = 1.0;
            self.booms += 1;
        }
        let id = pile as u8 + 1;
        let radius = age as f32 * 9.0;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = y * WIDTH + x;
                let cell = self.cells[at];
                let (dx, dy) = (x as f32 - doom.x, y as f32 - doom.y);
                let distance = dx.hypot(dy).max(1.0);
                if cell == 0 || distance > radius {
                    continue;
                }
                let doomed = cell == id;
                let bystander = !doomed && distance < 70.0 && age < 10 && self.chance() < 0.25;
                if doomed || bystander {
                    let speed = (6.0 - distance / 60.0).max(1.5) * (0.4 + self.chance() * 0.8);
                    let (vx, vy) = (dx / distance * speed, dy / distance * speed - 2.0);
                    self.throw(at, vx, vy, if doomed { Path::Dies } else { Path::Lands });
                }
            }
        }
    }

    fn swallow(&mut self, pile: usize, doom: Doom) {
        let id = pile as u8 + 1;
        let reach = doom.age as f32 * 1.2;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = y * WIDTH + x;
                if self.cells[at] != id {
                    continue;
                }
                let (dx, dy) = (x as f32 - doom.x, y as f32 - doom.y);
                let distance = dx.hypot(dy).max(1.0);
                if distance < reach && self.chance() < 0.014 {
                    self.throw(at, -dy / distance * 2.0, dx / distance * 2.0, Path::Orbits);
                }
            }
        }
    }

    fn move_worms(&mut self) {
        let mut worms = std::mem::take(&mut self.worms);
        for worm in &mut worms {
            self.move_worm(worm);
        }
        worms.retain(|worm| {
            let &(x, y) = worm.body.last().unwrap();
            let margin = worm.radius * 3.0;
            !worm.leaving || (x > -margin && x < WIDTH as f32 + margin && y < HEIGHT as f32 + margin)
        });
        worms.append(&mut self.worms);
        self.worms = worms;
    }

    fn move_worm(&mut self, worm: &mut Worm) {
        let id = worm.pile as u8 + 1;
        let (x, y) = worm.body[0];
        let reached = worm.target.is_none_or(|(tx, ty)| (tx - x).hypot(ty - y) < worm.radius);
        if reached && !worm.leaving {
            let start = self.below(self.cells.len());
            let found = (0..self.cells.len()).map(|i| (start + i) % self.cells.len()).find(|&at| self.cells[at] == id);
            worm.target = found.map(|at| ((at % WIDTH) as f32, (at / WIDTH) as f32));
            worm.leaving = found.is_none();
            worm.hunting = 0;
        }
        let away = (if x < WIDTH as f32 / 2.0 { -200.0 } else { WIDTH as f32 + 200.0 }, HEIGHT as f32 * 0.6);
        let (tx, ty) = worm.target.unwrap_or(away);
        let wanted = (ty - y).atan2(tx - x);
        let turn = (wanted - worm.heading + TAU * 1.5).rem_euclid(TAU) - TAU / 2.0;
        // It turns tighter the longer it hunts, or it could circle its food forever.
        worm.hunting += 1;
        let agility = 0.12 + worm.hunting.saturating_sub(60) as f32 * 0.004;
        worm.heading += turn.clamp(-agility, agility);
        let speed = 1.6 + worm.radius * 0.05;
        let head = (x + worm.heading.cos() * speed, y + worm.heading.sin() * speed);
        worm.body.insert(0, head);
        worm.body.truncate((worm.radius * 7.0 / speed) as usize + 12);
        for at in self.circle(head.0, head.1, worm.radius) {
            if self.cells[at] == id {
                self.cells[at] = 0;
                self.moved = true;
                if self.chance() < 0.03 {
                    self.spark((at % WIDTH) as f32, (at / WIDTH) as f32, worm.pile);
                }
            }
        }
    }

    fn spark(&mut self, x: f32, y: f32, pile: usize) {
        let (vx, vy) = (self.spread(0.8), -1.2 - self.chance());
        self.flying.push(Flying { x, y, vx, vy, pile: pile as u8 + 1, life: 70, path: Path::Dies });
    }

    fn throw(&mut self, at: usize, vx: f32, vy: f32, path: Path) {
        let life = if path == Path::Dies { 60 + self.below(120) as u16 } else { 600 };
        let (x, y) = ((at % WIDTH) as f32, (at / WIDTH) as f32);
        self.flying.push(Flying { x, y, vx, vy, pile: self.cells[at], life, path });
        self.cells[at] = 0;
        self.heat[at] = 0;
        self.moved = true;
    }

    fn fly(&mut self) {
        let mut flying = std::mem::take(&mut self.flying);
        flying.retain_mut(|grain| self.fly_one(grain));
        flying.append(&mut self.flying);
        self.flying = flying;
    }

    fn fly_one(&mut self, grain: &mut Flying) -> bool {
        grain.life = grain.life.saturating_sub(1);
        if grain.path == Path::Orbits {
            let Some(doom) = self.piles[grain.pile as usize - 1].doom else { return false };
            let (dx, dy) = (doom.x - grain.x, doom.y - grain.y);
            let distance = dx.hypot(dy).max(1.0);
            grain.vx = grain.vx * 0.97 + dx / distance * 0.22;
            grain.vy = grain.vy * 0.97 + dy / distance * 0.22;
            grain.x += grain.vx;
            grain.y += grain.vy;
            return grain.life > 0 && distance > 6.0;
        }
        grain.vy += GRAVITY;
        let (x, y) = (grain.x + grain.vx, grain.y + grain.vy);
        if x < 0.0 || x >= WIDTH as f32 {
            grain.vx = -grain.vx * 0.5;
            return true;
        }
        let grounded = y >= HEIGHT as f32;
        let hit = grounded || (y >= 0.0 && self.cells[y as usize * WIDTH + x as usize] != 0);
        if grain.path == Path::Dies {
            (grain.x, grain.y) = (x, y);
            return grain.life > 0 && !grounded;
        }
        if hit || grain.life == 0 {
            self.land(grain);
            return false;
        }
        (grain.x, grain.y) = (x, y);
        true
    }

    fn land(&mut self, grain: &Flying) {
        let x = (grain.x as usize).min(WIDTH - 1);
        let y = (grain.y.max(0.0) as usize).min(HEIGHT - 1);
        let column = (0..=y).rev().map(|y| y * WIDTH + x).find(|&at| self.cells[at] == 0);
        let place = column.or_else(|| self.cells.iter().position(|&cell| cell == 0));
        if let Some(at) = place {
            self.cells[at] = grain.pile;
            self.moved = true;
        }
    }

    fn clear(&mut self, pile: usize) {
        for at in 0..self.cells.len() {
            if self.cells[at] == pile as u8 + 1 {
                self.cells[at] = 0;
                self.heat[at] = 0;
            }
        }
        self.moved = true;
    }

    fn circle(&self, x: f32, y: f32, radius: f32) -> Vec<usize> {
        let range = |middle: f32, limit: usize| {
            let low = (middle - radius).clamp(0.0, limit as f32) as usize;
            low..((middle + radius + 1.0).clamp(0.0, limit as f32) as usize)
        };
        range(y, HEIGHT)
            .flat_map(|cy| range(x, WIDTH).map(move |cx| (cx, cy)))
            .filter(|&(cx, cy)| (cx as f32 - x).hypot(cy as f32 - y) <= radius)
            .map(|(cx, cy)| cy * WIDTH + cx)
            .collect()
    }

    fn next(&mut self) -> u32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        self.random
    }

    fn chance(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1 << 24) as f32
    }

    fn spread(&mut self, size: f32) -> f32 {
        (self.chance() * 2.0 - 1.0) * size
    }

    fn below(&mut self, limit: usize) -> usize {
        self.next() as usize % limit
    }
}

fn grains_for(sizes: &[u64]) -> Vec<usize> {
    let total = sizes.iter().map(|&bytes| bytes as f64).sum::<f64>().max(1.0);
    sizes
        .iter()
        .map(|&bytes| if bytes == 0 { 0 } else { ((bytes as f64 / total * GRAINS) as usize).max(MIN_GRAINS) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(sand: &Sand, pile: usize) -> usize {
        let id = pile as u8 + 1;
        sand.cells.iter().filter(|&&cell| cell == id).count()
            + sand.flying.iter().filter(|grain| grain.pile == id && grain.path == Path::Lands).count()
    }

    fn settled(sizes: &[u64]) -> Sand {
        let mut sand = Sand::new(sizes);
        run(&mut sand, 6000);
        assert!(!sand.busy(), "the sand should come to rest");
        sand
    }

    fn run(sand: &mut Sand, limit: usize) {
        for _ in 0..limit {
            if !sand.busy() {
                return;
            }
            sand.step();
        }
    }

    #[test]
    fn grains_match_sizes_and_none_are_lost() {
        let sand = settled(&[600, 300, 100]);
        assert_eq!([0, 1, 2].map(|pile| count(&sand, pile)), [36_000, 18_000, 6_000]);
    }

    #[test]
    fn extreme_sizes_still_fit() {
        assert_eq!(count(&settled(&[u64::MAX / 2]), 0), 60_000);
        let sand = settled(&[u64::MAX / 2, 1, 1, 0]);
        assert_eq!(count(&sand, 1), MIN_GRAINS);
        settled(&[]);
    }

    #[test]
    fn every_tool_removes_one_pile_and_spares_the_rest() {
        for tool in TOOLS {
            let mut sand = settled(&[300, 400, 300]);
            sand.destroy(1, tool, 300, HEIGHT - 5);
            run(&mut sand, 9000);
            assert!(!sand.busy(), "{tool:?} should finish");
            assert!(sand.piles[1].gone, "{tool:?} should mark the pile gone");
            assert_eq!([0, 1, 2].map(|pile| count(&sand, pile)), [18_000, 0, 18_000], "{tool:?}");
        }
    }

    #[test]
    fn a_worm_never_circles_food_it_cannot_reach() {
        for sizes in [vec![125, 51, 30, 19, 14, 10, 9, 7, 6], vec![90, 10], vec![5, 95], vec![1, 1, 1]] {
            for pile in 0..sizes.len().min(4) {
                let mut sand = settled(&sizes);
                sand.destroy(pile, Tool::Worm, 0, 0);
                run(&mut sand, 9000);
                assert!(!sand.busy(), "pile {pile} of {sizes:?} should be eaten");
                assert_eq!(count(&sand, pile), 0);
            }
        }
    }

    #[test]
    fn pushing_and_shaking_lose_nothing() {
        let mut sand = settled(&[500, 500]);
        for turn in 0..200 {
            sand.push(300.0, 280.0, 20.0, -15.0);
            if turn % 20 == 0 {
                sand.shake(5.0, 4.0);
            }
            sand.step();
        }
        run(&mut sand, 9000);
        assert_eq!([count(&sand, 0), count(&sand, 1)], [30_000, 30_000]);
    }

    #[test]
    fn undo_pours_the_same_pile_back() {
        for tool in TOOLS {
            let mut sand = settled(&[500, 500]);
            sand.destroy(0, tool, 100, HEIGHT - 5);
            for _ in 0..200 {
                sand.step();
            }
            sand.refill(0);
            run(&mut sand, 9000);
            assert_eq!([count(&sand, 0), count(&sand, 1)], [30_000, 30_000], "{tool:?}");
        }
    }
}
