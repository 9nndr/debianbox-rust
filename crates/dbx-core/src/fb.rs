//! قراءة شاشة Xvfb من الملف اللي بيكتبه على القرص.
//!
//! Xvfb لما بيتشغّل بـ `-fbdir` بيكتب الشاشة كلها في ملف بصيغة XWD وبيحدّثه
//! مع كل رسم. ده أوثق من VNC على أندرويد: مفيش شبكة ولا سوكت، مجرد ملف.

use std::path::Path;

use anyhow::{bail, Context, Result};

use crate::rfb::Frame;

fn be_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// بصمة سريعة للصورة: عيّنة من البايتات، كفاية نعرف بيها إذا الشاشة اتغيّرت.
fn fingerprint(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut i = 0;
    while i < data.len() {
        hash ^= data[i] as u64;
        hash = hash.wrapping_mul(0x100000001b3);
        i += 61;
    }
    hash
}

struct Masks {
    red: (u32, [u8; 256]),
    green: (u32, [u8; 256]),
    blue: (u32, [u8; 256]),
}

impl Masks {
    fn new(red: u32, green: u32, blue: u32) -> Self {
        Masks {
            red: Self::one(red),
            green: Self::one(green),
            blue: Self::one(blue),
        }
    }

    // (إزاحة القناة، جدول بيحوّل القيمة لـ 8 بت)
    fn one(mask: u32) -> (u32, [u8; 256]) {
        let shift = if mask == 0 { 0 } else { mask.trailing_zeros() };
        let max = if mask == 0 { 0 } else { mask >> shift };
        let mut lut = [0u8; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            *slot = if max == 0 {
                0
            } else {
                ((i as u64 * 255) / max as u64).min(255) as u8
            };
        }
        (shift, lut)
    }

    #[inline]
    fn split(value: u32, m: &(u32, [u8; 256])) -> u8 {
        m.1[((value >> m.0) & 0xff) as usize]
    }
}

/// بيقرأ ملف الشاشة ويرجّع صورة RGBA جاهزة للعرض.
pub fn read_framebuffer(path: &Path) -> Result<Frame> {
    match read_framebuffer_changed(path, 0)? {
        Some((frame, _)) => Ok(frame),
        None => bail!("الشاشة ما اتغيّرتش"),
    }
}

/// زي `read_framebuffer` بس بيرجّع None لو الشاشة زي آخر بصمة.
pub fn read_framebuffer_changed(path: &Path, last: u64) -> Result<Option<(Frame, u64)>> {
    let data = std::fs::read(path).with_context(|| format!("قراءة {}", path.display()))?;
    if data.len() < 100 {
        bail!("ملف الشاشة لسه صغير");
    }
    let header_size = be_u32(&data, 0) as usize;
    let width = be_u32(&data, 16) as usize;
    let height = be_u32(&data, 20) as usize;
    let byte_order = be_u32(&data, 28);
    let bits_per_pixel = be_u32(&data, 44) as usize;
    let bytes_per_line = be_u32(&data, 48) as usize;
    let red_mask = be_u32(&data, 56);
    let green_mask = be_u32(&data, 60);
    let blue_mask = be_u32(&data, 64);
    let ncolors = be_u32(&data, 76) as usize;

    if width == 0 || height == 0 || bits_per_pixel == 0 {
        bail!("ملف الشاشة لسه ما اتكتبش كامل");
    }
    let bpp = bits_per_pixel / 8;
    let start = header_size + ncolors * 12;
    let needed = start + bytes_per_line * height;
    if data.len() < needed {
        bail!("ملف الشاشة ناقص");
    }

    let sig = fingerprint(&data[start..needed]);
    if sig == last {
        return Ok(None);
    }

    let masks = Masks::new(red_mask, green_mask, blue_mask);
    let mut pixels = vec![0u8; width * height * 4];

    for y in 0..height {
        let row = start + y * bytes_per_line;
        let out = y * width * 4;
        for x in 0..width {
            let offset = row + x * bpp;
            let value = match bpp {
                4 => {
                    let bytes = [
                        data[offset],
                        data[offset + 1],
                        data[offset + 2],
                        data[offset + 3],
                    ];
                    if byte_order == 0 {
                        u32::from_le_bytes(bytes)
                    } else {
                        u32::from_be_bytes(bytes)
                    }
                }
                3 => {
                    let bytes = [data[offset], data[offset + 1], data[offset + 2], 0];
                    if byte_order == 0 {
                        u32::from_le_bytes(bytes)
                    } else {
                        u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]])
                    }
                }
                _ => 0,
            };
            let target = out + x * 4;
            pixels[target] = Masks::split(value, &masks.red);
            pixels[target + 1] = Masks::split(value, &masks.green);
            pixels[target + 2] = Masks::split(value, &masks.blue);
            pixels[target + 3] = 255;
        }
    }

    Ok(Some((
        Frame {
            width: width as u16,
            height: height as u16,
            pixels,
        },
        sig,
    )))
}
