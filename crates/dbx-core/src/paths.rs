use std::path::{Path, PathBuf};

/// كل المسارات اللي التطبيق بيشتغل عليها.
///
/// على أندرويد بيتعمله من مسار ملفات التطبيق اللي بيجي من الجافا، وعلى سطح
/// المكتب من مجلد المستخدم، عشان القلب يشتغل ويتجرب من غير تليفون.
#[derive(Clone, Debug)]
pub struct Paths {
    base: PathBuf,
    native_lib_dir: Option<PathBuf>,
}

impl Paths {
    pub fn new(base: impl Into<PathBuf>, native_lib_dir: Option<PathBuf>) -> Self {
        Self { base: base.into(), native_lib_dir }
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    /// مكان التوزيعات المنزّلة.
    pub fn distros_dir(&self) -> PathBuf {
        self.base.join("distros")
    }

    /// مكان توزيعة واحدة.
    pub fn rootfs(&self, distro_id: &str) -> PathBuf {
        self.distros_dir().join(distro_id).join("rootfs")
    }

    /// ملف مؤقت للتنزيل، وبعده بيتحول لمكانه النهائي.
    pub fn download_tmp(&self, distro_id: &str) -> PathBuf {
        self.distros_dir().join(distro_id).join("rootfs.part")
    }

    pub fn is_installed(&self, distro_id: &str) -> bool {
        self.rootfs(distro_id).join(".dbx-ready").is_file()
    }

    /// أداة من الأدوات اللي بتيجي جوه التطبيق نفسه.
    ///
    /// على أندرويد الأدوات بتتحط في مجلد المكتبات الأصلية لأن أندرويد بيمنع
    /// تشغيل أي ملف من مجلد بيانات التطبيق من إصدار 10.
    pub fn tool(&self, name: &str) -> PathBuf {
        match &self.native_lib_dir {
            Some(dir) => dir.join(format!("lib{name}.so")),
            None => PathBuf::from(name),
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(self.distros_dir())
    }
}
