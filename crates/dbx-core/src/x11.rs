//! عميل X11 صغير: بياخد الشاشة من الخادم نفسه بـ GetImage.
//!
//! الملف اللي Xvfb بيكتبه بيتحدّث ببطء (مرة كل ثانية تقريباً)، فالصورة كانت
//! بتتأخر. القراءة من سوكت X مباشرة بتجيب الشاشة زي ما هي دلوقتي.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

use anyhow::{bail, Context, Result};

use crate::rfb::Frame;

const GET_IMAGE: u8 = 73;

pub struct X11 {
    stream: UnixStream,
    root: u32,
    width: u16,
    height: u16,
    depth: u8,
    bpp: usize,
    scanline_pad: usize,
    lsb_first: bool,
    masks: [(u32, [u8; 256]); 3],
}

fn le16(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn le32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

fn lut(mask: u32) -> (u32, [u8; 256]) {
    let shift = if mask == 0 { 0 } else { mask.trailing_zeros() };
    let max = if mask == 0 { 0 } else { mask >> shift };
    let mut table = [0u8; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = if max == 0 {
            0
        } else {
            ((i as u64 * 255) / max as u64).min(255) as u8
        };
    }
    (shift, table)
}

impl X11 {
    /// بيتصل بالخادم اللي شغال على `path` ويكمّل المصافحة.
    pub fn connect(path: &Path) -> Result<Self> {
        let mut stream = UnixStream::connect(path)
            .with_context(|| format!("اتصال {}", path.display()))?;

        // طلب الإعداد: LSBFirst، إصدار 11.0، من غير مصادقة.
        let mut request = vec![0x6cu8, 0];
        request.extend_from_slice(&11u16.to_le_bytes());
        request.extend_from_slice(&0u16.to_le_bytes());
        request.extend_from_slice(&0u16.to_le_bytes());
        request.extend_from_slice(&0u16.to_le_bytes());
        request.extend_from_slice(&[0, 0]);
        stream.write_all(&request)?;

        let mut head = [0u8; 8];
        stream.read_exact(&mut head)?;
        let extra = le16(&head, 6) as usize * 4;
        let mut data = vec![0u8; extra];
        stream.read_exact(&mut data)?;
        if head[0] != 1 {
            let reason = String::from_utf8_lossy(&data).to_string();
            bail!("خادم X رفض الاتصال: {reason}");
        }

        let vendor_len = le16(&data, 16) as usize;
        let formats = data[21] as usize;
        let lsb_first = data[22] == 0;
        let scanline_pad = data[25] as usize;

        let mut at = 32 + ((vendor_len + 3) / 4) * 4;
        let formats_at = at;
        at += formats * 8;

        // أول شاشة
        let root = le32(&data, at);
        let width = le16(&data, at + 20);
        let height = le16(&data, at + 22);
        let root_visual = le32(&data, at + 32);
        let depth = data[at + 38];
        let depths = data[at + 39] as usize;
        let mut cursor = at + 40;

        let mut masks = [
            lut(0x00ff_0000),
            lut(0x0000_ff00),
            lut(0x0000_00ff),
        ];
        let mut found = false;
        for _ in 0..depths {
            let count = le16(&data, cursor + 2) as usize;
            cursor += 8;
            for _ in 0..count {
                let visual = le32(&data, cursor);
                if visual == root_visual {
                    masks = [
                        lut(le32(&data, cursor + 8)),
                        lut(le32(&data, cursor + 12)),
                        lut(le32(&data, cursor + 16)),
                    ];
                    found = true;
                }
                cursor += 24;
            }
        }
        if !found {
            // مش مشكلة: قناع 24 بت القياسي هو اللي مستخدم فوق.
        }

        // عمق البكسلات من قائمة الصيغ
        let mut bpp = 4;
        for i in 0..formats {
            let f = formats_at + i * 8;
            if data[f] == depth {
                bpp = data[f + 1] as usize / 8;
            }
        }

        Ok(X11 {
            stream,
            root,
            width,
            height,
            depth,
            bpp: bpp.max(1),
            scanline_pad: scanline_pad.max(8),
            lsb_first,
            masks,
        })
    }

    fn row_bytes(&self, width: usize) -> usize {
        let bits = width * self.bpp * 8;
        let pad = self.scanline_pad;
        ((bits + pad - 1) / pad) * pad / 8
    }

    fn pixel(&self, data: &[u8], at: usize) -> u32 {
        match self.bpp {
            4 => {
                let bytes = [data[at], data[at + 1], data[at + 2], data[at + 3]];
                if self.lsb_first {
                    u32::from_le_bytes(bytes)
                } else {
                    u32::from_be_bytes(bytes)
                }
            }
            3 => {
                let bytes = [data[at], data[at + 1], data[at + 2], 0];
                if self.lsb_first {
                    u32::from_le_bytes(bytes)
                } else {
                    u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]])
                }
            }
            _ => 0,
        }
    }

    /// بيطلب شريط أفقي من الشاشة.
    fn strip(&mut self, y: u16, rows: u16) -> Result<Vec<u8>> {
        self.strip_at(0, y, self.width, rows)
    }

    fn strip_at(&mut self, x: u16, y: u16, width: u16, rows: u16) -> Result<Vec<u8>> {
        let mut request = Vec::with_capacity(24);
        request.push(GET_IMAGE);
        request.push(self.depth);
        request.extend_from_slice(&6u16.to_le_bytes());
        request.extend_from_slice(&self.root.to_le_bytes());
        request.extend_from_slice(&(x as i16).to_le_bytes());
        request.extend_from_slice(&(y as i16).to_le_bytes());
        request.extend_from_slice(&width.to_le_bytes());
        request.extend_from_slice(&rows.to_le_bytes());
        request.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        request.push(2); // ZPixmap
        request.extend_from_slice(&[0, 0, 0]);
        self.stream.write_all(&request)?;

        let mut head = [0u8; 32];
        self.stream.read_exact(&mut head)?;
        if head[0] != 1 {
            let hex: Vec<String> = request.iter().map(|b| format!("{b:02x}")).collect();
            bail!(
                "GetImage اترفض: kind {:#x} code {} bad {} major {} minor {} ({}+{} rows) req [{}]",
                head[0],
                head[1],
                le32(&head, 4),
                head[10],
                le16(&head, 8),
                width,
                rows,
                hex.join(" ")
            );
        }
        let len = le32(&head, 4) as usize * 4;
        let mut data = vec![0u8; len];
        self.stream.read_exact(&mut data)?;
        Ok(data)
    }

    pub fn describe(&self) -> String {
        format!(
            "root {:#x} {}x{} depth {} bpp {} pad {} lsb {} masks {:#x}/{:#x}/{:#x}",
            self.root,
            self.width,
            self.height,
            self.depth,
            self.bpp,
            self.scanline_pad,
            self.lsb_first,
            self.masks[0].0,
            self.masks[1].0,
            self.masks[2].0
        )
    }

    pub fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    /// بيقرا الشاشة كلها دلوقتي ويرجّعها RGBA.
    ///
    /// بنقسّمها شرايط: الخادم بيرفض طلب صورة كبيرة مرة واحدة.
    pub fn frame(&mut self) -> Result<Frame> {
        let width = self.width as usize;
        let height = self.height as usize;
        let mut pixels = vec![0u8; width * height * 4];
        let strip = 100usize;
        let mut y0 = 0usize;
        while y0 < height {
            let rows = strip.min(height - y0);
            let data = match self.strip(y0 as u16, rows as u16) {
                Ok(data) => data,
                Err(err) => {
                    // نجرب صورة صغيرة: لو نجحت يبقى الخادم بيرفض الحجم الكبير بس.
                    let probe = self.strip_at(0, 0, 16, 16);
                    match probe {
                        Ok(small) => bail!("{err} (لكن 16x16 نجحت: {} بايت)", small.len()),
                        Err(small_err) => bail!("{err} (و16x16 كمان فشلت: {small_err})"),
                    }
                }
            };
            let row_bytes = self.row_bytes(width);
            if data.len() < row_bytes * rows {
                bail!("بيانات الشاشة ناقصة: {} < {}", data.len(), row_bytes * rows);
            }
            for y in 0..rows {
                let row = y * row_bytes;
                let out = ((y0 + y) * width) * 4;
                for x in 0..width {
                    let at = row + x * self.bpp;
                    let value = self.pixel(&data, at);
                    let target = out + x * 4;
                    pixels[target] = self.masks[0].1[((value >> self.masks[0].0) & 0xff) as usize];
                    pixels[target + 1] =
                        self.masks[1].1[((value >> self.masks[1].0) & 0xff) as usize];
                    pixels[target + 2] =
                        self.masks[2].1[((value >> self.masks[2].0) & 0xff) as usize];
                    pixels[target + 3] = 255;
                }
            }
            y0 += rows;
        }

        Ok(Frame {
            width: self.width,
            height: self.height,
            pixels,
        })
    }
}
