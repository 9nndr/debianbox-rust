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
# كل مخرجات السكربت بتروح لملف في المجلد المشترك، عشان مفيش logcat للستداوت.
mkdir -p /root/shared 2>/dev/null
exec >>/root/shared/desktop.log 2>&1
echo "--- desktop $(date) ---"
echo "kernel: $(uname -a)"
if mv /etc/hostname /etc/hostname.dbx 2>/dev/null; then
  echo "rename: ok"
  mv /etc/hostname.dbx /etc/hostname 2>/dev/null
else
  echo "rename: FAILED"
fi
export DEBIAN_FRONTEND=noninteractive
log() { echo "desktop: $*"; }

# جوه proot مفيش systemd، و/etc/resolv.conf ممكن يكون فاضي فالتنزيل بيفشل.
if [ ! -s /etc/resolv.conf ]; then
  printf 'nameserver 1.1.1.1\nnameserver 8.8.8.8\n' > /etc/resolv.conf
  log "wrote resolv.conf"
fi
# نمنع أي حزمة تحاول تشغّل خدمة وقت التسطيب.
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d 2>/dev/null
chmod +x /usr/sbin/policy-rc.d 2>/dev/null
# جوه proot ملفات كاش apt بتفشل في rename، فبنطفيها خالص.
mkdir -p /etc/apt/apt.conf.d 2>/dev/null
printf 'Dir::Cache::pkgcache "";\nDir::Cache::srcpkgcache "";\n' > /etc/apt/apt.conf.d/99dbx-nocache

if command -v xfce4-session >/dev/null 2>&1; then
  log "desktop already in the image"
elif command -v apt-get >/dev/null 2>&1; then
  log "apt path"
  if [ -z "$(grep -rhs '^[[:space:]]*deb ' /etc/apt/sources.list /etc/apt/sources.list.d/ 2>/dev/null)$(grep -rhs '^URIs:' /etc/apt/sources.list.d/ 2>/dev/null)" ]; then
    . /etc/os-release 2>/dev/null
    CODE=${VERSION_CODENAME:-bookworm}
    log "adding apt sources for ${ID:-debian} $CODE"
    if [ "${ID:-debian}" = "ubuntu" ]; then
      printf 'Types: deb\nURIs: http://archive.ubuntu.com/ubuntu/\nSuites: %s %s-updates %s-security\nComponents: main universe restricted multiverse\n' "$CODE" "$CODE" "$CODE" > /etc/apt/sources.list.d/dbx.sources
    else
      printf 'deb http://deb.debian.org/debian %s main contrib non-free non-free-firmware\ndeb http://deb.debian.org/debian %s-updates main\ndeb http://security.debian.org/debian-security %s-security main\n' "$CODE" "$CODE" "$CODE" > /etc/apt/sources.list
    fi
  fi
  apt-get update -o Acquire::Retries=3 2>&1 | tail -3
  apt-get install -y -o Dpkg::Options::=--force-confold -o Dpkg::Use-Pty=0 --no-install-recommends \
    xvfb x11vnc dbus dbus-x11 xfce4-session xfwm4 xfce4-panel xfce4-settings xfce4-terminal thunar fonts-dejavu-core 2>&1 | tail -25
  log "apt done"
elif command -v apk >/dev/null 2>&1; then
  log "apk path"
  apk add --no-cache xorg-server-xvfb x11vnc dbus xfce4-session xfwm4 xfce4-panel xfce4-settings xfce4-terminal thunar font-dejavu 2>&1 | tail -8
  log "apk done"
fi

export DISPLAY=:1
Xvfb :1 -screen 0 800x600x24 -nolisten tcp -fbdir /root/shared >/dev/null 2>&1 &
XVFB=$!
sleep 2
# مساعد الشاشة: بيقرا X11 من جوه التوزيعة وبيكتب الإطارات في المجلد المشترك.
if [ -x /root/dbxcap ]; then
  /root/dbxcap /root/shared 20 /tmp/.X11-unix/X1 >/root/shared/cap.out 2>&1 &
  CAP=$!
  log "capture helper on"
  sleep 3
  if kill -0 $CAP 2>/dev/null; then
    log "capture alive"
  else
    log "capture died"
  fi
  if [ -e /root/shared/cap.log ]; then
    echo "cap log: $(head -2 /root/shared/cap.log | tr '\n' ' ')" >> /root/shared/desktop.log
  else
    log "no cap log"
  fi
  if [ -e /root/shared/cap.out ]; then
    echo "cap out: $(head -3 /root/shared/cap.out | tr '\n' ' ')" >> /root/shared/desktop.log
  fi
