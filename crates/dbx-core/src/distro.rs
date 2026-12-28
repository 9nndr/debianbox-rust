/// توزيعة واحدة معروضة على المستخدم.
#[derive(Clone, Copy, Debug)]
pub struct Distro {
    pub id: &'static str,
    /// الاسم اللي بيظهر في الواجهة.
    pub name_ar: &'static str,
    /// سطر صغير تحت الاسم.
    pub note_ar: &'static str,
    pub url: &'static str,
    /// نفس التوزيعة لمعمارية x86_64 (المحاكي وأجهزة الكروم).
    pub url_x86_64: &'static str,
    /// حجم التقريب بالكيلوبايت المضغوط.
    pub size_kb: u32,
    /// محتاجة تنزيل طبقة سطح مكتب بعد ما تتسطّب.
    pub desktop_extra: bool,
}

/// التوزيعات المتاحة. الأولى أخف تنزيل فبتظهر أول كارت.
pub const CATALOG: &[Distro] = &[
    Distro {
        id: "ubuntu",
        name_ar: "أوبونتو",
        note_ar: "عيلة دبيان، وأسهل في التسطيب",
        url: "https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.3-base-arm64.tar.gz",
        url_x86_64: "https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.3-base-amd64.tar.gz",
        size_kb: 30_000,
        desktop_extra: true,
    },
    Distro {
        id: "ubuntu-desktop",
        name_ar: "أوبونتو بسطح مكتب",
        note_ar: "XFCE جاهزة — تنزيل واحد وبتفتح على طول",
        url: "https://github.com/9nndr/debianbox-rust/releases/download/desktop-rootfs-v1/ubuntu-xfce-arm64.tar.xz",
        url_x86_64: "https://github.com/9nndr/debianbox-rust/releases/download/desktop-rootfs-v1/ubuntu-xfce-amd64.tar.xz",
        size_kb: 221_634,
        desktop_extra: false,
    },
    Distro {
        id: "debian",
        name_ar: "دبيان",
        note_ar: "دبيان الأصلية، تنزيلها أكبر",
        url: "https://images.linuxcontainers.org/images/debian/bookworm/arm64/default/20261227_05%3A24/rootfs.tar.xz",
        url_x86_64: "https://images.linuxcontainers.org/images/debian/bookworm/amd64/default/20261227_05%3A24/rootfs.tar.xz",
        size_kb: 92_710,
        desktop_extra: true,
    },
    Distro {
        id: "alpine",
        name_ar: "ألباين",
        note_ar: "أصغر حجم وأسرع تشغيل، أدواتها مختلفة",
        url: "https://dl-cdn.alpinelinux.org/alpine/v3.20/releases/aarch64/alpine-minirootfs-3.20.3-aarch64.tar.gz",
        url_x86_64: "https://dl-cdn.alpinelinux.org/alpine/v3.20/releases/x86_64/alpine-minirootfs-3.20.3-x86_64.tar.gz",
        size_kb: 3_409,
        desktop_extra: true,
    },
];

impl Distro {
    /// الرابط المناسب للمعمارية اللي التطبيق شغال عليها.
    ///
    /// التليفون arm64، لكن المحاكي وأجهزة الكروم x86_64. لو نزّلنا صورة
    /// معمارية تانية، الجذر بيتفك تمام بس الصدفة جواه مش بتشتغل.
    pub fn download_url(&self) -> &'static str {
        if cfg!(target_arch = "x86_64") {
            self.url_x86_64
        } else {
            self.url
        }
    }
}

pub fn catalog() -> &'static [Distro] {
    CATALOG
}

pub fn find(id: &str) -> Option<&'static Distro> {
    CATALOG.iter().find(|d| d.id == id)
}
