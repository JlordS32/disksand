use macroquad::audio::{load_sound_from_bytes, play_sound, set_sound_volume, PlaySoundParams, Sound};
use std::f32::consts::TAU;

const RATE: usize = 22_050;

#[derive(Clone, Copy)]
pub enum Loop {
    Pour,
    Fire,
    Acid,
    Hole,
    Worm,
}

#[derive(Clone, Copy)]
pub enum Once {
    Boom,
    Done,
    Undo,
    No,
    Click,
    Badge,
}

pub struct Sounds {
    loops: Vec<(Sound, f32)>,
    once: Vec<Sound>,
}

impl Sounds {
    pub async fn load() -> Option<Self> {
        let mut noise = Noise(0x1234_5678);
        let loops = [
            looped(1.5, |_| noise.high() * 0.35),
            looped(2.0, crackle()),
            looped(1.5, fizz()),
            looped(2.0, |t| (TAU * 46.0 * t).sin() * 0.6 + (TAU * 69.0 * t).sin() * 0.3 * (TAU * 1.5 * t).sin()),
            looped(1.0, munch()),
        ];
        let once = [
            tone(1.6, boom()),
            tone(0.5, |t| chime(t, &[523.0, 784.0]) * 0.5),
            tone(0.45, |t| (TAU * (260.0 + 900.0 * t) * t).sin() * fade(t, 0.45) * 0.4),
            tone(0.22, |t| (TAU * 130.0 * t).sin().signum() * fade(t, 0.22) * 0.18),
            tone(0.05, |t| (TAU * 620.0 * t).sin() * fade(t, 0.05) * 0.3),
            tone(1.0, |t| chime(t, &[523.0, 659.0, 784.0, 1047.0]) * 0.5),
        ];
        let mut sounds = Sounds { loops: Vec::new(), once: Vec::new() };
        for bytes in loops {
            sounds.loops.push((load_sound_from_bytes(&bytes).await.ok()?, 0.0));
        }
        for bytes in once {
            sounds.once.push(load_sound_from_bytes(&bytes).await.ok()?);
        }
        for (sound, _) in &sounds.loops {
            play_sound(sound, PlaySoundParams { looped: true, volume: 0.0 });
        }
        Some(sounds)
    }

    pub fn play(&self, sound: Once) {
        play_sound(&self.once[sound as usize], PlaySoundParams { looped: false, volume: 0.6 });
    }

    /// Moves a loop towards the wanted volume, so nothing starts or stops with a click.
    pub fn set(&mut self, sound: Loop, wanted: f32) {
        let (sound, volume) = &mut self.loops[sound as usize];
        let next = *volume + (wanted - *volume) * 0.12;
        let next = if (next - wanted).abs() < 0.004 { wanted } else { next };
        if next != *volume {
            *volume = next;
            set_sound_volume(sound, next);
        }
    }
}

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 23) as f32 - 1.0
    }

    fn high(&mut self) -> f32 {
        (self.next() - self.next()) * 0.5
    }
}

fn crackle() -> impl FnMut(f32) -> f32 {
    let (mut noise, mut low, mut pop) = (Noise(77), 0.0, 0.0f32);
    move |_| {
        low += (noise.next() - low) * 0.06;
        if noise.next() > 0.9985 {
            pop = 1.0;
        }
        pop *= 0.985;
        low * 1.3 + noise.next() * pop * 0.5
    }
}

fn fizz() -> impl FnMut(f32) -> f32 {
    let (mut noise, mut bubble) = (Noise(99), 0.0f32);
    move |t| {
        if noise.next() > 0.999 {
            bubble = 1.0;
        }
        bubble *= 0.997;
        noise.high() * 0.25 + (TAU * (500.0 + 700.0 * bubble) * t).sin() * bubble * 0.2
    }
}

fn munch() -> impl FnMut(f32) -> f32 {
    let (mut noise, mut low) = (Noise(55), 0.0);
    move |t| {
        low += (noise.next() - low) * 0.2;
        let bite = (1.0 - (t * 4.0).fract()).powi(3);
        low * bite * 1.6 + (TAU * 70.0 * t).sin() * bite * 0.3
    }
}

fn boom() -> impl FnMut(f32) -> f32 {
    let (mut noise, mut low) = (Noise(42), 0.0);
    move |t| {
        low += (noise.next() - low) * (0.3 * (-t * 3.0).exp() + 0.02);
        ((TAU * 50.0 * t * (-t * 0.8).exp()).sin() * 0.7 + low * 2.2) * (-t * 2.6).exp()
    }
}

fn chime(t: f32, notes: &[f32]) -> f32 {
    let sum: f32 = notes
        .iter()
        .enumerate()
        .filter_map(|(index, note)| {
            let since = t - index as f32 * 0.09;
            (since > 0.0).then(|| (TAU * note * since).sin() * (-since * 7.0).exp())
        })
        .sum();
    sum * 0.6
}

fn fade(t: f32, length: f32) -> f32 {
    (1.0 - t / length).clamp(0.0, 1.0)
}

fn tone(seconds: f32, mut wave: impl FnMut(f32) -> f32) -> Vec<u8> {
    let count = (seconds * RATE as f32) as usize;
    wav((0..count).map(|index| wave(index as f32 / RATE as f32)).collect())
}

// The end is blended into the start, so the loop has no audible seam.
fn looped(seconds: f32, mut wave: impl FnMut(f32) -> f32) -> Vec<u8> {
    let count = (seconds * RATE as f32) as usize;
    let blend = RATE / 10;
    let mut samples: Vec<f32> = (0..count + blend).map(|index| wave(index as f32 / RATE as f32)).collect();
    let tail = samples.split_off(count);
    for (index, end) in tail.into_iter().enumerate() {
        let part = index as f32 / blend as f32;
        samples[index] = samples[index] * part + end * (1.0 - part);
    }
    wav(samples)
}

fn wav(samples: Vec<f32>) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut bytes = Vec::with_capacity(size as usize + 44);
    bytes.extend(b"RIFF");
    bytes.extend((36 + size).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend((RATE as u32).to_le_bytes());
    bytes.extend((RATE as u32 * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(size.to_le_bytes());
    for sample in samples {
        bytes.extend(((sample.clamp(-1.0, 1.0) * 32_000.0) as i16).to_le_bytes());
    }
    bytes
}
