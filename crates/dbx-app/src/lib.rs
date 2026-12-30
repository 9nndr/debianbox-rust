//! واجهة DebianBox. كل الشغل الحقيقي في dbx-core، وهنا بنربط الشاشة بيه.

use std::io::Read;
use std::path::PathBuf;
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::thread;

use dbx_core::install::Stage;
use dbx_core::settings::Settings;
use dbx_core::{catalog, install_distro, Paths, ProotLauncher};
use dbx_core::pty::Pty;

use dbx_core::TerminalFilter;

slint::include_modules!();

mod shizuku;

/// حالة التطبيق المشتركة بين الشاشة والخيوط.
struct Shared {
    paths: Paths,
    input: Sender<Vec<u8>>,
}

pub fn run_ui(base: PathBuf, native_lib_dir: Option<PathBuf>) -> anyhow::Result<()> {
    let paths = Paths::new(base, native_lib_dir);
    paths.ensure_dirs().ok();

    let window = MainWindow::new()?;
    let (input_tx, input_rx) = unbounded::<Vec<u8>>();
    let shared = std::sync::Arc::new(Shared { paths, input: input_tx });

    // قائمة التوزيعات على الشاشة
    let rows: Vec<DistroRow> = catalog()
        .iter()
        .map(|d| DistroRow {
            id: d.id.into(),
            name: d.name_ar.into(),
            note: d.note_ar.into(),
            size: format!("{} ميجا", d.size_kb / 1024).into(),
            installed: shared.paths.is_installed(d.id),
        })
        .collect();
    window.set_distros(slint::ModelRc::new(slint::VecModel::from(rows)));

    // التسطيب
    {
        let weak = window.as_weak();
        let shared = shared.clone();
        window.on_install(move |id| {
            let Some(distro) = catalog().iter().find(|d| d.id == id.as_str()).copied() else {
                return;
            };
            let weak = weak.clone();
            let paths = shared.paths.clone();
            let paths_for_result = paths.clone();
            thread::spawn(move || {
                let progress_weak = weak.clone();
                let result = install_distro(&paths, &distro, move |p| {
                    let text = match p.stage {
                        Stage::Downloading => match p.total {
                            Some(total) => format!(
                                "بنزّل… {} من {} ميجا",
                                p.downloaded / 1_048_576,
                                total / 1_048_576
                            ),
                            None => format!("بنزّل… {} ميجا", p.downloaded / 1_048_576),
                        },
                        Stage::Extracting => "بنفك الملفات…".to_string(),
                        Stage::Finishing => "بنجهز التوزيعة…".to_string(),
                    };
                    let ratio = match (p.stage, p.total) {
                        (Stage::Downloading, Some(total)) if total > 0 => {
                            p.downloaded as f32 / total as f32
                        }
                        (Stage::Downloading, _) => 0.0,
                        (Stage::Extracting, _) => 1.0,
                        (Stage::Finishing, _) => 1.0,
                    };
                    let weak = progress_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.set_stage_text(text.into());
                            ui.set_progress(ratio);
                        }
                    });
                });
                let weak = weak.clone();
                let ui_paths = paths_for_result.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        match result {
                            Ok(()) => {
                                ui.set_progress(1.0);
                                ui.set_stage_text("خلصت.".into());
                                ui.set_error_text("".into());
                                // بعد التسطيب نرجّع القائمة ومعاها حالة كل توزيعة محدّثة.
                                let rows: Vec<DistroRow> = catalog()
                                    .iter()
                                    .map(|d| DistroRow {
                                        id: d.id.into(),
                                        name: d.name_ar.into(),
                                        note: d.note_ar.into(),
                                        size: format!("{} ميجا", d.size_kb / 1024).into(),
                                        installed: ui_paths.is_installed(d.id),
                                    })
                                    .collect();
                                ui.set_distros(slint::ModelRc::new(slint::VecModel::from(rows)));
                                ui.set_screen(0);
                            }
                            Err(err) => {
                                ui.set_error_text(format!("فشل التسطيب: {err}").into());
                                ui.set_stage_text("".into());
                            }
                        }
                    }
                });
            });
        });
    }

    // فتح الترمنل
    {
        let weak = window.as_weak();
        let shared = shared.clone();
        let input_rx: Receiver<Vec<u8>> = input_rx.clone();
        window.on_open_terminal(move |id| {
            let launcher = ProotLauncher::new(shared.paths.clone());
            let command = match launcher.shell_command(id.as_str()) {
                Ok(command) => command,
                Err(err) => {
                    eprintln!("DebianBox: تعذّر تجهيز أمر proot: {err}");
                    if let Some(ui) = weak.upgrade() {
                        ui.set_error_text(format!("{err}").into());
                    }
                    return;
                }
            };
            eprintln!("DebianBox: proot = {command:?}");
            let mut pty = match Pty::spawn(command, 80, 24) {
                Ok(pty) => pty,
                Err(err) => {
                    eprintln!("DebianBox: تعذّر فتح الترمنل: {err}");
                    if let Some(ui) = weak.upgrade() {
                        ui.set_error_text(format!("{err}").into());
                    }
                    return;
                }
            };

            if let Ok(reader) = pty.try_clone_reader() {
                let weak = weak.clone();
                let reply_tx = shared.input.clone();
                thread::spawn(move || {
                    let mut reader = reader;
                    let mut buffer = [0u8; 4096];
                    let mut filter = TerminalFilter::new();
                    loop {
                        match reader.read(&mut buffer) {
                            Ok(0) | Err(_) => break,
                            Ok(read) => {
                                let mut text = String::new();
                                let mut reply = Vec::new();
                                filter.feed(&buffer[..read], &mut text, &mut reply);
                                if !reply.is_empty() {
                                    let _ = reply_tx.send(reply);
                                }
                                if text.is_empty() {
                                    continue;
                                }
                                let weak = weak.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = weak.upgrade() {
                                        let mut current = ui.get_terminal_text().to_string();
                                        current.push_str(&text);
                                        if current.len() > 200_000 {
                                            current = current.split_off(current.len() - 120_000);
                                        }
                                        ui.set_terminal_text(current.into());
                                    }
                                });
                            }
                        }
                    }
                });
            }

            // خيط الكتابة: بيستقبل اللي المستخدم بيكتبه ويبعته للطرفية.
            let input_rx = input_rx.clone();
            thread::spawn(move || {
                while let Ok(data) = input_rx.recv() {
                    if pty.write(&data).is_err() {
                        break;
                    }
                }
            });

            if let Some(ui) = weak.upgrade() {
                ui.set_screen(2);
                ui.set_terminal_text("".into());
            }
        });
    }

    // فتح سطح المكتب
    {
        let weak = window.as_weak();
        let shared = shared.clone();
        window.on_open_desktop(move |id| {
            let launcher = ProotLauncher::new(shared.paths.clone());
            let mut command = match launcher.desktop_command(id.as_str()) {
                Ok(command) => command,
                Err(err) => {
                    eprintln!("DebianBox: تعذّر تجهيز سطح المكتب: {err}");
                    if let Some(ui) = weak.upgrade() {
                        ui.set_error_text(format!("{err}").into());
                    }
                    return;
                }
            };
            if let Some(ui) = weak.upgrade() {
                ui.set_screen(3);
                ui.set_stage_text("بجهّز سطح المكتب…".into());
            }
            let weak = weak.clone();
            let socket_wait = shared
                .paths
                .rootfs(id.as_str())
                .join("tmp")
                .join(".X11-unix")
                .join("X1");
            let log_path = shared.paths.base().join("shared").join("app.log");
            let fb_path = shared.paths.base().join("shared").join("Xvfb_screen0");
            let frame_path = shared.paths.base().join("shared").join("frame.rgba");
            // المساعد اللي بياخد الشاشة من جوه التوزيعة بييجي جوه التطبيق، فبنحطه في الجذر.
            let helper_src = shared.paths.tool("dbxcap");
            let helper_dst = shared.paths.rootfs(id.as_str()).join("root").join("dbxcap");
            if helper_src.is_file() {
                if let Some(parent) = helper_dst.parent() {
                    std::fs::create_dir_all(parent).ok();
                }
                match std::fs::copy(&helper_src, &helper_dst) {
                    Ok(_) => {
                        use std::os::unix::fs::PermissionsExt;
                        std::fs::set_permissions(
                            &helper_dst,
                            std::fs::Permissions::from_mode(0o755),
                        )
                        .ok();
                    }
                    Err(err) => eprintln!("DebianBox: تعذّر نسخ مساعد الشاشة: {err}"),
                }
            }
            thread::spawn(move || {
                command.stdout(std::process::Stdio::piped());
                command.stderr(std::process::Stdio::piped());
                let mut child = match command.spawn() {
                    Ok(child) => child,
                    Err(err) => {
                        eprintln!("DebianBox: تعذّر تشغيل سطح المكتب: {err}");
                        return;
                    }
                };
                // مخرجات سطح المكتب بتروح للّوج عشان أي فشل جوه التوزيعة يبان.
                for stream in [
                    child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
                    child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
                ]
                .into_iter()
                .flatten()
                {
                    thread::spawn(move || {
                        use std::io::BufRead;
                        let reader = std::io::BufReader::new(stream);
                        for line in reader.lines().map_while(Result::ok) {
                            eprintln!("desktop: {line}");
                        }
                    });
                }

                // Xvfb بيكتب الشاشة في ملف، فبنستنى الملف يطلع وبعدها بنقراه كل كام مللي.
                let mut ready = false;
                let mut last_error = String::new();
                for tick in 0..900 {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    // لو سكربت سطح المكتب خرج، مش هيفتح حاجة، فمنستناش عبث.
                    if let Ok(Some(_)) = child.try_wait() {
                        log_to(&log_path, "desktop script exited");
                        break;
                    }
                    if tick % 30 == 0 {
                        let weak = weak.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = weak.upgrade() {
                                ui.set_stage_text(format!("بجهّز سطح المكتب… {} ث", tick).into());
                            }
                        });
                    }
                    if socket_wait.exists() {
                        log_to(&log_path, "display socket ready");
                        ready = true;
                        break;
                    }
                    if tick % 5 == 0 {
                        let text = format!("waiting for the display socket ({}s)", tick);
                        if text != last_error {
                            log_to(&log_path, &text);
                            last_error = text;
                        }
                    }
                }
                if !ready {
                    log_to(&log_path, "no framebuffer");
                    if let Some(ui) = weak.upgrade() {
                        ui.set_stage_text("سطح المكتب مافتحش.".into());
                    }
                    let _ = child.kill();
                    return;
                }
                log_to(&log_path, "desktop up");
                let weak_ui = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak_ui.upgrade() {
                        ui.set_stage_text("".into());
                    }
                });

                // الشاشة: X11 مباشرة، وإلا VNC، وإلا ملف Xvfb.
                let (mut source, mut how) =
                    dbx_core::ScreenSource::open(&frame_path, "127.0.0.1:5900");
                for _ in 0..20 {
                    if !source.is_file() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    let (again, note) =
                        dbx_core::ScreenSource::open(&frame_path, "127.0.0.1:5900");
                    source = again;
                    how = note;
                }
                log_to(&log_path, &format!("screen source: {how}"));

                let mut frames: u32 = 0;
                let mut polls: u32 = 0;
                let mut convert_ms: f64 = 0.0;
                let mut errors: u32 = 0;
                let mut last_log = std::time::Instant::now();
                let pending = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                loop {
                    let t0 = std::time::Instant::now();
                    polls += 1;
                    let result = source.next(&fb_path);
                    match result {
                        Ok(Some(frame)) => {
                            errors = 0;
                            frames += 1;
                            convert_ms += t0.elapsed().as_secs_f64() * 1000.0;
                            if !pending.load(std::sync::atomic::Ordering::Relaxed) {
                                pending.store(true, std::sync::atomic::Ordering::Relaxed);
                                let weak = weak.clone();
                                let flag = pending.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = weak.upgrade() {
                                        let buffer =
                                            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                                                &frame.pixels,
                                                frame.width as u32,
                                                frame.height as u32,
                                            );
                                        ui.set_desktop_image(slint::Image::from_rgba8(buffer));
                                    }
                                    flag.store(false, std::sync::atomic::Ordering::Relaxed);
                                });
                            }
                            if frames % 40 == 0 {
                                let secs = last_log.elapsed().as_secs_f32().max(0.001);
                                log_to(
                                    &log_path,
                                    &format!(
                                        "frames {frames} polls {polls} [{how}]: {:.1} fps, convert {:.1} ms",
                                        40.0 / secs,
                                        convert_ms / 40.0
                                    ),
                                );
                                last_log = std::time::Instant::now();
                                convert_ms = 0.0;
                            }
                            if source.is_file() {
                                std::thread::sleep(std::time::Duration::from_millis(30));
                            }
                        }
                        Ok(None) => {
                            std::thread::sleep(std::time::Duration::from_millis(15));
                        }
                        Err(err) => {
                            errors += 1;
                            log_to(&log_path, &format!("frame error: {err:#}"));
                            if errors == 3 {
                                let (again, note) = dbx_core::ScreenSource::open(
                                    &frame_path,
                                    "127.0.0.1:5900",
                                );
                                source = again;
                                how = note;
                                log_to(&log_path, &format!("screen source again: {how}"));
                            }
                            std::thread::sleep(std::time::Duration::from_millis(200));
                        }
                    }
                }
                let _ = child.kill();
            });
        });
    }

    // إدخال سطح المكتب: اللمس والكتابة بيروحوا كأوامر لـ xdotool جوه التوزيعة.
    {
        let shared = shared.clone();
        let input_path = shared.paths.base().join("shared").join("input.log");
        window.on_pointer(move |x, y, w, h, kind| {
            if let Some(line) = pointer_line(x, y, w, h, kind) {
                append_input(&input_path, &line);
            }
        });
    }

    {
        let shared = shared.clone();
        let input_path = shared.paths.base().join("shared").join("input.log");
        let weak = window.as_weak();
        window.on_desktop_key(move |text| {
            let text = text.to_string();
            if !text.trim().is_empty() {
                append_input(&input_path, &format!("t {text}"));
            }
            append_input(&input_path, "k Return");
            if let Some(ui) = weak.upgrade() {
                ui.set_desktop_input("".into());
            }
        });
    }

    {
        let weak = window.as_weak();
        window.on_terminal_backspace(move || {
            if let Some(ui) = weak.upgrade() {
                let mut text = ui.get_input_text().to_string();
                text.pop();
                ui.set_input_text(text.into());
            }
        });
    }

    {
        let weak = window.as_weak();
        window.on_desktop_backspace(move || {
            if let Some(ui) = weak.upgrade() {
                let mut s = ui.get_desktop_input().to_string();
                s.pop();
                ui.set_desktop_input(s.into());
            }
        });
    }

    // إرسال سطر للترمنل
    {
        let shared = shared.clone();
        window.on_send_line(move |line| {
            eprintln!("DebianBox: send_line {line:?}");
            let mut data = line.as_bytes().to_vec();
            data.push(b'\n');
            let _ = shared.input.send(data);
        });
    }

    let weak_back = window.as_weak();
    window.on_back(move || {
        if let Some(ui) = weak_back.upgrade() {
            ui.set_screen(4);
            ui.set_error_text("".into());
        }
    });

    // الرئيسية
    window.set_screen(4);

    // الإعدادات: الثيم وحجم الخط بيتحفظوا ويترجعوا يتحمّلوا في كل فتح.
    let settings_file = shared.paths.base().join("settings.conf");
    let settings = std::sync::Arc::new(std::sync::Mutex::new(Settings::load(&settings_file)));
    {
        let guard = settings.lock().unwrap();
        window.global::<Theme>().set_light(guard.light);
        window.global::<Theme>().set_scale(guard.font_scale());
    }
    window.set_version_text(env!("CARGO_PKG_VERSION").into());

    {
        let weak = window.as_weak();
        let settings = settings.clone();
        let file = settings_file.clone();
        window.on_toggle_theme(move || {
            let (light, scale) = {
                let mut guard = settings.lock().unwrap();
                guard.light = !guard.light;
                let _ = guard.save(&file);
                (guard.light, guard.font_scale())
            };
            if let Some(ui) = weak.upgrade() {
                ui.global::<Theme>().set_light(light);
                ui.global::<Theme>().set_scale(scale);
            }
        });
    }

    {
        let weak = window.as_weak();
        let settings = settings.clone();
        let file = settings_file.clone();
        window.on_set_font(move |step| {
            let (light, scale) = {
                let mut guard = settings.lock().unwrap();
                guard.font_step = (step.clamp(0, 2)) as u8;
                let _ = guard.save(&file);
                (guard.light, guard.font_scale())
            };
            if let Some(ui) = weak.upgrade() {
                ui.global::<Theme>().set_light(light);
                ui.global::<Theme>().set_scale(scale);
            }
        });
    }

    {
        let weak = window.as_weak();
        let shared = shared.clone();
        window.on_open_settings(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_settings_perms(shizuku::status_text(&shizuku::state()).into());
                ui.set_settings_space("بحسب…".into());
                ui.set_screen(6);
            }
            let weak = weak.clone();
            let paths = shared.paths.clone();
            thread::spawn(move || {
                let text = space_text(&paths);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_settings_space(text.into());
                    }
                });
            });
        });
    }

    {
        let weak = window.as_weak();
        window.on_open_backup(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_backup_log("".into());
                ui.set_backup_list("بندوّر…".into());
                ui.set_screen(7);
            }
            let weak = weak.clone();
            thread::spawn(move || {
                let text = backup_list_text();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_backup_list(text.into());
                    }
                });
            });
        });
    }

    {
        let weak = window.as_weak();
        window.on_backup_scan(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_backup_list("بندوّر…".into());
            }
            let weak = weak.clone();
            thread::spawn(move || {
                let text = backup_list_text();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_backup_list(text.into());
                    }
                });
            });
        });
    }

    {
        let weak = window.as_weak();
        let shared = shared.clone();
        window.on_backup_now(move || {
            let weak = weak.clone();
            let paths = shared.paths.clone();
            thread::spawn(move || {
                let text = match installed_distro(&paths) {
                    None => "مفيش توزيعة متسطبة تعملها نسخة.".to_string(),
                    Some(id) => {
                        let stamp = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let name = format!("debianbox-{id}-{stamp}.tar.gz");
                        match shizuku::create_download(&name) {
                            Err(err) => format!("فشل: {err}"),
                            Ok(fd) if fd < 0 => "فشل: مش قادر أفتح ملف في التنزيلات".to_string(),
                            Ok(fd) => match dbx_core::backup::export_to_fd(&paths, &id, fd) {
                                Ok(bytes) => format!("خلصت: {} — {}", name, human_size(bytes)),
                                Err(err) => format!("فشل: {err}"),
                            },
                        }
                    }
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_backup_log(text.into());
                    }
                });
            });
        });
    }

    {
        let weak = window.as_weak();
        let shared = shared.clone();
        window.on_backup_restore(move || {
            let weak = weak.clone();
            let paths = shared.paths.clone();
            thread::spawn(move || {
                let list = shizuku::list_backups();
                let newest = list.lines().next().unwrap_or("").trim().to_string();
                let text = if newest.is_empty() {
                    "مفيش نسخة في التنزيلات.".to_string()
                } else {
                    let id = distro_from_backup(&newest).unwrap_or_else(|| "ubuntu".to_string());
                    match shizuku::open_backup(&newest) {
                        Err(err) => format!("فشل: {err}"),
                        Ok(fd) if fd < 0 => "فشل: مش قادر أفتح النسخة".to_string(),
                        Ok(fd) => match dbx_core::backup::restore_from_fd(&paths, &id, fd) {
                            Ok(()) => format!("رجعت {id} من {newest}"),
                            Err(err) => format!("فشل: {err}"),
                        },
                    }
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_backup_log(text.into());
                    }
                });
            });
        });
    }

    {
        let weak = window.as_weak();
        let shared = shared.clone();
        window.on_open_desktop_home(move || {
            let installed = installed_distro(&shared.paths);
            if let Some(ui) = weak.upgrade() {
                match installed {
                    Some(id) => ui.invoke_open_desktop(id.as_str().into()),
                    None => ui.set_screen(0),
                }
            }
        });
    }

    {
        let weak = window.as_weak();
        let shared = shared.clone();
        window.on_open_terminal_home(move || {
            let installed = installed_distro(&shared.paths);
            if let Some(ui) = weak.upgrade() {
                match installed {
                    Some(id) => ui.invoke_open_terminal(id.as_str().into()),
                    None => ui.set_screen(0),
                }
            }
        });
    }

    {
        let weak = window.as_weak();
        window.on_open_store(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_error_text("".into());
                ui.set_screen(0);
            }
        });
    }

    {
        let weak = window.as_weak();
        window.on_open_soon(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_screen(6);
            }
        });
    }

    // إدارة الخلفية: الحالة بتتقرأ من شيزوكو، والأوامر بتتنفذ بصلاحية شل.
    {
        let weak = window.as_weak();
        window.on_open_background(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_bg_log("".into());
                ui.set_bg_status(shizuku::status_text(&shizuku::state()).into());
                ui.set_screen(5);
            }
        });
    }

    {
        let weak = window.as_weak();
        window.on_shizuku_request(move || {
            // رد فوري على الشاشة: اللمسة بتبان حتى لو شيزوكو اتأخر.
            if let Some(ui) = weak.upgrade() {
                ui.set_bg_log("بنسأل شيزوكو…".into());
            }
            let weak = weak.clone();
            thread::spawn(move || {
                let state = shizuku::request();
                let text = shizuku::status_text(&state).to_string();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_bg_status(text.clone().into());
                        ui.set_bg_log(format!("شيزوكو: {text}").into());
                    }
                });
            });
        });
    }

    {
        let weak = window.as_weak();
        window.on_bg_run(move |mode| {
            // الأمر بياخد وقت على جهاز فيه تطبيقات كتير، فبنكتب على الشاشة
            // إنه بدأ في نفس اللحظة بدل ما الشاشة تفضل ساكتة.
            if let Some(ui) = weak.upgrade() {
                ui.set_bg_log("بننفّذ الأمر… استنى شوية.".into());
            }
            let weak = weak.clone();
            thread::spawn(move || {
                let command = match mode {
                    0 => shizuku::background_run_command(true),
                    1 => shizuku::background_run_command(false),
                    2 => shizuku::background_data_command(true),
                    _ => shizuku::background_data_command(false),
                };
                let result = shizuku::shell(&command);
                let text = if let Some(rest) = result.strip_prefix("ERR:") {
                    format!("فشل: {rest}")
                } else {
                    "خلص.".to_string()
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_bg_log(text.into());
                    }
                });
            });
        });
    }

    window.run()?;
    Ok(())
}