else
  log "capture helper missing"
fi
# VNC على اللوكال هوست: التطبيق بيقرا الشاشة منه أسرع بكتير من ملف Xvfb.
if command -v x11vnc >/dev/null 2>&1; then
  # x11vnc بيموت أحياناً وهو بيقوم، فبنعيد تشغيله لحد ما يثبت.
  (
    i=0
    while [ $i -lt 40 ]; do
      x11vnc -display :1 -rfbport 5900 -localhost -forever -shared -nopw -norc -noxinerama -noxdamage -o /root/shared/x11vnc.log >>/root/shared/x11vnc.out 2>&1
      echo "vnc exit $? at $(date +%s)" >> /root/shared/desktop.log
      i=$((i+1))
      sleep 1
    done
  ) &
  log "vnc on 5900"
  sleep 2
  if [ -e /root/shared/x11vnc.log ]; then log "vnc log ok"; fi
else
  log "x11vnc missing"
fi
sleep 1
if command -v xfce4-session >/dev/null 2>&1; then
  log "xfce4-session ok"
  if command -v dbus-run-session >/dev/null 2>&1; then
    dbus-run-session -- xfce4-session >/dev/null 2>&1 &
  else
    log "dbus-run-session missing"
    xfce4-session >/dev/null 2>&1 &
  fi
else
  log "xfce4-session missing"
  if command -v openbox >/dev/null 2>&1; then
    openbox >/dev/null 2>&1 &
  fi
fi
sleep 4
# قناة الإدخال: التطبيق بيكتب أوامر في الملف، والمساعد بينفّذها بـ xdotool.
: > /root/shared/input.log 2>/dev/null
if command -v xdotool >/dev/null 2>&1; then
  log "input channel on"
  (
    tail -n 0 -f /root/shared/input.log 2>/dev/null | while IFS= read -r line; do
      echo "input: $line" >> /root/shared/desktop.log
      case "$line" in
        "m "*) xdotool mousemove ${line#m } 2>&1 | tail -1 >> /root/shared/desktop.log ;;
        "click1") xdotool click 1 2>&1 | tail -1 >> /root/shared/desktop.log ;;
        "click3") xdotool click 3 2>&1 | tail -1 >> /root/shared/desktop.log ;;
        "t "*) xdotool type --delay 60 -- "${line#t }" 2>&1 | tail -1 >> /root/shared/desktop.log ;;
        "k "*) xdotool key -- "${line#k }" 2>&1 | tail -1 >> /root/shared/desktop.log ;;
      esac
    done
  ) &
else
  log "xdotool missing"
fi
# نافذة طرفية جوه السطح عشان يبان إن الكتابة بتوصل.
if command -v xfce4-terminal >/dev/null 2>&1; then
  (
    sleep 5
    xfce4-terminal --geometry=80x24 >/dev/null 2>&1 &
    sleep 6
    # نخلّي التركيز على الطرفية عشان الكتابة تدخلها.
    wid=$(xdotool search --class xfce4-terminal 2>/dev/null | head -1)
    if [ -n "$wid" ]; then
      xdotool windowactivate "$wid" >/dev/null 2>&1
      xdotool windowfocus "$wid" >/dev/null 2>&1
      echo "input: terminal focused" >> /root/shared/desktop.log
    fi
  ) &
fi
sleep 2
if [ -e /root/shared/Xvfb_screen0 ]; then
  log "ready"
else
  log "FAILED: ملف الشاشة ما اتكتبش"
  kill $XVFB 2>/dev/null
  exit 1
fi
wait $XVFB
"#;
