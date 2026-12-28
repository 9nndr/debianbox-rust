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

fn channel(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    if max == 0 {
        return 0;
    }
    let raw = (value & mask) >> shift;
    ((raw as u64 * 255) / max as u64) as u8
}

/// بيقرأ ملف الشاشة ويرجّع صورة RGBA جاهزة للعرض.
pub fn read_framebuffer(path: &Path) -> Result<Frame> {
    let data = std::fs::read(path).with_context(|| format!("قراءة {}", path.display()))?;
    if data.len() < 100 {
        bail!("ملف الشاشة لسه صغير");
    }
    let header_size = be_u32(&data, 0) as usize;
    let width = be_u32(&data, 16) as u16;
    let height = be_u32(&data, 20) as u16;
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
    let needed = start + bytes_per_line * height as usize;
    if data.len() < needed {
        bail!("ملف الشاشة ناقص");
    }

    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    for y in 0..height as usize {
        let row = start + y * bytes_per_line;
        for x in 0..width as usize {
            let offset = row + x * bpp;
            let value = match bpp {
                4 => {
                    let bytes = [data[offset], data[offset + 1], data[offset + 2], data[offset + 3]];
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
            let target = (y * width as usize + x) * 4;
            pixels[target] = channel(value, red_mask);
            pixels[target + 1] = channel(value, green_mask);
            pixels[target + 2] = channel(value, blue_mask);
            pixels[target + 3] = 255;
        }
    }

    Ok(Frame { width, height, pixels })
}
