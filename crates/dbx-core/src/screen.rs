//! مصدر صورة سطح المكتب: X11 مباشرة، وإلا VNC، وإلا ملف Xvfb.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::fb::FrameReader;
use crate::rfb::{Frame, RfbClient};
use crate::x11::X11;

/// إطارات بيكتبها المساعد اللي جوه التوزيعة: رأس 12 بايت (عرض، ارتفاع، رقم) وبعده RGBA.
pub struct Frames {
    path: PathBuf,
    seq: u32,
}

impl Frames {
    pub fn open(path: PathBuf) -> Self {
        Frames { path, seq: 0 }
    }

    fn read(&mut self) -> Result<Option<Frame>> {
        let data = std::fs::read(&self.path)?;
        if data.len() < 12 {
            return Ok(None);
        }
        let width = u16::from_le_bytes([data[0], data[1]]);
        let height = u16::from_le_bytes([data[2], data[3]]);
        let seq = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        if seq == self.seq {
            return Ok(None);
        }
        let need = width as usize * height as usize * 4;
        if data.len() < 12 + need {
            return Ok(None);
        }
        self.seq = seq;
        Ok(Some(Frame {
            width,
            height,
            pixels: data[12..12 + need].to_vec(),
        }))
    }
}

pub enum ScreenSource {
    Frames(Frames),
    X11(X11),
    Vnc(RfbClient),
    File(FrameReader),
}

impl ScreenSource {
    /// بيجرّب المصادر بالترتيب: X11 الأول لأنه أسرع وأدق.
    pub fn open(frames: &Path, vnc: &str) -> (Self, String) {
        if frames.is_file() {
            return (ScreenSource::Frames(Frames::open(frames.to_path_buf())), "frames".into());
        }
        let mut notes = String::new();
        match RfbClient::connect(vnc) {
            Ok(client) => return (ScreenSource::Vnc(client), "vnc".into()),
            Err(err) => notes.push_str(&format!("vnc: {err:#}; ")),
        }
        (ScreenSource::File(FrameReader::new()), notes)
    }

    #[allow(dead_code)]
    fn open_with_x11(socket: &Path, vnc: &str) -> (Self, String) {
        let mut notes = String::new();
        match X11::connect(socket) {
            Ok(client) => return (ScreenSource::X11(client), "x11".into()),
            Err(err) => notes.push_str(&format!("x11: {err:#}; ")),
        }
        match RfbClient::connect(vnc) {
            Ok(client) => return (ScreenSource::Vnc(client), "vnc".into()),
            Err(err) => notes.push_str(&format!("vnc: {err:#}; ")),
        }
        (ScreenSource::File(FrameReader::new()), notes)
    }

    pub fn next(&mut self, file: &Path) -> Result<Option<Frame>> {
        match self {
            ScreenSource::Frames(reader) => reader.read(),
            ScreenSource::X11(client) => client.frame().map(Some),
            ScreenSource::Vnc(client) => client.update().map(Some),
            ScreenSource::File(reader) => reader.read(file),
        }
    }

    pub fn is_file(&self) -> bool {
        matches!(self, ScreenSource::File(_) | ScreenSource::Vnc(_))
    }
}
