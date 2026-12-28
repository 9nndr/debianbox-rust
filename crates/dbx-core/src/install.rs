use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::distro::Distro;
use crate::paths::Paths;

/// مراحل التسطيب اللي الواجهة بتعرضها.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Downloading,
    Extracting,
    Finishing,
}

#[derive(Clone, Copy, Debug)]
pub struct InstallProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub stage: Stage,
}

/// ينزّل توزيعة ويفكها ويجهزها للتشغيل.
///
/// التنزيل بيروح لملف مؤقت، والفك بيحصل في مجلد جانبي، وفي الآخر بيتنقلوا لمكانهم
/// النهائي، فأي فشل في النص ما بيسيبش توزيعة نص ساقطة.
pub fn install_distro(
    paths: &Paths,
    distro: &Distro,
    mut on_progress: impl FnMut(InstallProgress),
) -> Result<()> {
    paths.ensure_dirs()?;

    let final_dir = paths.rootfs(distro.id);
    let staging = final_dir.with_extension("new");
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;

    let tmp = paths.download_tmp(distro.id);
    download(distro.download_url(), &tmp, |downloaded, total| {
        on_progress(InstallProgress { downloaded, total, stage: Stage::Downloading });
    })
    .with_context(|| format!("تنزيل {}", distro.name_ar))?;

    on_progress(InstallProgress { downloaded: 0, total: None, stage: Stage::Extracting });
    extract_archive(&tmp, &staging).with_context(|| format!("فك {}", distro.name_ar))?;

    let mut marker = File::create(staging.join(".dbx-ready"))?;
    writeln!(marker, "{}", distro.id)?;
    drop(marker);

    on_progress(InstallProgress { downloaded: 0, total: None, stage: Stage::Finishing });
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

fn download(url: &str, to: &Path, mut on_chunk: impl FnMut(u64, Option<u64>)) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    let response = ureq::get(url).call().context("فتح الرابط")?;
    let total = response
        .header("content-length")
        .and_then(|value| value.parse::<u64>().ok());
    let mut response = response.into_reader();
    let mut file = File::create(to)?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        let read = response.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        written += read as u64;
        on_chunk(written, total);
    }
    file.flush()?;
    Ok(())
}

enum Compression {
    Xz,
    Gzip,
    Plain,
}

/// نوع الضغط من أول بايتات الملف، مش من الاسم، لأن الملف المؤقت اسمه ثابت.
fn compression(path: &Path) -> Result<Compression> {
    let mut head = [0u8; 6];
    let mut file = File::open(path)?;
    let read = file.read(&mut head)?;
    let head = &head[..read];
    if head.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0x00]) {
        Ok(Compression::Xz)
    } else if head.starts_with(&[0x1F, 0x8B]) {
        Ok(Compression::Gzip)
    } else {
        Ok(Compression::Plain)
    }
}

/// يفك tar المضغوط، ويحوّل الروابط الصلبة لنسخ لأن أندرويد ما بيدعمهاش في
/// مجلد التطبيق، ويرفض أي مسار بيحاول يخرج بره مجلد التوزيعة.
pub fn extract_archive(archive: &Path, into: &Path) -> Result<()> {
    let kind = compression(archive)?;
    let tar_path: PathBuf = match kind {
        Compression::Xz => {
            let mut input = BufReader::new(File::open(archive)?);
            let target = archive.with_extension("tar");
            let mut output = BufWriter::new(File::create(&target)?);
            lzma_rs::xz_decompress(&mut input, &mut output)?;
            output.flush()?;
            target
        }
        _ => archive.to_path_buf(),
    };

    let file = File::open(&tar_path)?;
    let reader: Box<dyn Read> = match kind {
        Compression::Gzip => Box::new(flate2::read::GzDecoder::new(file)),
        _ => Box::new(BufReader::new(file)),
    };

    let mut tar = tar::Archive::new(reader);
    tar.set_preserve_permissions(true);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_path_buf();
        if path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            bail!("مسار مرفوض في الأرشيف: {}", path.display());
        }
        if entry.header().entry_type() == tar::EntryType::Link {
            let target = match entry.link_name()? {
                Some(name) => into.join(name.as_ref()),
                None => continue,
            };
            let destination = into.join(&path);
            if target.is_file() {
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)?;
                }
                let _ = fs::copy(&target, &destination);
            }
        } else {
            entry.unpack_in(into)?;
        }
    }

    if tar_path != archive {
        let _ = fs::remove_file(&tar_path);
    }
    Ok(())
}

/// يمسح توزيعة بكل ملفاتها.
pub fn remove_distro(paths: &Paths, distro_id: &str) -> io::Result<()> {
    let dir = paths.rootfs(distro_id);
    if let Some(parent) = dir.parent() {
        if parent.exists() {
            fs::remove_dir_all(parent)?;
        }
    }
    Ok(())
}
