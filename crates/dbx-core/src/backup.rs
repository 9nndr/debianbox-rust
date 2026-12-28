use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::io::FromRawFd;

use anyhow::{Context, Result};
use flate2::write::GzEncoder;
use flate2::Compression;

use crate::paths::Paths;

/// بيكتب مجلد التوزيعة كله كملف tar.gz على واصف ملف جاهز (ملف في التنزيلات).
pub fn export_to_fd(paths: &Paths, distro_id: &str, fd: i32) -> Result<u64> {
    let rootfs = paths.rootfs(distro_id);
    if !rootfs.is_dir() {
        anyhow::bail!("التوزيعة {distro_id} مش متسطبة");
    }
    let file = unsafe { File::from_raw_fd(fd) };
    let encoder = GzEncoder::new(file, Compression::fast());
    let mut builder = tar::Builder::new(encoder);
    builder
        .append_dir_all(".", &rootfs)
        .context("ضم ملفات التوزيعة")?;
    let encoder = builder.into_inner()?;
    let mut file = encoder.finish()?;
    file.flush()?;
    let size = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    Ok(size)
}

/// بيرجّع توزيعة من ملف نسخة احتياطية على واصف ملف للقراءة.
///
/// الفك بيحصل في مجلد جانبي، والتوزيعة القديمة بتتشال بس بعد ما الفك ينجح،
/// فأي فشل في النص ما بيضيّعش التسطيبة الشغالة.
pub fn restore_from_fd(paths: &Paths, distro_id: &str, fd: i32) -> Result<()> {
    paths.ensure_dirs()?;
    let tmp = paths.download_tmp(distro_id);
    {
        let mut source = unsafe { File::from_raw_fd(fd) };
        let mut out = File::create(&tmp).context("فتح ملف مؤقت")?;
        io::copy(&mut source, &mut out).context("قراءة النسخة")?;
        out.flush()?;
    }

    let final_dir = paths.rootfs(distro_id);
    let staging = final_dir.with_extension("restore");
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    crate::install::extract_archive(&tmp, &staging).context("فك النسخة")?;
    let mut marker = File::create(staging.join(".dbx-ready"))?;
    writeln!(marker, "{distro_id}")?;
    drop(marker);

    if final_dir.exists() {
        fs::remove_dir_all(&final_dir)?;
    }
    if let Some(parent) = final_dir.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(&staging, &final_dir)?;
    let _ = fs::remove_file(&tmp);
    Ok(())
}