/// بيكتب أمر واحد لقناة إدخال سطح المكتب.
fn append_input(path: &std::path::Path, line: &str) {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

/// بيحوّل لمسة على الصورة لإحداثيات الشاشة (800×600) اللي جوه التوزيعة.
fn pointer_line(x: f32, y: f32, w: f32, h: f32, kind: i32) -> Option<String> {
    if kind == 3 {
        return Some("click3".to_string());
    }
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let scale = (w / 800.0).min(h / 600.0);
    if scale <= 0.0 {
        return None;
    }
    let offset_x = (w - 800.0 * scale) / 2.0;
    let offset_y = (h - 600.0 * scale) / 2.0;
    let dx = ((x - offset_x) / scale).clamp(0.0, 799.0) as i32;
    let dy = ((y - offset_y) / scale).clamp(0.0, 599.0) as i32;
    let moved = format!("m {dx} {dy}");
    Some(match kind {
        2 => format!("{moved}\nclick1"),
        _ => moved,
    })
}

/// يكتب سطر في ملف اللوج المشترك، عشان مخرجات Rust ما بتوصلش للّوج على أندرويد.
fn log_to(path: &std::path::Path, text: &str) {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{text}");
    }
}

/// أول توزيعة متسطبة، لو فيه.
fn installed_distro(paths: &Paths) -> Option<String> {
    catalog()
        .iter()
        .find(|d| paths.is_installed(d.id))
        .map(|d| d.id.to_string())
}

