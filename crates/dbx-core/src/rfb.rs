//! عميل VNC صغير: بيكفي إنه يشوف شاشة X اللي جوه التوزيعة.
//!
//! مش طرفية VNC كاملة: بيتكلم RFB 3.8، أمان None، وترميز Raw بس،
//! وده اللي x11vnc بيفهمه من غير ضغط. اللي بيعرضه هو آخر صورة كاملة.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::path::Path;

use anyhow::{bail, Context, Result};

/// قناة للقراءة والكتابة، عشان نفس الكود يشتغل على TCP أو على سوكت يونكس.
trait Channel: Read + Write {}
impl<T: Read + Write> Channel for T {}

/// إطار واحد جاهز للعرض: RGBA، عرض وارتفاع.
pub struct Frame {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u8>,
}

pub struct RfbClient {
    stream: Box<dyn Channel>,
    width: u16,
    height: u16,
    // الصورة بتتبني على بعضها: كل تحديث بيجيب اللي اتغيّر بس.
    pixels: Vec<u8>,
    first: bool,
}

impl RfbClient {
    /// بيتصل بسيرفر VNC على TCP ويكمّل المصافحة.
    pub fn connect(address: &str) -> Result<Self> {
        let stream = TcpStream::connect(address).with_context(|| format!("الاتصال بـ {address}"))?;
        stream.set_nodelay(true).ok();
        Self::handshake(Box::new(stream))
    }

    /// نفس الحاجة على سوكت يونكس، وده اللي بيشتغل جوه أندرويد من غير شبكة.
    pub fn connect_unix(path: &Path) -> Result<Self> {
        let stream = UnixStream::connect(path)
            .with_context(|| format!("الاتصال بـ {}", path.display()))?;
        Self::handshake(Box::new(stream))
    }

    fn handshake(mut stream: Box<dyn Channel>) -> Result<Self> {

        let mut version = [0u8; 12];
        stream.read_exact(&mut version)?;
        if !version.starts_with(b"RFB ") {
            bail!("مش سيرفر VNC: {:?}", String::from_utf8_lossy(&version));
        }
        stream.write_all(b"RFB 003.008\n")?;

        let mut count = [0u8; 1];
        stream.read_exact(&mut count)?;
        let mut kinds = vec![0u8; count[0] as usize];
        stream.read_exact(&mut kinds)?;
        if !kinds.contains(&1) {
            bail!("السيرفر مش بيقبل من غير كلمة سر");
        }
        stream.write_all(&[1u8])?;

        let mut result = [0u8; 4];
        stream.read_exact(&mut result)?;
        if u32::from_be_bytes(result) != 0 {
            bail!("سيرفر VNC رفض الاتصال");
        }

        stream.write_all(&[1u8])?; // shared

        let mut header = [0u8; 24];
        stream.read_exact(&mut header)?;
        let width = u16::from_be_bytes([header[0], header[1]]);
        let height = u16::from_be_bytes([header[2], header[3]]);
        let name_len = u32::from_be_bytes([header[20], header[21], header[22], header[23]]) as usize;
        let mut name = vec![0u8; name_len];
        if name_len > 0 {
            stream.read_exact(&mut name)?;
        }

        // تنسيق بكسلات بسيط: 32 بت، والشغل في أقل بايت (R,G,B) عشان نحوّله RGBA بسهولة.
        // الرسالة 20 بايت: 4 للرأس و16 لوصف البكسل (بآخرها 3 بايت حشو).
        let mut set_format = vec![0u8, 0, 0, 0];
        set_format.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 0, 8, 16, 0, 0]);
        stream.write_all(&set_format)?;

        // ترميز Raw بس.
        let mut set_encodings = vec![2u8, 0, 0, 1];
        set_encodings.extend_from_slice(&0i32.to_be_bytes());
        stream.write_all(&set_encodings)?;
        stream.flush()?;

        let pixels = vec![0u8; width as usize * height as usize * 4];
        Ok(Self { stream, width, height, pixels, first: true })
    }

    pub fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    /// بيطلب تحديث ويرجّع الإطار اللي وصله.
    pub fn update(&mut self) -> Result<Frame> {
        // أول مرة بنطلب الشاشة كلها، وبعدها اللي اتغيّر بس.
        let incremental = if self.first { 0u8 } else { 1u8 };
        self.first = false;
        let mut request = vec![3u8, incremental];
        request.extend_from_slice(&0u16.to_be_bytes());
        request.extend_from_slice(&0u16.to_be_bytes());
        request.extend_from_slice(&self.width.to_be_bytes());
        request.extend_from_slice(&self.height.to_be_bytes());
        self.stream.write_all(&request)?;
        self.stream.flush()?;

        loop {
            let mut kind = [0u8; 1];
            self.stream.read_exact(&mut kind)?;
            match kind[0] {
                0 => {
                    let mut head = [0u8; 3];
                    self.stream.read_exact(&mut head)?;
                    let rects = u16::from_be_bytes([head[1], head[2]]);
                    for _ in 0..rects {
                        let mut rect = [0u8; 12];
                        self.stream.read_exact(&mut rect)?;
                        let x = u16::from_be_bytes([rect[0], rect[1]]) as usize;
                        let y = u16::from_be_bytes([rect[2], rect[3]]) as usize;
                        let w = u16::from_be_bytes([rect[4], rect[5]]) as usize;
                        let h = u16::from_be_bytes([rect[6], rect[7]]) as usize;
                        let encoding = i32::from_be_bytes([rect[8], rect[9], rect[10], rect[11]]);
                        if encoding != 0 {
                            bail!("ترميز مش مدعوم: {encoding}");
                        }
                        let mut row = vec![0u8; w * 4];
                        for line in 0..h {
                            self.stream.read_exact(&mut row)?;
                            let py = y + line;
                            if py >= self.height as usize {
                                continue;
                            }
                            for column in 0..w {
                                let px = x + column;
                                if px >= self.width as usize {
                                    continue;
                                }
                                let source = column * 4;
                                let target = (py * self.width as usize + px) * 4;
                                self.pixels[target] = row[source];
                                self.pixels[target + 1] = row[source + 1];
                                self.pixels[target + 2] = row[source + 2];
                                self.pixels[target + 3] = 255;
                            }
                        }
                    }
                    return Ok(Frame {
                        width: self.width,
                        height: self.height,
                        pixels: self.pixels.clone(),
                    });
                }
                1 => {
                    let mut head = [0u8; 5];
                    self.stream.read_exact(&mut head)?;
                    let entries = u16::from_be_bytes([head[3], head[4]]) as usize;
                    let mut skip = vec![0u8; entries * 6];
                    self.stream.read_exact(&mut skip)?;
                }
                2 => {}
                3 => {
                    let mut head = [0u8; 7];
                    self.stream.read_exact(&mut head)?;
                    let len = u32::from_be_bytes([head[3], head[4], head[5], head[6]]) as usize;
                    let mut skip = vec![0u8; len];
                    self.stream.read_exact(&mut skip)?;
                }
                other => bail!("رسالة VNC غير معروفة: {other}"),
            }
        }
    }
}
