# DebianBox in Rust — state, 2026-12-27

## What is here
- `crates/dbx-core` (compiles clean with `cargo check`): the whole engine, no UI.
  - `distro.rs` catalogue (Debian / Ubuntu / Alpine, arm64 rootfs URLs, Arabic names).
  - `install.rs` download with byte progress, xz/gzip detected by magic bytes, safe
    extraction (no path escape, hard links copied), atomic move into place.
  - `proot.rs` the proot command line (fake root, binds /dev /proc /sys, shared folder,
    clean env, PROOT_TMP_DIR because Android has no /tmp).
  - `pty.rs` real pseudo-terminal: posix_openpt, window size, controlling terminal,
    reader clone, resize.
- `crates/dbx-app` Slint UI, Arabic RTL, bundled Noto Naskh Arabic:
  distro list, install screen with progress, terminal screen with input line.
  Glue in `src/lib.rs`: installs on a thread, streams the PTY into the view,
  sends input through a channel. `android_main` entry for the Android backend.
- `android/` Gradle project: NativeActivity with `android.app.lib_name = dbx_app`,
  jniLibs for the proot binaries, release signing from env/secrets.
- `.github/workflows/android.yml`: NDK 26, cargo-ndk, proot .deb unpacked into jniLibs,
  Gradle assembleRelease, artifact and tag release.

## Not compiled yet, and why
`dbx-core` is verified. `dbx-app` cannot be built here: the Android target needs the NDK
C compiler (ring and Slint pull C), and the host build needs fontconfig dev headers that
this box does not have. So the first CI run is the first real compile of the UI crate.

## What the first CI run must settle
1. The proot .deb URL in the workflow (Termux pool) — if it 404s, pick the current one.
2. Slint's Android backend feature name and whether `android_main` + NativeActivity is
   enough, or a small Kotlin activity is needed.
3. Font embedding path in Slint for the Arabic face.
4. Then: Arabic shaping and diacritics on a real screen, before anything is built on top.

## Next, in order
Terminal proven on a device, then the desktop (Xvfb + XFCE inside the rootfs, VNC client
in Rust), then the device tools over Shizuku, then background management and the counter.
