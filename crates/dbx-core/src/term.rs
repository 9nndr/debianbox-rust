//! تنقية مخرجات الطرفية قبل ما تتعرض على الشاشة.
//!
//! الصدفة بتبعت تسلسلات تحكم (ألوان، تحريك المؤشر، استعلام عن موضع المؤشر)
//! والواجهة عندنا نص عادي مش طرفية كاملة، فلو سيبناها زي ما هي المستخدم هيشوف
//! `[]6n` وسط السطر. هنا بنشيل التسلسلات، وبنرد على استعلام موضع المؤشر برد
//! بسيط عشان الصدفة ما تفضلش مستنية.

/// حالة القراءة بين الأجزاء، لأن التسلسل ممكن يتقسم على قراءتين.
#[derive(Default)]
pub struct TerminalFilter {
    state: State,
    pending_utf8: Vec<u8>,
    after_cr: bool,
}

#[derive(Default, PartialEq)]
enum State {
    #[default]
    Ground,
    Esc,
    Csi(Vec<u8>),
    Osc,
    OscEsc,
}

impl TerminalFilter {
    pub fn new() -> Self {
        Self::default()
    }

    /// بياخد اللي اتقرأ من الطرفية، بيضيف اللي يتعرض في `out`،
    /// وبيحط أي رد لازم يتبعت للطرفية في `reply`.
    pub fn feed(&mut self, input: &[u8], out: &mut String, reply: &mut Vec<u8>) {
        for &byte in input {
            match std::mem::take(&mut self.state) {
                State::Ground => self.ground(byte, out),
                State::Esc => match byte {
                    b'[' => self.state = State::Csi(Vec::new()),
                    b']' => self.state = State::Osc,
                    _ => self.state = State::Ground,
                },
                State::Csi(mut seen) => {
                    if (0x40..=0x7e).contains(&byte) {
                        if byte == b'n' && seen == b"6" {
                            // استعلام موضع المؤشر: بنرد بأول سطر وأول عمود.
                            reply.extend_from_slice(b"\x1b[1;1R");
                        }
                        self.state = State::Ground;
                    } else {
                        if seen.len() < 32 {
                            seen.push(byte);
                        }
                        self.state = State::Csi(seen);
                    }
                }
                State::Osc => match byte {
                    0x07 => self.state = State::Ground,
                    0x1b => self.state = State::OscEsc,
                    _ => self.state = State::Osc,
                },
                State::OscEsc => {
                    self.state = if byte == b'\\' { State::Ground } else { State::Osc };
                }
            }
        }
    }

    fn ground(&mut self, byte: u8, out: &mut String) {
        self.state = State::Ground;
        match byte {
            0x1b => {
                self.flush_utf8(out);
                self.state = State::Esc;
            }
            b'\r' => {
                self.flush_utf8(out);
                self.after_cr = true;
            }
            b'\n' => {
                self.flush_utf8(out);
                out.push('\n');
                self.after_cr = false;
            }
            0x08 => {
                self.flush_utf8(out);
                out.pop();
            }
            b'\t' => {
                self.flush_utf8(out);
                out.push_str("    ");
            }
            0x00..=0x1f | 0x7f => {
                self.flush_utf8(out);
            }
            _ => {
                if self.after_cr {
                    out.push('\n');
                    self.after_cr = false;
                }
                self.push_utf8(byte, out);
            }
        }
    }

    fn push_utf8(&mut self, byte: u8, out: &mut String) {
        self.pending_utf8.push(byte);
        match std::str::from_utf8(&self.pending_utf8) {
            Ok(text) => {
                out.push_str(text);
                self.pending_utf8.clear();
            }
            Err(err) if err.error_len().is_none() => {}
            Err(_) => {
                out.push('\u{fffd}');
                self.pending_utf8.clear();
            }
        }
    }

    fn flush_utf8(&mut self, out: &mut String) {
        if !self.pending_utf8.is_empty() {
            out.push_str(&String::from_utf8_lossy(&self.pending_utf8));
            self.pending_utf8.clear();
        }
    }
}
