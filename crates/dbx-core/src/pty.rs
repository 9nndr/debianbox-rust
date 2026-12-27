//! جلسة ترمنل حقيقية: طرفية زائفة بيتكلم عليها القلب مع الصدفة جوه التوزيعة.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

use anyhow::{bail, Context, Result};

/// الطرفية الزائفة من ناحية التطبيق.
pub struct Pty {
    master: File,
    child: Child,
}

impl Pty {
    /// يشغل أمر جوه طرفية زائفة بمقاس الشاشة المعطى.
    pub fn spawn(mut command: Command, cols: u16, rows: u16) -> Result<Self> {
        let master = open_master()?;
        let slave_name = slave_name(&master)?;
        let slave = File::options()
            .read(true)
            .write(true)
            .open(&slave_name)
            .with_context(|| format!("فتح {slave_name}"))?;

        set_size(&master, cols, rows)?;

        command.stdin(Stdio::from(slave.try_clone()?));
        command.stdout(Stdio::from(slave.try_clone()?));
        command.stderr(Stdio::from(slave));

        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }

        let child = command.spawn().context("تشغيل الأمر في الطرفية")?;
        Ok(Self { master, child })
    }

    pub fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.master.write_all(data)?;
        self.master.flush()
    }

    /// يقرا اللي وصل من الطرفية. بيرجع 0 لما الصدفة تقفل.
    pub fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.master.read(buffer)
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        set_size(&self.master, cols, rows)
    }

    /// نسخة مستقلة من طرف القراءة، عشان الخيط اللي بيقرا ما يقفش خيط الكتابة.
    pub fn try_clone_reader(&self) -> std::io::Result<File> {
        self.master.try_clone()
    }

    pub fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        self.child.try_wait()
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
    }
}

fn open_master() -> Result<File> {
    unsafe {
        let fd = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        if fd < 0 {
            bail!("فتح الطرفية الزائفة: {}", std::io::Error::last_os_error());
        }
        if libc::grantpt(fd) < 0 || libc::unlockpt(fd) < 0 {
            libc::close(fd);
            bail!("تهيئة الطرفية الزائفة: {}", std::io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(fd))
    }
}

fn slave_name(master: &File) -> Result<String> {
    let mut buffer = [0 as libc::c_char; 128];
    let result = unsafe { libc::ptsname_r(master.as_raw_fd(), buffer.as_mut_ptr(), buffer.len()) };
    if result != 0 {
        bail!("اسم الطرفية: {}", std::io::Error::from_raw_os_error(result));
    }
    let bytes: Vec<u8> = buffer
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn set_size(master: &File, cols: u16, rows: u16) -> Result<()> {
    let size = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let result = unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &size) };
    if result < 0 {
        bail!("ضبط مقاس الطرفية: {}", std::io::Error::last_os_error());
    }
    Ok(())
}
