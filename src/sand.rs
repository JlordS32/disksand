pub const WIDTH: usize = 600;
pub const HEIGHT: usize = 300;
const GRAINS: f64 = 60_000.0;
const MIN_GRAINS: usize = 30;
const POUR_STEPS: usize = 1000;
const FIRE_STEPS: u8 = 120;
const SPREAD_STEPS: u32 = 500;

pub struct Pile {
    pub left: usize,
    pub width: usize,
    waiting: usize,
    per_step: f32,
    burning_for: u32,
}

pub struct Sand {
    cells: Vec<u8>,
    fire: Vec<u8>,
    pub piles: Vec<Pile>,
    random: u32,
}

impl Pile {
    pub fn burning(&self) -> bool {
        self.burning_for > 0
    }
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
            .map(|(&waiting, root)| {
                let left = edge as usize;
                edge += root * scale;
                Pile {
                    left,
                    width: (edge as usize).clamp(left + 1, WIDTH) - left,
                    waiting,
                    per_step: waiting as f32 / POUR_STEPS as f32,
                    burning_for: 0,
                }
            })
            .collect();
        Sand { cells: vec![0; WIDTH * HEIGHT], fire: vec![0; WIDTH * HEIGHT], piles, random: 0x9E37_79B9 }
    }

    pub fn pile_at(&self, x: usize, y: usize) -> Option<usize> {
        self.cells[y * WIDTH + x].checked_sub(1).map(usize::from)
    }

    pub fn fire_at(&self, x: usize, y: usize) -> f32 {
        self.fire[y * WIDTH + x] as f32 / FIRE_STEPS as f32
    }

    pub fn ignite(&mut self, pile: usize, x: usize, y: usize) {
        self.piles[pile].burning_for = 1;
        self.piles[pile].waiting = 0;
        if self.pile_at(x, y) == Some(pile) {
            self.fire[y * WIDTH + x] = FIRE_STEPS;
        }
    }

    pub fn step(&mut self) {
        self.pour();
        self.fall();
        if self.piles.iter().any(Pile::burning) {
            self.burn();
        }
    }

    fn pour(&mut self) {
        for index in 0..self.piles.len() {
            let Pile { left, width, waiting, per_step, .. } = self.piles[index];
            let count = (per_step + self.chance()) as usize;
            for _ in 0..count.min(waiting) {
                let spout = (width / 2).max(1);
                let x = left + width / 4 + self.below(spout);
                let x = x.min(WIDTH - 1);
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
                let can_left = x > 0 && self.cells[below - 1] == 0 && self.cells[from - 1] == 0;
                let can_right = x + 1 < WIDTH && self.cells[below + 1] == 0 && self.cells[from + 1] == 0;
                match (can_left, can_right) {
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
        self.fire.swap(from, to);
    }

    fn burn(&mut self) {
        for pile in self.piles.iter_mut().filter(|pile| pile.burning()) {
            pile.burning_for += 1;
        }
        let before = self.fire.clone();
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = y * WIDTH + x;
                let Some(pile) = self.pile_at(x, y) else { continue };
                if !self.piles[pile].burning() {
                    continue;
                }
                if before[at] > 0 {
                    self.fire[at] -= 1;
                    if self.fire[at] == 0 {
                        self.cells[at] = 0;
                    }
                    continue;
                }
                let near_fire = (x > 0 && before[at - 1] > 0)
                    || (x + 1 < WIDTH && before[at + 1] > 0)
                    || (y > 0 && before[at - WIDTH] > 0)
                    || (y + 1 < HEIGHT && before[at + WIDTH] > 0);
                // Loose grains that no flame can reach catch fire at the end.
                let late = self.piles[pile].burning_for > SPREAD_STEPS;
                let chance = match (near_fire, late) {
                    (true, _) => 0.07,
                    (false, true) => 0.01,
                    (false, false) => 0.00001,
                };
                if self.chance() < chance {
                    self.fire[at] = FIRE_STEPS;
                }
            }
        }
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

    fn below(&mut self, limit: usize) -> usize {
        self.next() as usize % limit
    }
}

fn grains_for(sizes: &[u64]) -> Vec<usize> {
    let total = sizes.iter().sum::<u64>().max(1) as f64;
    sizes
        .iter()
        .map(|&bytes| if bytes == 0 { 0 } else { ((bytes as f64 / total * GRAINS) as usize).max(MIN_GRAINS) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(sand: &Sand, pile: usize) -> usize {
        sand.cells.iter().filter(|&&cell| cell == pile as u8 + 1).count()
    }

    #[test]
    fn grains_match_sizes_and_none_are_lost() {
        let sizes = [600, 300, 100];
        let mut sand = Sand::new(&sizes);
        for _ in 0..3000 {
            sand.step();
        }
        assert_eq!([count(&sand, 0), count(&sand, 1), count(&sand, 2)], [36_000, 18_000, 6_000]);
    }

    #[test]
    fn one_huge_item_still_fits() {
        let mut sand = Sand::new(&[u64::MAX / 4]);
        for _ in 0..4000 {
            sand.step();
        }
        assert_eq!(count(&sand, 0), 60_000);
    }

    #[test]
    fn burning_removes_only_that_pile() {
        let mut sand = Sand::new(&[500, 500]);
        for _ in 0..3000 {
            sand.step();
        }
        sand.ignite(0, 150, HEIGHT - 1);
        for _ in 0..3000 {
            sand.step();
        }
        assert_eq!(count(&sand, 0), 0);
        assert_eq!(count(&sand, 1), 30_000);
    }
}
