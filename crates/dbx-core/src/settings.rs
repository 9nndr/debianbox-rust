use std::fs;
use std::path::Path;

/// إعدادات التطبيق: الثيم وحجم الخط. بتتحفظ في ملف صغير جنب بيانات التطبيق.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub light: bool,
    /// 0 صغير، 1 وسط، 2 كبير.
    pub font_step: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self { light: false, font_step: 1 }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut settings = Settings::default();
        let Ok(text) = fs::read_to_string(path) else {
            return settings;
        };
        for line in text.lines() {
            let line = line.trim();
            if let Some(value) = line.strip_prefix("light=") {
                settings.light = value.trim() == "1";
            }
            if let Some(value) = line.strip_prefix("font=") {
                settings.font_step = value.trim().parse().unwrap_or(1).min(2);
            }
        }
        settings
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(
            path,
            format!("light={}\nfont={}\n", u8::from(self.light), self.font_step),
        )
    }

    pub fn font_scale(&self) -> f32 {
        match self.font_step {
            0 => 0.88,
            2 => 1.16,
            _ => 1.0,
        }
    }
}

/// حجم مجلد على التخزين بالبايت.
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            total += dir_size(&entry.path());
        } else {
            total += meta.len();
        }
    }
    total
}
