//! Switch profiles and the sound synthesizer. A straight port of Thock's Synth.swift:
//! every sound is built from damped sines, filtered noise bursts and sweeps.

use std::f64::consts::PI;
use std::sync::Arc;

// ---------------------------------------------------------------- profiles

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyCat {
    Normal,
    Big,
    Enter,
    Space,
}

impl KeyCat {
    pub const ALL: [KeyCat; 4] = [KeyCat::Normal, KeyCat::Big, KeyCat::Enter, KeyCat::Space];
    fn idx(self) -> usize {
        self as usize
    }
}

/// A damped sine: one resonance of the keycap / plate / case.
#[derive(Clone, Copy)]
pub struct Mode {
    f: f64,     // Hz
    decay: f64, // ms (time constant)
    amp: f64,
}

const fn m(f: f64, decay: f64, amp: f64) -> Mode {
    Mode { f, decay, amp }
}

pub struct Mech {
    modes: &'static [Mode],
    transient_freq: f64,
    transient_q: f64,
    transient_decay: f64,
    transient_amp: f64,
    thud: Option<Mode>,
    click: f64,
    click_freq: f64,
    bump: f64,
    pre_delay: f64,
    spring: Option<Mode>,
    rattle: f64,
    release_gain: f64,
    release_pitch: f64,
    lowpass: f64,
    bell: bool,
}

const DEF: Mech = Mech {
    modes: &[],
    transient_freq: 2000.0,
    transient_q: 0.8,
    transient_decay: 1.2,
    transient_amp: 1.0,
    thud: None,
    click: 0.0,
    click_freq: 4500.0,
    bump: 0.0,
    pre_delay: 0.0,
    spring: None,
    rattle: 0.25,
    release_gain: 0.4,
    release_pitch: 1.2,
    lowpass: 9000.0,
    bell: false,
};

pub enum Voice {
    Mech(Mech),
    Bubble,
    Marimba,
    Retro,
}

pub struct Profile {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub family: &'static str,
    voice: Voice,
}

impl Profile {
    fn pitched(&self) -> bool {
        matches!(self.voice, Voice::Marimba | Voice::Retro)
    }
    pub fn index_of(id: &str) -> usize {
        PROFILES.iter().position(|p| p.id == id).unwrap_or(0)
    }
}

pub const FAMILIES: [&str; 5] = ["Linear", "Tactile", "Clicky", "Quiet", "Playful"];

