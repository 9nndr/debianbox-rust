use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result};

use crate::paths::Paths;

/// بيبني أمر proot اللي بيشغل التوزيعة.
///
/// proot بيشتغل من غير روت: هو بيعمل chroot في مساحة المستخدم بالـ ptrace،
/// والخيار 0- بيخلي المستخدم يشوف نفسه root جوه التوزيعة.
pub struct ProotLauncher {
    paths: Paths,
}

impl ProotLauncher {
    pub fn new(paths: Paths) -> Self {
        Self { paths }
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn proot_binary(&self) -> PathBuf {
        self.paths.tool("proot")
    }

    /// الأجزاء الثابتة من الأمر: التوزيعة والمجلدات المربوطة.
    fn base_args(&self, distro_id: &str) -> Result<Vec<String>> {
        let rootfs = self.paths.rootfs(distro_id);
        if !rootfs.is_dir() {
            anyhow::bail!("التوزيعة {distro_id} مش متسطبة");
        }
        let shared = self.paths.base().join("shared");
        std::fs::create_dir_all(&shared).ok();

        let mut args: Vec<String> = vec![
            "--link2symlink".into(),
            "-0".into(),
            "-r".into(),
            rootfs.display().to_string(),
        ];
        for mount in ["/dev", "/proc", "/sys"] {
            args.push("-b".into());
            args.push(mount.into());
        }
        args.push("-b".into());
        args.push(format!("{}:/root/shared", shared.display()));
        args.push("-w".into());
        args.push("/root".into());
        args.push("/usr/bin/env".into());
        args.push("-i".into());
        for pair in [
            "HOME=/root",
            "TERM=xterm-256color",
            "LANG=C.UTF-8",
            "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        ] {
            args.push(pair.into());
        }
        Ok(args)
    }

    /// أمر بيجهّز سطح المكتب جوه التوزيعة: شاشة X وهمية، مدير نوافذ، وسيرفر VNC.
    ///
    /// التسطيب بيحصل أول مرة بس، وبعده بيتشغّل اللي موجود. السكربت بيفضل عايش
    /// طول ما الشاشة شغالة، فقتله بيقفل السطح كله.
    pub fn desktop_command(&self, distro_id: &str) -> Result<Command> {
        let mut args = self.base_args(distro_id)?;
        args.push("/bin/sh".into());
        args.push("-c".into());
        args.push(DESKTOP_SCRIPT.into());
        Ok(self.command_with(args))
    }

    /// أمر صدفة تفاعلية جوه التوزيعة.
    pub fn shell_command(&self, distro_id: &str) -> Result<Command> {
        let mut args = self.base_args(distro_id)?;
        args.push("/bin/sh".into());
        args.push("-l".into());
        Ok(self.command_with(args))
    }

    /// يشغل أمر واحد جوه التوزيعة ويرجّع مخرجاته.
    pub fn run_once(&self, distro_id: &str, program: &[&str]) -> Result<String> {
        let mut args = self.base_args(distro_id)?;
        for part in program {
            args.push((*part).into());
        }
        let output = self
            .command_with(args)
            .output()
            .context("تشغيل الأمر جوه التوزيعة")?;
        if !output.status.success() {
            anyhow::bail!("الأمر فشل: {}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn command_with(&self, args: Vec<String>) -> Command {
        let mut command = Command::new(self.proot_binary());
        command.args(args);
        let tmp = self.paths.base().join("tmp");
        std::fs::create_dir_all(&tmp).ok();
        command.env("PROOT_TMP_DIR", &tmp);
        command.env("PROOT_NO_SECCOMP", "1");
        // proot بيحتاج الـ loader بتاعه على مسار معروف وبياخده من متغير بيئة.
        // على أندرويد لازم يكون جوه مجلد المكتبات الأصلية عشان يسمح بتشغيله.
        let loader = self.paths.tool("proot-loader");
        if loader.is_file() {
            command.env("PROOT_LOADER", &loader);
        }
        command
    }
}

/// بيجهّز ويشغّل سطح مكتب بسيط جوه التوزيعة.
const DESKTOP_SCRIPT: &str = r#"
set -e
if command -v apk >/dev/null 2>&1; then
  echo "desktop: apk packages"
  apk add --no-cache xorg-server-xvfb x11vnc xfce4 xfce4-terminal dbus 2>&1 | tail -5 || true
elif command -v apt-get >/dev/null 2>&1; then
  echo "desktop: apt packages"
  export DEBIAN_FRONTEND=noninteractive
  apt-get update 2>&1 | tail -3 || true
  apt-get install -y xvfb x11vnc xfce4 xfce4-terminal dbus-x11 2>&1 | tail -5 || true
fi
export DISPLAY=:1
command -v Xvfb || echo "desktop: Xvfb missing"
Xvfb :1 -screen 0 800x600x24 -nolisten tcp &
XVFB=$!
sleep 2
if command -v xfce4-session >/dev/null 2>&1; then
  echo "desktop: xfce4-session"
  dbus-run-session -- xfce4-session &
else
  echo "desktop: openbox fallback"
  openbox &
  xterm -geometry 90x28 &
fi
command -v x11vnc || echo "desktop: x11vnc missing"
x11vnc -display :1 -nopw -forever -shared -rfbport 5900 -quiet -noxdamage &
sleep 1
echo "desktop: ready"
wait $XVFB
"#;