/// حجم كل توزيعة متسطبة على التخزين.
fn space_text(paths: &Paths) -> String {
    let mut lines = Vec::new();
    for distro in catalog() {
        if !paths.is_installed(distro.id) {
            continue;
        }
        let bytes = dbx_core::settings::dir_size(&paths.rootfs(distro.id));
        lines.push(format!("{} — {}", distro.name_ar, human_size(bytes)));
    }
    if lines.is_empty() {
        "مفيش توزيعة متسطبة لسه.".to_string()
    } else {
        lines.join("\n")
    }
}

fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} جيجا", mb / 1024.0)
    } else {
        format!("{:.0} ميجا", mb)
    }
}

/// قائمة النسخ اللي في التنزيلات، كنص جاهز للعرض.
fn backup_list_text() -> String {
    let list = shizuku::list_backups();
    let lines: Vec<&str> = list.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        "مفيش نسخ في التنزيلات.".to_string()
    } else {
        lines.join("\n")
    }
}

/// اسم التوزيعة من اسم ملف النسخة: debianbox-<id>-<stamp>.tar.gz
fn distro_from_backup(name: &str) -> Option<String> {
    let rest = name.strip_prefix("debianbox-")?;
    let (id, _) = rest.split_once('-')?;
    catalog()
        .iter()
        .find(|d| d.id == id)
        .map(|d| d.id.to_string())
}