pub static PROFILES: [Profile; 13] = [
    Profile { id: "thock", name: "Thock", blurb: "deep, lubed", family: "Linear", voice: Voice::Mech(Mech {
        modes: &[m(210.0, 18.0, 1.0), m(470.0, 12.0, 0.6), m(1050.0, 6.0, 0.3), m(2300.0, 3.0, 0.12)],
        transient_freq: 1800.0, transient_decay: 1.5, transient_amp: 0.7,
        thud: Some(m(105.0, 24.0, 0.7)),
        rattle: 0.15, release_gain: 0.32, release_pitch: 1.3, lowpass: 5000.0, ..DEF }) },
    Profile { id: "silk", name: "Silk", blurb: "creamy", family: "Linear", voice: Voice::Mech(Mech {
        modes: &[m(340.0, 14.0, 1.0), m(760.0, 9.0, 0.6), m(1500.0, 5.0, 0.35), m(3100.0, 2.5, 0.15)],
        transient_freq: 2500.0, transient_decay: 1.2, transient_amp: 0.8,
        thud: Some(m(140.0, 18.0, 0.4)), lowpass: 7000.0, ..DEF }) },
    Profile { id: "marble", name: "Marble", blurb: "bright clack", family: "Linear", voice: Voice::Mech(Mech {
        modes: &[m(900.0, 8.0, 1.0), m(1900.0, 6.0, 0.7), m(3600.0, 4.0, 0.45), m(5200.0, 2.0, 0.2)],
        transient_freq: 4500.0, transient_q: 0.7, transient_decay: 0.8, transient_amp: 1.1,
        thud: Some(m(180.0, 10.0, 0.2)), release_gain: 0.55, lowpass: 12000.0, ..DEF }) },
    Profile { id: "pebble", name: "Pebble", blurb: "muted bump", family: "Tactile", voice: Voice::Mech(Mech {
        modes: &[m(300.0, 12.0, 1.0), m(680.0, 8.0, 0.6), m(1400.0, 4.0, 0.3)],
        transient_freq: 2000.0, transient_decay: 1.3, transient_amp: 0.8,
        thud: Some(m(130.0, 16.0, 0.45)),
        bump: 0.35, pre_delay: 9.0, lowpass: 6000.0, ..DEF }) },
    Profile { id: "cocoa", name: "Cocoa", blurb: "rounded bump", family: "Tactile", voice: Voice::Mech(Mech {
        modes: &[m(420.0, 11.0, 1.0), m(980.0, 7.0, 0.55), m(2100.0, 3.5, 0.3)],
        transient_freq: 2800.0, transient_decay: 1.0, transient_amp: 0.9,
        thud: Some(m(160.0, 12.0, 0.35)),
        bump: 0.5, pre_delay: 11.0, release_gain: 0.45, lowpass: 8000.0, ..DEF }) },
    Profile { id: "bluebird", name: "Bluebird", blurb: "crisp click", family: "Clicky", voice: Voice::Mech(Mech {
        modes: &[m(600.0, 8.0, 0.8), m(1400.0, 6.0, 0.5), m(2800.0, 3.0, 0.3)],
        transient_freq: 3500.0, transient_amp: 0.9,
        thud: Some(m(150.0, 10.0, 0.3)),
        click: 1.0, click_freq: 5200.0, pre_delay: 7.0, release_gain: 0.6, lowpass: 11000.0, ..DEF }) },
    Profile { id: "spring", name: "Spring", blurb: "buckling spring", family: "Clicky", voice: Voice::Mech(Mech {
        modes: &[m(500.0, 10.0, 0.8), m(1300.0, 7.0, 0.5)],
        transient_freq: 3000.0, transient_amp: 0.9,
        thud: Some(m(140.0, 14.0, 0.4)),
        click: 0.9, click_freq: 3800.0, pre_delay: 4.0,
        spring: Some(m(2400.0, 40.0, 0.18)),
        rattle: 0.35, release_gain: 0.55, lowpass: 10000.0, ..DEF }) },
    Profile { id: "typewriter", name: "Typewriter", blurb: "bell on return", family: "Clicky", voice: Voice::Mech(Mech {
        modes: &[m(180.0, 30.0, 0.8), m(420.0, 20.0, 0.6), m(1200.0, 10.0, 0.5), m(2600.0, 6.0, 0.4)],
        transient_freq: 2800.0, transient_q: 0.6, transient_decay: 2.0, transient_amp: 1.2,
        thud: Some(m(90.0, 35.0, 0.8)),
        click: 0.8, click_freq: 3000.0, pre_delay: 12.0,
        rattle: 0.6, release_gain: 0.3, lowpass: 9000.0, bell: true, ..DEF }) },
    Profile { id: "laptop", name: "Scissor", blurb: "laptop-quiet", family: "Quiet", voice: Voice::Mech(Mech {
        modes: &[m(1200.0, 4.0, 0.8), m(2600.0, 3.0, 0.5)],
        transient_freq: 3800.0, transient_q: 1.0, transient_decay: 0.6, transient_amp: 1.0,
        rattle: 0.1, release_gain: 0.3, lowpass: 9000.0, ..DEF }) },
    Profile { id: "felt", name: "Felt", blurb: "soft & dampened", family: "Quiet", voice: Voice::Mech(Mech {
        modes: &[m(260.0, 9.0, 1.0), m(620.0, 5.0, 0.4)],
        transient_freq: 1200.0, transient_decay: 1.5, transient_amp: 0.5,
        thud: Some(m(120.0, 12.0, 0.5)),
        rattle: 0.05, release_gain: 0.2, release_pitch: 1.4, lowpass: 2800.0, ..DEF }) },
    Profile { id: "bubble", name: "Bubble", blurb: "pop pop", family: "Playful", voice: Voice::Bubble },
    Profile { id: "marimba", name: "Marimba", blurb: "keys play notes", family: "Playful", voice: Voice::Marimba },
    Profile { id: "retro", name: "Retro", blurb: "8-bit blips", family: "Playful", voice: Voice::Retro },
];

