//! قلب DebianBox: كل حاجة محتاجة تعمل شغل، من غير أي واجهة.
//!
//! الواجهة بتنده على الدوال اللي هنا، فتقدر تتبدل من Slint لـ Compose من غير
//! ما يتغير أي حاجة في القلب.

pub mod backup;
pub mod distro;
pub mod fb;
pub mod install;
pub mod paths;
pub mod proot;
pub mod rfb;
pub mod screen;
pub mod x11;
pub mod settings;
pub mod term;
pub mod pty;

pub use distro::{catalog, Distro};
pub use install::{install_distro, InstallProgress};
pub use paths::Paths;
pub use proot::ProotLauncher;
pub use rfb::{Frame, RfbClient};
pub use screen::ScreenSource;
pub use x11::X11;
pub use term::TerminalFilter;
