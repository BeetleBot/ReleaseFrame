use anyhow::{ensure, Context, Result};
use gtk::cairo;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    os::unix::{net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use x11rb::protocol::{damage, shm, Event};
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, xtest},
    rust_connection::{DefaultStream, RustConnection},
};

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Profile {
    pub wayland: bool,
    pub program: String,
    pub command: String,
    pub cwd: String,
    pub output: String,
    pub width: u16,
    pub height: u16,
    pub scale: f64,
}
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " -_".contains(c))
        && !name.trim().is_empty()
}
struct Processes(Vec<Child>);
impl Processes {
    fn start(&mut self, cmd: &mut Command) -> Result<&mut Child> {
        let child = cmd
            .process_group(0)
            .spawn()
            .with_context(|| format!("Could not launch {:?}", cmd.get_program()))?;
        self.0.push(child);
        Ok(self.0.last_mut().unwrap())
    }
}
impl Drop for Processes {
    fn drop(&mut self) {
        for child in self.0.iter_mut().rev() {
            // Each child leads a new process group, including any helper processes.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGTERM);
            }
            for _ in 0..15 {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
struct SharedFrame {
    segment: u32,
    image: cairo::ImageSurface,
}
impl SharedFrame {
    fn new(conn: &RustConnection, w: u16, h: u16) -> Result<Self> {
        shm::query_version(conn)?.reply()?;
        let segment = conn.generate_id()?;
        let size = u32::from(w) * u32::from(h) * 4;
        let fd = shm::create_segment(conn, segment, size, false)?
            .reply()?
            .shm_fd;
        // The private X server owns the fixed-size segment. Wait for each
        // GetImage reply before Cairo reads it, and flush before reusing it.
        let map = unsafe {
            memmap2::MmapOptions::new()
                .len(size as usize)
                .map_mut(&fd)?
        };
        let image = cairo::ImageSurface::create_for_data(
            map,
            cairo::Format::Rgb24,
            w.into(),
            h.into(),
            i32::from(w) * 4,
        )?;
        Ok(Self { segment, image })
    }
}
fn watch(conn: &RustConnection, root: u32) -> Result<u32> {
    damage::query_version(conn, 1, 1)?.reply()?;
    let id = conn.generate_id()?;
    damage::create(conn, id, root, damage::ReportLevel::NON_EMPTY)?.check()?;
    Ok(id)
}
fn gtk_scale(scale: f64) -> (f64, f64) {
    let whole = scale.round().max(1.);
    (whole, scale / whole)
}
pub struct Session {
    shared: Option<SharedFrame>,
    damage: Option<u32>,
    cached: Option<cairo::ImageSurface>,
    _processes: Processes,
    _tmp: tempfile::TempDir,
    conn: RustConnection,
    root: u32,
    pub w: u16,
    pub h: u16,
}
fn tool(name: &str) -> Command {
    let base = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("runtime/usr");
    let bin = base.join("bin").join(name);
    if !bin.exists() {
        return Command::new(name);
    }
    let mut cmd = Command::new(bin);
    if name == "weston" {
        let lib = base.join("lib");
        let backend = fs::read_dir(&lib)
            .unwrap()
            .flatten()
            .map(|e| e.path().join("x11-backend.so"))
            .find(|p| p.exists())
            .unwrap_or_default();
        cmd.env(
            "WESTON_MODULE_MAP",
            format!(
                "x11-backend.so={};kiosk-shell.so={}",
                backend.display(),
                lib.join("weston/kiosk-shell.so").display()
            ),
        );
    }
    cmd.env(
        "LD_LIBRARY_PATH",
        format!("{}/lib:{}/lib/weston", base.display(), base.display()),
    )
    .env(
        "XDG_DATA_DIRS",
        format!(
            "{}:/usr/local/share:/usr/share",
            base.join("share").display()
        ),
    );
    cmd
}
fn authorize(path: &Path, display: &str, key: &[u8]) -> Result<()> {
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let mut cmd = Command::new("xauth")
        .arg("-f")
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    use std::io::Write;
    writeln!(cmd.stdin.take().unwrap(), "add {display} . {hex}")?;
    ensure!(cmd.wait()?.success(), "xauth failed");
    Ok(())
}
impl Session {
    pub fn launch(p: &Profile, base: &Path) -> Result<Self> {
        let (w, h) = (p.width, p.height);
        ensure!(
            (640..=7680).contains(&w) && (480..=4320).contains(&h),
            "Choose 640–7680 wide and 480–4320 high"
        );
        let home = base.join("home");
        fs::create_dir_all(&home)?;
        let tmp = tempfile::tempdir()?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700))?;
        let auth = tmp.path().join("Xauthority");
        fs::File::create(&auth)?;
        let mut key = [0u8; 16];
        fs::File::open("/dev/urandom")?.read_exact(&mut key)?;
        authorize(&auth, ":0", &key)?;
        let mut procs = Processes(vec![]);
        let server = procs.start(
            tool("Xvfb")
                .args([
                    "-displayfd",
                    "1",
                    "-nolisten",
                    "tcp",
                    "-noreset",
                    "-screen",
                    "0",
                    &format!("{w}x{h}x24"),
                    "-auth",
                ])
                .arg(&auth)
                .stdout(Stdio::piped()),
        )?;
        let mut line = String::new();
        BufReader::new(server.stdout.take().unwrap()).read_line(&mut line)?;
        let n: u16 = line.trim().parse().context("Xvfb failed to start")?;
        let display = format!(":{n}");
        authorize(&auth, &display, &key)?;
        let stream = UnixStream::connect(format!("/tmp/.X11-unix/X{n}"))?;
        let conn = RustConnection::connect_to_stream_with_auth_info(
            DefaultStream::from_unix_stream(stream)?.0,
            0,
            b"MIT-MAGIC-COOKIE-1".to_vec(),
            key.to_vec(),
        )?;
        let root = conn.setup().roots[0].root;
        xtest::get_version(&conn, 2, 2)?.reply()?;
        let setup = |cmd: &mut Command| {
            cmd.env("DISPLAY", &display)
                .env("XAUTHORITY", &auth)
                .env_remove("WAYLAND_DISPLAY")
                .env_remove("DBUS_SESSION_BUS_ADDRESS")
                .env("XDG_SESSION_TYPE", "x11")
                .env("GDK_BACKEND", "x11")
                .env("QT_QPA_PLATFORM", "xcb")
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join(".config"))
                .env("XDG_DATA_HOME", home.join(".local/share"))
                .env("XDG_CACHE_HOME", home.join(".cache"))
                .env("XDG_STATE_HOME", home.join(".local/state"))
                .env("XDG_RUNTIME_DIR", tmp.path());
        };
        let (whole, dpi) = gtk_scale(p.scale);
        let output_scale = whole as u16;
        if p.wayland {
            let mut weston = tool("weston");
            setup(&mut weston);
            let child = procs.start(weston.args([
                "--no-config",
                "--backend=x11",
                "--renderer=pixman",
                "--shell=kiosk",
                "--socket=vs-display",
                "--idle-time=0",
                &format!("--scale={output_scale}"),
                &format!("--width={}", w.div_ceil(output_scale)),
                &format!("--height={}", h.div_ceil(output_scale)),
            ]))?;
            let socket = tmp.path().join("vs-display");
            for _ in 0..150 {
                ensure!(child.try_wait()?.is_none(), "Weston exited");
                if socket.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            ensure!(socket.exists(), "Weston failed to start");
        } else {
            let mut wm = tool("openbox");
            setup(&mut wm);
            let rc = tmp.path().join("rc.xml");
            fs::write(
                &rc,
                r#"<openbox_config xmlns="http://openbox.org/3.4/rc"><theme><name>Clearlooks</name></theme><focus><focusNew>yes</focusNew></focus><applications><application type="normal"><maximized>yes</maximized></application></applications></openbox_config>"#,
            )?;
            let child = procs.start(wm.arg("--config-file").arg(rc))?;
            let atom = conn
                .intern_atom(false, b"_NET_SUPPORTING_WM_CHECK")?
                .reply()?
                .atom;
            let mut ready = false;
            for _ in 0..100 {
                ensure!(child.try_wait()?.is_none(), "Openbox exited");
                if conn
                    .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)?
                    .reply()?
                    .value_len
                    > 0
                {
                    ready = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            ensure!(ready, "Openbox did not start");
        }
        let mut app = Command::new("dbus-run-session");
        setup(&mut app);
        if p.wayland {
            app.env_remove("DISPLAY")
                .env_remove("XAUTHORITY")
                .env("WAYLAND_DISPLAY", "vs-display")
                .env("XDG_SESSION_TYPE", "wayland")
                .env("GDK_BACKEND", "wayland")
                .env("QT_QPA_PLATFORM", "wayland");
        }

        if p.wayland {
            app.env_remove("GDK_SCALE")
                .env("QT_SCALE_FACTOR", dpi.to_string());
        } else {
            app.env("GDK_SCALE", whole.to_string())
                .env("QT_SCALE_FACTOR", p.scale.to_string());
        }
        app.env("GDK_DPI_SCALE", dpi.to_string());
        app.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1").arg("--");
        if !p.cwd.is_empty() {
            app.current_dir(&p.cwd);
        } else {
            app.current_dir(&home);
        }
        if !p.command.is_empty() {
            app.args(["/bin/sh", "-c", &p.command]);
        } else {
            ensure!(Path::new(&p.program).is_file(), "Choose an executable file");
            app.arg(&p.program);
        }
        let log = fs::File::create(base.join("session.log"))?;
        procs.start(app.stdout(log.try_clone()?).stderr(log))?;
        let shared = SharedFrame::new(&conn, w, h)
            .map_err(|e| eprintln!("Shared preview unavailable: {e}"))
            .ok();
        let damage = watch(&conn, root)
            .map_err(|e| eprintln!("Change notifications unavailable: {e}"))
            .ok();
        Ok(Self {
            shared,
            damage,
            cached: None,
            _processes: procs,
            _tmp: tmp,
            conn,
            root,
            w,
            h,
        })
    }
    pub fn changed(&mut self) -> Result<bool> {
        let mut dirty = self.cached.is_none() || self.damage.is_none();
        while let Some(event) = self.conn.poll_for_event()? {
            if matches!(event, Event::DamageNotify(_)) {
                dirty = true;
            }
        }
        if dirty {
            if let Some(id) = self.damage {
                damage::subtract(&self.conn, id, 0u32, 0u32)?;
            }
            self.refresh()?;
        }
        Ok(dirty)
    }
    pub fn image(&self) -> Option<&cairo::ImageSurface> {
        self.cached.as_ref()
    }
    fn refresh(&mut self) -> Result<()> {
        if let Some(shared) = &self.shared {
            shared.image.flush();
            let reply = shm::get_image(
                &self.conn,
                self.root,
                0,
                0,
                self.w,
                self.h,
                !0,
                ImageFormat::Z_PIXMAP.into(),
                shared.segment,
                0,
            )?
            .reply();
            if reply.is_ok() {
                shared.image.mark_dirty();
                self.cached = Some(shared.image.clone());
                return Ok(());
            }
            self.shared = None;
        }
        self.cached = Some(cairo::ImageSurface::create_for_data(
            self.frame()?,
            cairo::Format::Rgb24,
            self.w.into(),
            self.h.into(),
            i32::from(self.w) * 4,
        )?);
        Ok(())
    }
    fn frame(&self) -> Result<Vec<u8>> {
        let data = self
            .conn
            .get_image(ImageFormat::Z_PIXMAP, self.root, 0, 0, self.w, self.h, !0)?
            .reply()?
            .data;
        ensure!(
            data.len() == self.w as usize * self.h as usize * 4,
            "Unexpected X11 pixel format"
        );
        Ok(data)
    }
    pub fn input(&self, t: u8, k: u8, x: i16, y: i16) -> Result<()> {
        xtest::fake_input(&self.conn, t, k, 0, self.root, x, y, 0)?;
        self.conn.flush()?;
        Ok(())
    }
    pub fn capture(&mut self, dir: PathBuf) -> Result<std::thread::JoinHandle<Result<PathBuf>>> {
        self.refresh()?;
        let mut data = Vec::new();
        self.cached
            .as_ref()
            .unwrap()
            .with_data(|bytes| data.extend_from_slice(bytes))?;
        let (w, h) = (self.w, self.h);
        Ok(std::thread::spawn(move || save(&dir, w, h, data)))
    }
}
fn save(dir: &Path, w: u16, h: u16, data: Vec<u8>) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let dest = dir.join(format!(
        "Virtual-Snap-{}x{}-{}.png",
        w,
        h,
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
    ));
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let mut encoder = png::Encoder::new(tmp.as_file_mut(), w.into(), h.into());
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgb(&data))?;
    writer.finish()?;
    tmp.persist_noclobber(&dest)?;
    Ok(dest)
}
impl Session {
    pub fn exited(&mut self) -> Result<bool> {
        Ok(self._processes.0.last_mut().unwrap().try_wait()?.is_some())
    }
}
fn rgb(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    for b in data.chunks_exact(4) {
        out.extend_from_slice(&[b[2], b[1], b[0]]);
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scaling() {
        assert_eq!(gtk_scale(1.25), (1., 1.25));
        assert_eq!(gtk_scale(2.), (2., 1.));
        assert_eq!(gtk_scale(1.75), (2., 0.875));
    }
    #[test]
    fn pixels() {
        assert_eq!(rgb(&[1, 2, 3, 0, 4, 5, 6, 0]), [3, 2, 1, 6, 5, 4]);
    }
    #[test]
    fn names() {
        assert!(valid_name("Studio 1"));
        assert!(!valid_name("../other"));
        assert!(!valid_name(" "));
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires Xvfb, Openbox and an X11 socket directory"]
fn preview_transfer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut session = Session::launch(
        &Profile {
            width: 3840,
            height: 2160,
            scale: 1.,
            command: "sleep 30".into(),
            ..Profile::default()
        },
        dir.path(),
    )?;
    assert!(session.damage.is_some());
    session.refresh()?;
    assert!(session.shared.is_some());
    let start = std::time::Instant::now();
    for _ in 0..12 {
        std::hint::black_box(session.frame()?);
    }
    let old = start.elapsed() / 12;
    let start = std::time::Instant::now();
    for _ in 0..12 {
        session.refresh()?;
    }
    println!(
        "Mean 4K read: socket {old:?}, shared {:?}",
        start.elapsed() / 12
    );
    std::thread::sleep(Duration::from_millis(300));
    session.changed()?;
    let mut idle = 0;
    for _ in 0..30 {
        if session.changed()? {
            idle += 1;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    println!("Idle refresh count: {idle}/30");
    assert!(idle < 3);
    Ok(())
}