// ---------------------------------------------------------------- sound bank

/// 16-bit samples: half the RAM of f32 and inaudible at these levels.
pub type Buf = Arc<[i16]>;

fn pack(v: Vec<f32>) -> Buf {
    v.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect()
}

pub struct Bank {
    pitched: bool,
    press: [Vec<Buf>; 4],
    release: [Vec<Buf>; 4],
    pub mouse_down: Vec<Buf>,
    pub mouse_up: Vec<Buf>,
}

impl Bank {
    /// `r` is a random number in [0, 1) used to pick one of the variations.
    pub fn buffer(&self, cat: KeyCat, release: bool, x: f64, r: f64) -> Option<Buf> {
        let list = if release { &self.release[cat.idx()] } else { &self.press[cat.idx()] };
        if list.is_empty() {
            return None;
        }
        let i = if self.pitched && cat == KeyCat::Normal && !release {
            (x * list.len() as f64) as isize
        } else {
            (r * list.len() as f64) as isize
        };
        Some(list[i.clamp(0, list.len() as isize - 1) as usize].clone())
    }

    /// Bytes of audio held by this bank (for the curious).
    pub fn bytes(&self) -> usize {
        let n: usize = self.press.iter().chain(self.release.iter()).flatten()
            .chain(self.mouse_down.iter()).chain(self.mouse_up.iter())
            .map(|b| b.len()).sum();
        n * 2
    }
}

// ---------------------------------------------------------------- synthesis

pub struct Synth {
    sr: f64,
    rng: u64,
}

impl Synth {
    pub fn new(sample_rate: u32, seed: u64) -> Self {
        Synth { sr: sample_rate as f64, rng: seed | 1 }
    }

    pub fn make_bank(&mut self, p: &Profile, tone: f64) -> Bank {
        let mut press: [Vec<Buf>; 4] = Default::default();
        let mut release: [Vec<Buf>; 4] = Default::default();
        for cat in KeyCat::ALL {
            if p.pitched() && cat == KeyCat::Normal {
                press[cat.idx()] = (0..10).map(|n| pack(self.render(p, cat, false, n, tone))).collect();
            } else {
                press[cat.idx()] = (0..5).map(|_| pack(self.render(p, cat, false, 0, tone))).collect();
            }
            release[cat.idx()] = (0..4).map(|_| pack(self.render(p, cat, true, 0, tone))).collect();
        }
        let mouse_down = (0..3).map(|_| pack(self.mouse(false, tone))).collect();
        let mouse_up = (0..3).map(|_| pack(self.mouse(true, tone))).collect();
        Bank { pitched: p.pitched(), press, release, mouse_down, mouse_up }
    }

    fn render(&mut self, p: &Profile, cat: KeyCat, release: bool, note: usize, tone: f64) -> Vec<f32> {
        match &p.voice {
            Voice::Mech(m) => self.mech(m, cat, release, tone),
            Voice::Bubble => self.bubble(cat, release, tone),
            Voice::Marimba => self.marimba(cat, release, note, tone),
            Voice::Retro => self.retro(cat, release, note, tone),
        }
    }

