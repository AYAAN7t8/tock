//! Maps Windows virtual-key codes (US layout) to a position and a sound category.

use crate::synth::KeyCat;
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub struct KeyInfo {
    /// Horizontal position on the keyboard, 0 = far left, 1 = far right.
    pub x: f64,
    pub cat: KeyCat,
}

pub fn info(vk: u32) -> KeyInfo {
    let t = TABLE.get_or_init(build);
    t.get(vk as usize).copied().flatten().unwrap_or(KeyInfo { x: 0.5, cat: KeyCat::Normal })
}

static TABLE: OnceLock<Vec<Option<KeyInfo>>> = OnceLock::new();

fn build() -> Vec<Option<KeyInfo>> {
    // (vk, width in key units) per row, left to right.
    let rows: [&[(u32, f64)]; 6] = [
        &[(0x1B, 1.5), (0x70, 1.0), (0x71, 1.0), (0x72, 1.0), (0x73, 1.0), (0x74, 1.0), (0x75, 1.0),
          (0x76, 1.0), (0x77, 1.0), (0x78, 1.0), (0x79, 1.0), (0x7A, 1.0), (0x7B, 1.0), (0x2E, 1.5)],
        &[(0xC0, 1.0), (0x31, 1.0), (0x32, 1.0), (0x33, 1.0), (0x34, 1.0), (0x35, 1.0), (0x36, 1.0),
          (0x37, 1.0), (0x38, 1.0), (0x39, 1.0), (0x30, 1.0), (0xBD, 1.0), (0xBB, 1.0), (0x08, 2.0)],
        &[(0x09, 1.5), (0x51, 1.0), (0x57, 1.0), (0x45, 1.0), (0x52, 1.0), (0x54, 1.0), (0x59, 1.0),
          (0x55, 1.0), (0x49, 1.0), (0x4F, 1.0), (0x50, 1.0), (0xDB, 1.0), (0xDD, 1.0), (0xDC, 1.5)],
        &[(0x14, 1.75), (0x41, 1.0), (0x53, 1.0), (0x44, 1.0), (0x46, 1.0), (0x47, 1.0), (0x48, 1.0),
          (0x4A, 1.0), (0x4B, 1.0), (0x4C, 1.0), (0xBA, 1.0), (0xDE, 1.0), (0x0D, 2.25)],
        &[(0xA0, 2.25), (0x5A, 1.0), (0x58, 1.0), (0x43, 1.0), (0x56, 1.0), (0x42, 1.0), (0x4E, 1.0),
          (0x4D, 1.0), (0xBC, 1.0), (0xBE, 1.0), (0xBF, 1.0), (0xA1, 2.75)],
        &[(0xA2, 1.25), (0x5B, 1.25), (0xA4, 1.25), (0x20, 5.5), (0xA5, 1.0), (0x5D, 1.0), (0xA3, 1.0),
          (0x25, 1.0), (0x26, 1.0), (0x27, 1.0)],
    ];
    let big = [0x08, 0x09, 0x14, 0xA0, 0xA1];
    let cat = |vk: u32| {
        if vk == 0x20 {
            KeyCat::Space
        } else if vk == 0x0D {
            KeyCat::Enter
        } else if big.contains(&vk) {
            KeyCat::Big
        } else {
            KeyCat::Normal
        }
    };

    let mut t = vec![None; 256];
    for row in rows {
        let total: f64 = row.iter().map(|r| r.1).sum();
        let mut acc = 0.0;
        for &(vk, w) in row {
            t[vk as usize] = Some(KeyInfo { x: (acc + w / 2.0) / total, cat: cat(vk) });
            acc += w;
        }
    }
    t[0x28] = t[0x26]; // down arrow sits under up arrow
    t[0x5C] = Some(KeyInfo { x: 0.78, cat: KeyCat::Normal }); // right Windows key
    // Navigation cluster and numpad sit to the right.
    for vk in [0x2D, 0x24, 0x21, 0x23, 0x22, 0x2C, 0x91, 0x13] {
        t[vk] = Some(KeyInfo { x: 0.97, cat: KeyCat::Normal });
    }
    for vk in 0x60..=0x6F {
        t[vk] = Some(KeyInfo { x: 1.0, cat: KeyCat::Normal });
    }
    t[0x90] = Some(KeyInfo { x: 1.0, cat: KeyCat::Normal }); // num lock
    t
}

/// Virtual-key codes used for the demo: "hello world" + Enter.
pub const DEMO: [u32; 12] = [0x48, 0x45, 0x4C, 0x4C, 0x4F, 0x20, 0x57, 0x4F, 0x52, 0x4C, 0x44, 0x0D];
