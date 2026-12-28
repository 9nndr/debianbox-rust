//! مصدر صورة سطح المكتب: X11 مباشرة، وإلا VNC، وإلا ملف Xvfb.

use std::path::Path;

use anyhow::Result;

use crate::fb::FrameReader;
use crate::rfb::{Frame, RfbClient};
use crate::x11::X11;

pub enum ScreenSource {
    X11(X11),
    Vnc(RfbClient),
    File(FrameReader),
}

impl ScreenSource {
    /// بيجرّب المصادر بالترتيب: X11 الأول لأنه أسرع وأدق.
    pub fn open(socket: &Path, vnc: &str) -> (Self, String) {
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
            ScreenSource::X11(client) => client.frame().map(Some),
            ScreenSource::Vnc(client) => client.update().map(Some),
            ScreenSource::File(reader) => reader.read(file),
        }
    }

    pub fn is_file(&self) -> bool {
        matches!(self, ScreenSource::File(_))
    }
}