    fn impact(&mut self, out: &mut [f32], p: &Mech, t0: usize, thud: bool, f_mul: f64, d_mul: f64) {
        let bq = Biquad::new(Kind::BandPass, p.transient_freq * f_mul, p.transient_q, self.sr);
        self.add_noise(out, t0, p.transient_decay * d_mul, p.transient_amp * 3.0, bq);
        for md in p.modes {
            let j1 = self.jit(0.02);
            let j2 = self.jit(0.1);
            self.add_mode(out, t0, md.f * f_mul * j1, md.decay * d_mul, md.amp * j2);
        }
        if thud {
            if let Some(t) = p.thud {
                self.add_mode(out, t0, t.f * f_mul, t.decay * d_mul, t.amp);
            }
        }
    }

    fn mech(&mut self, p: &Mech, cat: KeyCat, release: bool, tone: f64) -> Vec<f32> {
        let rings_long = p.bell && cat == KeyCat::Enter && !release;
        let mut out = vec![0f32; self.ms(if rings_long { 1600.0 } else { 350.0 })];
        let tone_mul = 2f64.powf(tone * 0.6);
        let mut f_mul = tone_mul * self.jit(0.035);
        let mut d_mul = 1.0;
        let mut gain = 1.0;
        match cat {
            KeyCat::Normal => {}
            KeyCat::Big | KeyCat::Enter => { f_mul *= 0.8; d_mul = 1.35; gain = 1.05; }
            KeyCat::Space => { f_mul *= 0.68; d_mul = 1.6; gain = 1.1; }
        }

        if release {
            f_mul *= p.release_pitch;
            d_mul *= 0.7;
            let mut t0 = 0;
            if p.click > 0.0 {
                let j = self.jit(0.05);
                self.add_click(&mut out, 0, p.click_freq * tone_mul * 1.1 * j, p.click * 0.6);
                t0 = self.ms(3.0);
            }
            self.impact(&mut out, p, t0, false, f_mul, d_mul);
            if let Some(s) = p.spring {
                let j = self.jit(0.03);
                self.add_mode(&mut out, t0, s.f * tone_mul * j, s.decay, s.amp * 1.2);
            }
            gain *= p.release_gain;
        } else {
            let mut t0 = 0;
            if p.click > 0.0 {
                let j = self.jit(0.05);
                self.add_click(&mut out, 0, p.click_freq * tone_mul * j, p.click);
                let d = p.pre_delay * self.jit(0.15);
                t0 = self.ms(d);
            } else if p.bump > 0.0 {
                let bq = Biquad::new(Kind::LowPass, 1200.0 * tone_mul, 0.7, self.sr);
                self.add_noise(&mut out, 0, 3.0, p.bump * 2.0, bq);
                self.add_mode(&mut out, 0, 250.0 * f_mul, 5.0, p.bump * 0.5);
                let d = p.pre_delay * self.jit(0.15);
                t0 = self.ms(d);
            }
            self.impact(&mut out, p, t0, true, f_mul, d_mul);
            if let Some(s) = p.spring {
                let j = self.jit(0.03);
                self.add_mode(&mut out, t0, s.f * tone_mul * j, s.decay * d_mul, s.amp);
            }
            if cat != KeyCat::Normal && p.rattle > 0.0 {
                for _ in 0..3 {
                    let off = self.range(3.0, 14.0);
                    let off = self.ms(off);
                    let amp = p.rattle * self.range(0.6, 1.4) * 3.0;
                    let bq = Biquad::new(Kind::BandPass, 3500.0 * tone_mul, 1.5, self.sr);
                    self.add_noise(&mut out, t0 + off, 0.6, amp, bq);
                }
            }
            if rings_long {
                let b = 2093.0 * tone_mul;
                let t = t0 + self.ms(40.0);
                self.add_mode(&mut out, t, b, 450.0, 0.35);
                self.add_mode(&mut out, t, b * 2.76, 150.0, 0.12);
            }
        }
        self.finish(out, gain, p.lowpass * 2f64.powf(tone))
    }