/// مجلد المكتبات الأصلية للتطبيق، اللي فيه libproot.so وlibdbx_app.so.
///
/// أندرويد بيمنع تشغيل أي ملف من مجلد بيانات التطبيق، فالأدوات لازم تتنفذ من هنا،
/// والمسار بياخده من خريطة الذاكرة بتاعة العملية نفسها.
#[cfg(target_os = "android")]
fn native_library_dir() -> Option<PathBuf> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    maps.lines()
        .filter_map(|line| line.split_whitespace().last())
        .find(|path| path.starts_with('/') && path.ends_with("/libdbx_app.so"))
        .and_then(|path| PathBuf::from(path).parent().map(|dir| dir.to_path_buf()))
}

#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: slint::android::AndroidApp) {
    let base = app
        .internal_data_path()
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp"));
    let native = native_library_dir();
    // مؤشرات جافا بتتحفظ قبل ما الـ app يتستهلك، عشان جسر شيزوكو يستخدمها بعدين.
    shizuku::remember(app.vm_as_ptr(), app.activity_as_ptr());
    if let Err(err) = slint::android::init(app) {
        eprintln!("DebianBox: تعذّر تشغيل الواجهة: {err}");
        return;
    }
    if let Err(err) = run_ui(base, native) {
        eprintln!("DebianBox: {err}");
    }
}
