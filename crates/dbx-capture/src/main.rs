//! بياخد شاشة Xvfb من الخادم نفسه (GetImage) ويكتبها ملف في المجلد المشترك.
//!
//! بيشتغل جوه التوزيعة تحت proot، لأن الطلب من بره proot بيرجع بخطأ من الخادم.
//! التطبيق بيقرا الملف ويعرضه، فالصورة بتتحدّث أسرع بكتير من ملف Xvfb.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const GET_IMAGE: u8 = 73;

#[derive(Clone, Copy, Debug)]
enum Tail {
    Mask(u32),
    Format(u8),
}

#[derive(Clone, Copy, Debug)]
struct Variant {
    len: u16,
    tail: Tail,
}

const VARIANTS: [Variant; 4] = [
    Variant { len: 5, tail: Tail::Format(2) },
    Variant { len: 5, tail: Tail::Format(1) },
    Variant { len: 5, tail: Tail::Mask(0x00ff_ffff) },
    Variant { len: 6, tail: Tail::Mask(0xffff_ffff) },
];

struct Client {
    variant: Variant,
    stream: UnixStream,
    root: u32,
    width: u16,
    height: u16,
    depth: u8,
    bpp: usize,
    pad: usize,
    lsb: bool,
}

fn le16(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn le32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

impl Client {
    fn connect(path: &Path) -> Result<Self, String> {
        let mut stream =
            UnixStream::connect(path).map_err(|e| format!("connect {}: {e}", path.display()))?;

        let mut request = vec![0x6cu8, 0];
        request.extend_from_slice(&11u16.to_le_bytes());
        request.extend_from_slice(&0u16.to_le_bytes());
        request.extend_from_slice(&0u16.to_le_bytes());
        request.extend_from_slice(&0u16.to_le_bytes());
        request.extend_from_slice(&[0, 0]);
        stream.write_all(&request).map_err(|e| e.to_string())?;

        let mut head = [0u8; 8];
        stream.read_exact(&mut head).map_err(|e| e.to_string())?;
        let extra = le16(&head, 6) as usize * 4;
        let mut data = vec![0u8; extra];
        stream.read_exact(&mut data).map_err(|e| e.to_string())?;
        if head[0] != 1 {
            return Err(format!("setup refused: {}", String::from_utf8_lossy(&data)));
        }

        let vendor_len = le16(&data, 16) as usize;
        let formats = data[21] as usize;
        let lsb = data[22] == 0;
        let pad = data[25] as usize;
        let mut at = 32 + ((vendor_len + 3) / 4) * 4;
        let formats_at = at;
        at += formats * 8;

        let root = le32(&data, at);
        let width = le16(&data, at + 20);
        let height = le16(&data, at + 22);
        let depth = data[at + 38];
        let mut bpp = 4;
        for i in 0..formats {
            let f = formats_at + i * 8;
            if data[f] == depth {
                bpp = (data[f + 1] as usize / 8).max(1);
            }
        }

        Ok(Client {
            variant: VARIANTS[0],
            stream,
            root,
            width,
            height,
            depth,
            bpp,
            pad: pad.max(8),
            lsb,
        })
    }

    /// بيجرّب طلبات صغيرة ويعرف أي صيغة الخادم بيقبلها.
    fn probe(path: &Path) -> (String, Option<Variant>) {
        let mut report = String::new();
        let mut chosen = None;
        // GetGeometry على الجذر: لو ده فشل يبقى الاتصال نفسه هو المشكلة.
        if let Ok(mut c) = Client::connect(path) {
            let mut req = vec![14u8, 0];
            req.extend_from_slice(&2u16.to_le_bytes());
            req.extend_from_slice(&c.root.to_le_bytes());
            if c.stream.write_all(&req).is_ok() {
                let mut head = [0u8; 32];
                match c.stream.read_exact(&mut head) {
                    Ok(()) => report.push_str(&format!(
                        "geometry: kind {} code {}\n",
                        head[0], head[1]
                    )),
                    Err(err) => report.push_str(&format!("geometry read: {err}\n")),
                }
            }
        }
        for (i, v) in VARIANTS.iter().enumerate() {
            match Client::connect(path) {
                Ok(mut c) => {
                    c.variant = *v;
                    match c.strip(0, 16) {
                        Ok(data) => {
                            report.push_str(&format!(
                                "variant {i} {v:?}: ok {} bytes\n",
                                data.len()
                            ));
                            if chosen.is_none() {
                                chosen = Some(*v);
                            }
                        }
                        Err(err) => report.push_str(&format!("variant {i} {v:?}: {err}\n")),
                    }
                }
                Err(err) => report.push_str(&format!("variant {i}: connect {err}\n")),
            }
        }
        (report, chosen)
    }

    fn row_bytes(&self) -> usize {
        let bits = self.width as usize * self.bpp * 8;
        ((bits + self.pad - 1) / self.pad) * self.pad / 8
    }

    /// بيقرا الشاشة كلها كـ RGBA. بيرجّع (عرض، ارتفاع، بكسل).
    fn frame(&mut self) -> Result<(u16, u16, Vec<u8>), String> {
        let width = self.width as usize;
        let height = self.height as usize;
        let row_bytes = self.row_bytes();
        let mut pixels = vec![0u8; width * height * 4];

        let step = 120usize;
        let mut y0 = 0usize;
        while y0 < height {
            let rows = step.min(height - y0);
            let data = self.strip(y0 as u16, rows as u16)?;
            if data.len() < row_bytes * rows {
                return Err(format!(
                    "short strip: {} < {}",
                    data.len(),
                    row_bytes * rows
                ));
            }
            for y in 0..rows {
                let row = y * row_bytes;
                let out = (y0 + y) * width * 4;
                for x in 0..width {
                    let at = row + x * self.bpp;
                    let value = match self.bpp {
                        4 => {
                            let b = [data[at], data[at + 1], data[at + 2], data[at + 3]];
                            if self.lsb {
                                u32::from_le_bytes(b)
                            } else {
                                u32::from_be_bytes(b)
                            }
                        }
                        3 => {
                            let b = [data[at], data[at + 1], data[at + 2], 0];
                            if self.lsb {
                                u32::from_le_bytes(b)
                            } else {
                                u32::from_be_bytes([0, b[0], b[1], b[2]])
                            }
                        }
                        _ => 0,
                    };
                    let t = out + x * 4;
                    pixels[t] = ((value & 0x00ff_0000) >> 16) as u8;
                    pixels[t + 1] = ((value & 0x0000_ff00) >> 8) as u8;
                    pixels[t + 2] = (value & 0x0000_00ff) as u8;
                    pixels[t + 3] = 255;
                }
            }
            y0 += rows;
        }

        Ok((self.width, self.height, pixels))
    }

    fn strip(&mut self, y: u16, rows: u16) -> Result<Vec<u8>, String> {
        let mut request = Vec::with_capacity(24);
        request.push(GET_IMAGE);
        request.push(self.depth);
        request.extend_from_slice(&self.variant.len.to_le_bytes());
        request.extend_from_slice(&self.root.to_le_bytes());
        request.extend_from_slice(&0i16.to_le_bytes());
        request.extend_from_slice(&(y as i16).to_le_bytes());
        request.extend_from_slice(&self.width.to_le_bytes());
        request.extend_from_slice(&rows.to_le_bytes());
        match self.variant.tail {
            Tail::Mask(mask) => request.extend_from_slice(&mask.to_le_bytes()),
            Tail::Format(format) => {
                request.push(format);
                request.extend_from_slice(&[0, 0, 0]);
            }
        }
        if self.variant.len >= 6 {
            request.push(2);
            request.extend_from_slice(&[0, 0, 0]);
        }
        self.stream.write_all(&request).map_err(|e| e.to_string())?;

        let mut head = [0u8; 32];
        self.stream.read_exact(&mut head).map_err(|e| e.to_string())?;
        if head[0] != 1 {
            return Err(format!(
                "GetImage refused: kind {} code {} major {}",
                head[0], head[1], head[10]
            ));
        }
        let len = le32(&head, 4) as usize * 4;
        let mut data = vec![0u8; len];
        self.stream.read_exact(&mut data).map_err(|e| e.to_string())?;
        Ok(data)
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.to_path_buf();
    tmp.set_extension("tmp");
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_data().ok();
    }
    std::fs::rename(&tmp, path)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out_dir = PathBuf::from(args.next().unwrap_or_else(|| "/root/shared".into()));
    let fps: u64 = args.next().and_then(|v| v.parse().ok()).unwrap_or(20);
    let socket = PathBuf::from(
        args
            .next()
            .unwrap_or_else(|| "/tmp/.X11-unix/X1".into()),
    );
    let _ = std::fs::create_dir_all(&out_dir);
    let frame_path = out_dir.join("frame.rgba");
    let log_path = out_dir.join("cap.log");
    let mut seq: u32 = 0;
    let (probe, chosen) = Client::probe(&socket);
    let _ = std::fs::write(out_dir.join("cap.probe"), &probe);
    let mut last: Vec<u8> = Vec::new();

    loop {
        let mut client = match Client::connect(&socket) {
            Ok(mut client) => {
                if let Some(v) = chosen {
                    client.variant = v;
                }
                client
            }
            Err(err) => {
                let _ = std::fs::write(&log_path, format!("connect: {err}\n"));
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
        };
        let _ = std::fs::write(
            &log_path,
            format!(
                "ready {}x{} depth {} bpp {}\n",
                client.width, client.height, client.depth, client.bpp
            ),
        );

        loop {
            let started = Instant::now();
            match client.frame() {
                Ok((width, height, pixels)) => {
                    if pixels != last {
                        let mut payload = Vec::with_capacity(12 + pixels.len());
                        seq = seq.wrapping_add(1);
                        payload.extend_from_slice(&width.to_le_bytes());
                        payload.extend_from_slice(&height.to_le_bytes());
                        payload.extend_from_slice(&seq.to_le_bytes());
                        payload.extend_from_slice(&pixels);
                        if let Err(err) = write_atomic(&frame_path, &payload) {
                            let _ = std::fs::write(&log_path, format!("write: {err}\n"));
                        }
                        last = pixels;
                    }
                }
                Err(err) => {
                    let _ = std::fs::write(&log_path, format!("frame: {err}\n"));
                    break;
                }
            }
            let spent = started.elapsed();
            let budget = Duration::from_millis(1000 / fps.max(1));
            if spent < budget {
                std::thread::sleep(budget - spent);
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}