    fn bubble(&mut self, cat: KeyCat, release: bool, tone: f64) -> Vec<f32> {
        let mut out = vec![0f32; self.ms(200.0)];
        let cat_mul = match cat { KeyCat::Normal => 1.0, KeyCat::Big => 0.8, KeyCat::Enter => 0.75, KeyCat::Space => 0.6 };
        let base = self.range(480.0, 760.0) * 2f64.powf(tone * 0.6) * cat_mul;
        if release {
            self.add_sweep(&mut out, 0, base * 1.6, base * 2.4, 8.0, 18.0, 1.0, false);
            return self.finish(out, 0.35, 8000.0);
        }
        self.add_sweep(&mut out, 0, base, base * 1.9, 14.0, 38.0, 1.0, false);
        let bq = Biquad::new(Kind::BandPass, 2500.0, 1.0, self.sr);
        self.add_noise(&mut out, 0, 0.4, 1.2, bq);
        self.finish(out, 1.0, 8000.0)
    }

    fn note_freq(i: usize) -> f64 {
        const PENTA: [i32; 5] = [0, 2, 4, 7, 9];
        523.25 * 2f64.powf((PENTA[i % 5] + 12 * (i / 5) as i32) as f64 / 12.0)
    }

    fn bar(&mut self, out: &mut [f32], f: f64, t: usize, amp: f64) {
        self.add_mode(out, t, f, 300.0, amp);
        self.add_mode(out, t, f * 3.93, 70.0, 0.28 * amp);
        self.add_mode(out, t, f * 9.1, 18.0, 0.07 * amp);
        let bq = Biquad::new(Kind::LowPass, 2500.0, 0.7, self.sr);
        self.add_noise(out, t, 1.5, 1.2 * amp, bq);
    }

    fn marimba(&mut self, cat: KeyCat, release: bool, note: usize, tone: f64) -> Vec<f32> {
        let mut out = vec![0f32; self.ms(if release { 100.0 } else { 1200.0 })];
        let tone_mul = 2f64.powf(tone * 0.5);
        if release {
            let bq = Biquad::new(Kind::BandPass, 1800.0, 1.0, self.sr);
            self.add_noise(&mut out, 0, 0.8, 0.8, bq);
            return self.finish(out, 0.12, 6000.0);
        }
        match cat {
            KeyCat::Normal => self.bar(&mut out, Self::note_freq(note) * tone_mul, 0, 1.0),
            KeyCat::Big => self.bar(&mut out, 392.0 * tone_mul, 0, 1.0),
            KeyCat::Space => self.bar(&mut out, 261.63 * tone_mul, 0, 1.0),
            KeyCat::Enter => {
                for (k, mult) in [1.0, 1.26, 1.5, 2.0].iter().enumerate() {
                    let t = self.ms(k as f64 * 45.0);
                    self.bar(&mut out, 523.25 * mult * tone_mul, t, 0.8);
                }
            }
        }
        self.finish(out, 1.0, 9000.0)
    }

    fn retro(&mut self, cat: KeyCat, release: bool, note: usize, tone: f64) -> Vec<f32> {
        let mut out = vec![0f32; self.ms(if release { 60.0 } else { 400.0 })];
        let tone_mul = 2f64.powf(tone * 0.5);
        if release {
            self.add_sweep(&mut out, 0, 1400.0 * tone_mul, 1400.0 * tone_mul, 1.0, 6.0, 1.0, true);
            return self.finish(out, 0.15, 5500.0);
        }
        let blip = |s: &mut Self, out: &mut [f32], f: f64, t: usize| {
            s.add_sweep(out, t, f * 1.5, f, 8.0, 45.0, 1.0, true);
        };
        match cat {
            KeyCat::Normal => blip(self, &mut out, Self::note_freq(note) * tone_mul, 0),
            KeyCat::Big => blip(self, &mut out, 392.0 * tone_mul, 0),
            KeyCat::Space => self.add_sweep(&mut out, 0, 330.0 * tone_mul, 160.0 * tone_mul, 30.0, 60.0, 1.0, true),
            KeyCat::Enter => {
                for (k, mult) in [1.0, 1.26, 1.5, 2.0].iter().enumerate() {
                    let t = self.ms(k as f64 * 40.0);
                    blip(self, &mut out, 523.25 * mult * tone_mul, t);
                }
            }
        }
        self.finish(out, 0.8, 5500.0)
    }

