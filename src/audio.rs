//! Sound output: a tiny mixer on the default output device (WASAPI shared mode via cpal),
//! plus the player that turns key events into triggered sounds.

use crate::keys;
use crate::synth::{Bank, Buf, Synth, PROFILES};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_VOICES: usize = 24;

struct Trigger {
    buf: Buf,
    gl: f32,
    gr: f32,
}

struct Voice {
    buf: Buf,
    pos: usize,
    gl: f32,
    gr: f32,
}

/// The live output stream. Must stay on the thread that created it.
pub struct Output {
    _stream: cpal::Stream,
    pub sample_rate: u32,
    pub device_name: String,
    pub dead: Arc<AtomicBool>,
}

pub fn default_device_name() -> Option<String> {
    cpal::default_host().default_output_device().and_then(|d| d.name().ok())
}

/// Opens the default output device. Returns the stream and the sender that feeds it.
fn open_output() -> Result<(Output, Sender<Trigger>), String> {
    let host = cpal::default_host();
    let dev = host.default_output_device().ok_or("no output device")?;
    let name = dev.name().unwrap_or_default();
    let supported = dev.default_output_config().map_err(|e| e.to_string())?;
    let sr = supported.sample_rate().0;
    let ch = supported.channels() as usize;
    let fmt = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let (tx, rx) = channel::<Trigger>();
    let dead = Arc::new(AtomicBool::new(false));
    let stream = match fmt {
        cpal::SampleFormat::F32 => build::<f32>(&dev, &config, ch, rx, dead.clone()),
        cpal::SampleFormat::I16 => build::<i16>(&dev, &config, ch, rx, dead.clone()),
        cpal::SampleFormat::U16 => build::<u16>(&dev, &config, ch, rx, dead.clone()),
        cpal::SampleFormat::I32 => build::<i32>(&dev, &config, ch, rx, dead.clone()),
        other => return Err(format!("unsupported sample format {other:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Output { _stream: stream, sample_rate: sr, device_name: name, dead }, tx))
}

fn build<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    config: &cpal::StreamConfig,
    ch: usize,
    rx: Receiver<Trigger>,
    dead: Arc<AtomicBool>,
) -> Result<cpal::Stream, String> {
    let mut voices: Vec<Voice> = Vec::with_capacity(MAX_VOICES + 1);
    dev.build_output_stream(
        config,
        move |data: &mut [T], _| {
            while let Ok(t) = rx.try_recv() {
                if voices.len() >= MAX_VOICES {
                    voices.remove(0);
                }
                voices.push(Voice { buf: t.buf, pos: 0, gl: t.gl, gr: t.gr });
            }
            for frame in data.chunks_mut(ch) {
                let (mut l, mut r) = (0f32, 0f32);
                for v in voices.iter_mut() {
                    if let Some(&s) = v.buf.get(v.pos) {
                        let s = s as f32 * (1.0 / 32767.0);
                        l += s * v.gl;
                        r += s * v.gr;
                        v.pos += 1;
                    }
                }
                let (l, r) = (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0));
                if ch == 1 {
                    frame[0] = T::from_sample(0.5 * (l + r));
                } else {
                    frame[0] = T::from_sample(l);
                    frame[1] = T::from_sample(r);
                    for s in frame.iter_mut().skip(2) {
                        *s = T::from_sample(0.0f32);
                    }
                }
            }
            voices.retain(|v| v.pos < v.buf.len());
        },
        move |_err| dead.store(true, Ordering::Relaxed),
        None,
    )
    .map_err(|e| e.to_string())
}

#[derive(Clone, Copy)]
pub struct Config {
    pub enabled: bool,
    pub volume: f32,
    pub spatial: bool,
    pub key_release: bool,
    pub mouse: bool,
    pub duck: f32, // 1 = normal, <1 while a call is using the mic
}

/// Shared between the UI thread, the synth thread and the demo thread.
pub struct Player {
    cfg: Mutex<Config>,
    bank: Mutex<Option<Arc<Bank>>>,
    tx: Mutex<Option<Sender<Trigger>>>,
    sample_rate: AtomicUsize,
    gen_token: AtomicUsize,
    rng: AtomicU64,
}

impl Player {
    pub fn new(cfg: Config) -> Arc<Self> {
        Arc::new(Player {
            cfg: Mutex::new(cfg),
            bank: Mutex::new(None),
            tx: Mutex::new(None),
            sample_rate: AtomicUsize::new(48000),
            gen_token: AtomicUsize::new(0),
            rng: AtomicU64::new(seed()),
        })
    }

    /// (Re)opens the default output device. Returns true when the sample rate changed.
    pub fn open(&self) -> Result<(Output, bool), String> {
        *self.tx.lock().unwrap() = None;
        let (out, tx) = open_output()?;
        *self.tx.lock().unwrap() = Some(tx);
        let rate = out.sample_rate as usize;
        let old = self.sample_rate.swap(rate, Ordering::Relaxed);
        Ok((out, old != rate))
    }

    pub fn set_config(&self, c: Config) {
        *self.cfg.lock().unwrap() = c;
    }

    /// Re-synthesizes the sound bank on a background thread. Latest request wins.
    pub fn load(self: &Arc<Self>, profile: usize, tone: f64, demo: bool) {
        let token = self.gen_token.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        std::thread::spawn(move || {
            let sr = me.sample_rate.load(Ordering::Relaxed) as u32;
            let bank = Synth::new(sr, seed()).make_bank(&PROFILES[profile], tone);
            if me.gen_token.load(Ordering::SeqCst) != token {
                return;
            }
            *me.bank.lock().unwrap() = Some(Arc::new(bank));
            if demo {
                me.demo();
            }
        });
    }

    /// Types "hello world" so you can hear the current switch (runs on the caller's thread).
    fn demo(&self) {
        for vk in keys::DEMO {
            std::thread::sleep(Duration::from_millis(100 + (self.rand() * 40.0) as u64));
            self.play_key(vk, true, true);
            std::thread::sleep(Duration::from_millis(60));
            self.play_key(vk, false, true);
        }
    }

    pub fn demo_async(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || me.demo());
    }

    pub fn play_key(&self, vk: u32, down: bool, force: bool) {
        let c = *self.cfg.lock().unwrap();
        if !force {
            if !c.enabled || c.duck <= 0.0 || (!down && !c.key_release) {
                return;
            }
        }
        let Some(bank) = self.bank.lock().unwrap().clone() else { return };
        let info = keys::info(vk);
        let Some(buf) = bank.buffer(info.cat, !down, info.x, self.rand()) else { return };
        let pan = if c.spatial { ((info.x - 0.5) * 1.6) as f32 } else { 0.0 };
        let duck = if force { 1.0 } else { c.duck };
        let gain = c.volume * c.volume * duck * (0.88 + 0.12 * self.rand() as f32);
        self.trigger(buf, pan, gain);
    }

    pub fn play_mouse(&self, down: bool, x: f64) {
        let c = *self.cfg.lock().unwrap();
        if !c.enabled || !c.mouse || c.duck <= 0.0 {
            return;
        }
        let Some(bank) = self.bank.lock().unwrap().clone() else { return };
        let list = if down { &bank.mouse_down } else { &bank.mouse_up };
        if list.is_empty() {
            return;
        }
        let buf = list[((self.rand() * list.len() as f64) as usize).min(list.len() - 1)].clone();
        let pan = if c.spatial { ((x - 0.5) * 1.6) as f32 } else { 0.0 };
        self.trigger(buf, pan, c.volume * c.volume * c.duck);
    }

    pub fn bank_bytes(&self) -> usize {
        self.bank.lock().unwrap().as_ref().map_or(0, |b| b.bytes())
    }

    fn trigger(&self, buf: Buf, pan: f32, gain: f32) {
        // Equal-power pan, normalised so the centre is unity gain.
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        let k = gain * std::f32::consts::SQRT_2;
        let t = Trigger { buf, gl: a.cos() * k, gr: a.sin() * k };
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(t);
        }
    }

    fn rand(&self) -> f64 {
        let mut x = self.rng.load(Ordering::Relaxed);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng.store(x, Ordering::Relaxed);
        (x.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn seed() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E3779B97F4A7C15);
    (t ^ 0x9E3779B97F4A7C15) | 1
}