    fn mouse(&mut self, release: bool, tone: f64) -> Vec<f32> {
        let mut out = vec![0f32; self.ms(60.0)];
        let f = 2f64.powf(tone * 0.5) * if release { 1.15 } else { 1.0 } * self.jit(0.04);
        let bq = Biquad::new(Kind::BandPass, 5000.0 * f, 1.0, self.sr);
        self.add_noise(&mut out, 0, 0.5, 3.0, bq);
        self.add_mode(&mut out, 0, 3200.0 * f, 1.8, 1.0);
        self.add_mode(&mut out, 0, 6100.0 * f, 1.0, 0.4);
        self.add_mode(&mut out, 0, 1400.0 * f, 3.0, 0.3);
        self.finish(out, if release { 0.35 } else { 0.6 }, 12000.0)
    }

    // ---------------------------------------------------------- building blocks

    fn ms(&self, v: f64) -> usize {
        (v * self.sr / 1000.0).max(0.0) as usize
    }

    fn rand(&mut self) -> f64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.rand()
    }

    fn jit(&mut self, amount: f64) -> f64 {
        1.0 + self.range(-amount, amount)
    }

    /// Damped sine with a very short attack so it doesn't pop.
    fn add_mode(&mut self, out: &mut [f32], start: usize, f: f64, decay: f64, amp: f64) {
        if start >= out.len() || f >= self.sr * 0.45 {
            return;
        }
        let len = (out.len() - start).min(self.ms(decay * 7.0));
        let w = 2.0 * PI * f / self.sr;
        let phase = self.range(0.0, 2.0 * PI);
        let dk = (-1000.0 / (decay * self.sr)).exp();
        let ak = (-1000.0 / (0.12 * self.sr)).exp();
        let (mut env, mut att) = (1.0f64, 1.0f64);
        for i in 0..len {
            out[start + i] += (amp * (1.0 - att) * env * (w * i as f64 + phase).sin()) as f32;
            env *= dk;
            att *= ak;
        }
    }

    /// Exponentially decaying filtered noise burst.
    fn add_noise(&mut self, out: &mut [f32], start: usize, decay: f64, amp: f64, mut flt: Biquad) {
        if start >= out.len() {
            return;
        }
        let len = (out.len() - start).min(self.ms(decay * 8.0) + 256);
        let dk = (-1000.0 / (decay * self.sr)).exp();
        let mut env = 1.0f64;
        for i in 0..len {
            let n = self.range(-1.0, 1.0) * env;
            out[start + i] += amp as f32 * flt.process(n as f32);
            env *= dk;
        }
    }

    /// Click-jacket snap: a very short bright noise burst plus a tiny ping.
    fn add_click(&mut self, out: &mut [f32], start: usize, freq: f64, amp: f64) {
        let bq = Biquad::new(Kind::BandPass, freq, 2.0, self.sr);
        self.add_noise(out, start, 0.7, amp * 4.0, bq);
        self.add_mode(out, start, freq, 2.5, amp * 0.5);
    }

    /// Tone gliding exponentially from one frequency to another.
    #[allow(clippy::too_many_arguments)]
    fn add_sweep(&mut self, out: &mut [f32], start: usize, f0: f64, f1: f64, sweep: f64, decay: f64, amp: f64, square: bool) {
        if start >= out.len() {
            return;
        }
        let len = (out.len() - start).min(self.ms(decay * 7.0));
        let dk = (-1000.0 / (decay * self.sr)).exp();
        let sk = (-1000.0 / (sweep * self.sr)).exp();
        let ak = (-1000.0 / (0.3 * self.sr)).exp();
        let (mut env, mut sw, mut att, mut phase) = (1.0f64, 1.0f64, 1.0f64, 0.0f64);
        for i in 0..len {
            let f = f1 + (f0 - f1) * sw;
            phase += 2.0 * PI * f / self.sr;
            let mut s = phase.sin();
            if square {
                s = if s >= 0.0 { 0.5 } else { -0.5 };
            }
            out[start + i] += (amp * (1.0 - att) * env * s) as f32;
            env *= dk;
            sw *= sk;
            att *= ak;
        }
    }

    /// Filter, normalise, trim silence and fade the tail.
    fn finish(&self, mut out: Vec<f32>, gain: f64, lowpass: f64) -> Vec<f32> {
        let mut lp = Biquad::new(Kind::LowPass, lowpass, 0.707, self.sr);
        let mut hp = Biquad::new(Kind::HighPass, 40.0, 0.707, self.sr);
        let mut peak = 0f32;
        for s in out.iter_mut() {
            *s = hp.process(lp.process(*s));
            peak = peak.max(s.abs());
        }
        if peak <= 0.0 {
            return vec![0.0];
        }
        let threshold = peak * 0.0005;
        let mut end = out.len();
        while end > 1 && out[end - 1].abs() < threshold {
            end -= 1;
        }
        end = out.len().min(end + self.ms(2.0));
        out.truncate(end);
        out.shrink_to_fit();
        let k = (0.75 * gain) as f32 / peak;
        let fade = out.len().min(self.ms(3.0)).max(1);
        let n = out.len();
        for (i, s) in out.iter_mut().enumerate() {
            let from_end = n - 1 - i;
            *s *= if from_end < fade { k * from_end as f32 / fade as f32 } else { k };
        }
        out
    }
}

// ---------------------------------------------------------------- biquad (RBJ cookbook)

#[derive(Clone, Copy)]
enum Kind {
    LowPass,
    HighPass,
    BandPass,
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn new(kind: Kind, f: f64, q: f64, sr: f64) -> Self {
        let f = f.clamp(20.0, sr * 0.45);
        let w = 2.0 * PI * f / sr;
        let (cw, alpha) = (w.cos(), w.sin() / (2.0 * q));
        let a0 = 1.0 + alpha;
        let (nb0, nb1, nb2) = match kind {
            Kind::LowPass => ((1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0),
            Kind::HighPass => ((1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0),
            Kind::BandPass => (alpha, 0.0, -alpha),
        };
        Biquad {
            b0: (nb0 / a0) as f32,
            b1: (nb1 / a0) as f32,
            b2: (nb2 / a0) as f32,
            a1: (-2.0 * cw / a0) as f32,
            a2: ((1.0 - alpha) / a0) as f32,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_profile_makes_audible_bounded_sounds() {
        for rate in [44100, 48000] {
            for p in PROFILES.iter() {
                let b = Synth::new(rate, 42).make_bank(p, 0.0);
                for cat in KeyCat::ALL {
                    for rel in [false, true] {
                        let buf = b.buffer(cat, rel, 0.5, 0.3).expect("buffer");
                        let peak = buf.iter().fold(0f32, |m, &s| m.max((s as f32 / 32767.0).abs()));
                        assert!(buf.len() > 10, "{} too short", p.id);
                        assert!(peak > 0.05 && peak <= 0.9, "{} {:?} peak {}", p.id, cat, peak);
                    }
                }
                assert!(b.bytes() < 3 << 20, "{} bank is {} bytes", p.id, b.bytes());
            }
        }
    }
}
