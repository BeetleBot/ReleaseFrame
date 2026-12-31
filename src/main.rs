mod session;
use anyhow::{ensure, Result};
use gtk::{cairo, gdk, glib, prelude::*, Orientation::*};
use session::*;
use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

fn fit(w: i32, h: i32, s: &Session, zoom: f64) -> (f64, f64, f64) {
    let z = if zoom > 0. {
        zoom
    } else {
        (w as f64 / s.w as f64).min(h as f64 / s.h as f64)
    };
    (
        (w as f64 - s.w as f64 * z) / 2.,
        (h as f64 - s.h as f64 * z) / 2.,
        z,
    )
}
fn field(
    grid: &gtk::Grid,
    row: i32,
    title: &str,
    action: Option<gtk::FileChooserAction>,
) -> gtk::Entry {
    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.);
    grid.attach(&label, 0, row, 1, 1);
    let entry = gtk::Entry::new();
    entry.set_hexpand(true);
    grid.attach(&entry, 1, row, if action.is_some() { 1 } else { 2 }, 1);
    if let Some(a) = action {
        let browse = gtk::Button::with_label("Browse");
        let e = entry.clone();
        browse.connect_clicked(move |b| {
            let parent = b.toplevel().and_then(|w| w.downcast::<gtk::Window>().ok());
            let chooser = gtk::FileChooserNative::new(
                Some("Select path"),
                parent.as_ref(),
                a,
                Some("Select"),
                Some("Cancel"),
            );
            if chooser.run() == gtk::ResponseType::Accept {
                if let Some(f) = chooser.filename() {
                    e.set_text(&f.to_string_lossy());
                }
            }
        });
        grid.attach(&browse, 2, row, 1, 1);
    }
    entry
}
#[derive(Clone)]
struct Fields {
    program: gtk::Entry,
    command: gtk::Entry,
    cwd: gtk::Entry,
    output: gtk::Entry,
    w: gtk::SpinButton,
    h: gtk::SpinButton,
    backend: gtk::ComboBoxText,
    scale: gtk::SpinButton,
}
impl Fields {
    fn get(&self) -> Profile {
        Profile {
            program: self.program.text().into(),
            command: self.command.text().into(),
            cwd: self.cwd.text().into(),
            output: self.output.text().into(),
            width: self.w.value_as_int() as u16,
            height: self.h.value_as_int() as u16,
            wayland: self.backend.active() == Some(1),
            scale: self.scale.value() / 100.,
        }
    }
    fn set(&self, p: &Profile) {
        self.program.set_text(&p.program);
        self.command.set_text(&p.command);
        self.output.set_text(&p.output);
        self.cwd.set_text(&p.cwd);
        self.w.set_value(p.width.into());
        self.h.set_value(p.height.into());
        self.scale.set_value(p.scale * 100.);
        self.backend.set_active(Some(p.wayland as u32));
    }
}
type Live = Rc<RefCell<Option<Session>>>;
fn preview(area: &gtk::DrawingArea, live: Live, zoom: Rc<Cell<f64>>) {
    area.set_can_focus(true);
    area.add_events(gdk::EventMask::ALL_EVENTS_MASK);
    let l = live.clone();
    let factor = zoom.clone();
    area.connect_draw(move |a, c| {
        c.set_source_rgb(0.055, 0.065, 0.085);
        let _ = c.paint();
        if let Some(s) = l.borrow().as_ref() {
            let (x, y, z) = fit(a.allocated_width(), a.allocated_height(), s, factor.get());
            if let Some(img) = s.image() {
                c.translate(x, y);
                c.scale(z, z);
                let _ = c.set_source_surface(img, 0., 0.);
                c.source().set_filter(cairo::Filter::Bilinear);
                let _ = c.paint();
            }
        }
        glib::Propagation::Proceed
    });
    let keys = RefCell::new(std::collections::HashSet::new());
    area.connect_event(move |a, e| {
        use gdk::EventType::*;
        let guard = live.borrow();
        let Some(s) = guard.as_ref() else {
            return glib::Propagation::Proceed;
        };
        let send = |t, k| {
            let _ = s.input(t, k, 0, 0);
        };
        match e.event_type() {
            MotionNotify | ButtonPress | ButtonRelease | Scroll => {
                let (x, y, z) = fit(a.allocated_width(), a.allocated_height(), s, zoom.get());
                if let Some((px, py)) = e.coords() {
                    let (u, v) = (((px - x) / z).floor(), ((py - y) / z).floor());
                    if e.event_type() != ButtonRelease
                        && (u < 0. || v < 0. || u >= s.w as f64 || v >= s.h as f64)
                    {
                        return glib::Propagation::Proceed;
                    }
                    let _ = s.input(
                        6,
                        0,
                        u.clamp(0., s.w as f64 - 1.) as i16,
                        v.clamp(0., s.h as f64 - 1.) as i16,
                    );
                }
                if let Some(b) = e.downcast_ref::<gdk::EventButton>() {
                    a.grab_focus();
                    send(
                        if e.event_type() == ButtonPress { 4 } else { 5 },
                        b.button() as u8,
                    );
                }
                if let Some(b) = e.downcast_ref::<gdk::EventScroll>() {
                    use gdk::ScrollDirection::*;
                    let k = match b.direction() {
                        Up => 4,
                        Down => 5,
                        Left => 6,
                        Right => 7,
                        _ if b.delta().1 < 0. => 4,
                        _ => 5,
                    };
                    send(4, k);
                    send(5, k);
                }
            }
            KeyPress | KeyRelease => {
                if let Some(k) = e.downcast_ref::<gdk::EventKey>() {
                    let code = k.hardware_keycode() as u8;
                    if e.event_type() == KeyPress {
                        keys.borrow_mut().insert(code);
                        send(2, code);
                    } else {
                        keys.borrow_mut().remove(&code);
                        send(3, code);
                    }
                }
            }
            FocusChange => {
                for code in keys.borrow_mut().drain() {
                    send(3, code);
                }
                return glib::Propagation::Proceed;
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
}

fn main() -> Result<()> {
    gtk::init()?;
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let data_dir = glib::user_data_dir();
    let old_profiles = data_dir.join("virtual-snap");
    let new_profiles = data_dir.join("releaseframe");
    if !new_profiles.exists() && old_profiles.exists() {
        fs::rename(&old_profiles, &new_profiles)?;
    }
    let profiles = new_profiles.join("profiles");
    fs::create_dir_all(&profiles)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&profiles, fs::Permissions::from_mode(0o700))?;
    let win = gtk::Window::new(gtk::WindowType::Toplevel);
    win.set_title("ReleaseFrame");
    win.set_default_size(1080, 330);
    let body = gtk::Box::new(Vertical, 12);
    body.set_border_width(16);
    win.add(&body);
    let bar = gtk::Box::new(Horizontal, 10);
    body.pack_start(&bar, false, false, 0);
    let title = gtk::Label::new(None);
    title.set_markup("<span size='x-large' weight='bold'>ReleaseFrame</span>");
    bar.pack_start(&title, false, false, 8);
    let launch = gtk::Button::with_label("Launch");
    let stop = gtk::Button::with_label("Stop");
    let capture = gtk::Button::with_label("Capture PNG");
    for b in [&capture, &stop, &launch] {
        bar.pack_end(b, false, false, 0);
    }
    capture.style_context().add_class("suggested-action");
    launch.style_context().add_class("suggested-action");
    let grid = gtk::Grid::new();
    grid.set_row_spacing(10);
    grid.set_column_spacing(12);
    body.pack_start(&grid, false, false, 0);
    let name = field(&grid, 0, "Profile", None);
    name.set_text("Default");
    let saved = gtk::ComboBoxText::new();
    saved.append_text("Load profile…");
    saved.set_active(Some(0));
    for d in fs::read_dir(&profiles)?.flatten() {
        if d.path().join("settings.json").exists() {
            saved.append_text(&d.file_name().to_string_lossy());
        }
    }
    grid.attach(&saved, 3, 0, 1, 1);
    use gtk::FileChooserAction::*;
    let program = field(&grid, 1, "Executable", Some(Open));
    let command = field(&grid, 2, "Command", None);
    command.set_placeholder_text(Some("Optional shell command • overrides executable"));
    let cwd = field(&grid, 3, "Working directory", Some(SelectFolder));
    let output = field(&grid, 4, "Save PNGs to", Some(SelectFolder));
    let backend = gtk::ComboBoxText::new();
    backend.append_text("X11");
    backend.append_text("Wayland");
    grid.attach(&backend, 3, 1, 1, 1);
    let w = gtk::SpinButton::with_range(640., 7680., 1.);
    let h = gtk::SpinButton::with_range(480., 4320., 1.);
    let scale = gtk::SpinButton::with_range(50., 300., 5.);
    scale.set_tooltip_text(Some(
        "Guest scale in percent. Fractional GTK scaling affects text. Relaunch to apply.",
    ));
    for (i, (desc, b)) in [("Width", &w), ("Height", &h), ("UI scale %", &scale)]
        .into_iter()
        .enumerate()
    {
        let row = gtk::Box::new(Horizontal, 6);
        row.pack_start(&gtk::Label::new(Some(desc)), false, false, 0);
        row.pack_end(b, false, false, 0);
        grid.attach(&row, 3, i as i32 + 2, 1, 1);
    }
    let fields = Fields {
        program,
        command,
        cwd,
        output,
        w,
        h,
        backend,
        scale,
    };
    fields.set(&Profile {
        width: 3840,
        height: 2160,
        scale: 2.,
        output: home.join("Pictures/ReleaseFrame").to_string_lossy().into(),
        ..Default::default()
    });
    let area = gtk::DrawingArea::new();
    area.set_size_request(480, 270);
    let scroll = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    scroll.set_overlay_scrolling(false);
    scroll.add(&area);
    body.pack_start(&scroll, true, true, 0);
    let zoom = gtk::Box::new(Horizontal, 4);
    let fit_button = gtk::ToggleButton::with_label("Fit");
    fit_button.set_active(true);
    let level = gtk::SpinButton::with_range(5., 400., 1.);
    level.set_value(100.);
    level.set_tooltip_text(Some(
        "Preview zoom, 5–400%. Type a percentage and press Enter.",
    ));
    zoom.add(&fit_button);
    zoom.add(&level);
    zoom.add(&gtk::Label::new(Some("%")));
    bar.pack_end(&zoom, false, false, 0);
    let status = gtk::Label::new(Some(
        "Choose an executable or enter a command, then launch your virtual display.",
    ));
    status.set_xalign(0.);
    status.set_selectable(true);
    status.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    body.pack_end(&status, false, false, 0);
    let focus = gtk::ToggleButton::with_label("Focus Mode");
    bar.pack_end(&focus, false, false, 0);
    let note = gtk::Label::new(None);
    note.set_xalign(0.);
    note.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    bar.pack_start(&note, true, true, 8);
    status
        .bind_property("label", &note, "label")
        .sync_create()
        .build();
    note.set_no_show_all(true);
    focus.connect_toggled({
        let window = win.downgrade();
        let body = body.downgrade();
        let bar = bar.downgrade();
        let status = status.clone();
        let stop = stop.clone();
        let area = area.clone();
        move |button| {
            let (Some(window), Some(body), Some(bar)) =
                (window.upgrade(), body.upgrade(), bar.upgrade())
            else {
                return;
            };
            let active = button.is_active();
            button.set_label(if active { "Exit Focus" } else { "Focus Mode" });
            title.set_visible(!active);
            stop.set_visible(!active);
            status.set_visible(!active);
            note.set_visible(active);
            body.set_border_width(if active { 4 } else { 16 });
            body.set_spacing(if active { 4 } else { 12 });
            body.reorder_child(&bar, if active { 2 } else { 0 });
            if active {
                window.fullscreen();
            } else {
                window.unfullscreen();
            }
            area.grab_focus();
        }
    });
    let live: Live = Default::default();
    let factor = Rc::new(Cell::new(0.));
    preview(&area, live.clone(), factor.clone());
    let syncing = Rc::new(Cell::new(false));
    area.connect_size_allocate({
        let fit = fit_button.clone();
        let level = level.clone();
        let syncing = syncing.clone();
        let fields = fields.clone();
        move |_, size| {
            if fit.is_active() {
                let pct = 100.
                    * (size.width() as f64 / fields.w.value())
                        .min(size.height() as f64 / fields.h.value());
                syncing.set(true);
                level.set_value(pct.round());
                syncing.set(false);
            }
        }
    });
    let update = {
        let fields = fields.clone();
        let area = area.clone();
        move |value: f64| {
            let z = value / 100.;
            factor.set(z);
            area.set_size_request(
                (fields.w.value() * z).ceil().max(1.) as i32,
                (fields.h.value() * z).ceil().max(1.) as i32,
            );
            area.queue_draw();
        }
    };
    fit_button.connect_toggled({
        let level = level.clone();
        let update = update.clone();
        move |button| {
            update(if button.is_active() {
                0.
            } else {
                level.value()
            });
        }
    });
    level.connect_value_changed({
        let fit = fit_button.clone();
        move |b| {
            if !syncing.get() {
                fit.set_active(false);
                update(b.value());
            }
        }
    });
    level.connect_activate({
        let area = area.clone();
        let fit = fit_button.clone();
        move |_| {
            fit.set_active(false);
            area.grab_focus();
        }
    });
    let mode = {
        let grid = grid.clone();
        let window = win.downgrade();
        let launch = launch.clone();
        let capture = capture.clone();
        let stop = stop.clone();
        let area = area.clone();
        move |running: bool| {
            grid.set_visible(!running);
            scroll.set_visible(running);
            focus.set_visible(running);
            zoom.set_visible(running);
            if !running {
                focus.set_active(false);
                fit_button.set_active(true);
            }
            if let Some(w) = window.upgrade() {
                if !w.is_maximized() {
                    w.resize(1080, if running { 740 } else { 330 });
                }
            }
            launch.set_visible(!running);
            stop.set_visible(running);
            capture.set_visible(running);
            area.queue_draw();
            if running {
                area.grab_focus();
            }
        }
    };
    let load = {
        let fields = fields.clone();
        let name = name.clone();
        let profiles = profiles.clone();
        let status = status.clone();
        move |n: &str| {
            if !valid_name(n) {
                return;
            }
            if let Ok(data) = fs::read(profiles.join(n).join("settings.json")) {
                if let Ok(p) = serde_json::from_slice::<Profile>(&data) {
                    fields.set(&p);
                    name.set_text(n);
                } else {
                    status.set_text("Cannot read profile settings");
                }
            }
        }
    };
    load("Default");
    saved.connect_changed(move |b| {
        if b.active() != Some(0) {
            if let Some(n) = b.active_text() {
                load(&n);
            }
            b.set_active(Some(0));
        }
    });
    let report = {
        let status = status.clone();
        move |r: Result<String>| status.set_text(&r.unwrap_or_else(|e| format!("{e:#}")))
    };
    launch.connect_clicked({
        let report = report.clone();
        let fields = fields.clone();
        let live = live.clone();
        let mode = mode.clone();
        move |_| {
            report((|| {
                let n = name.text();
                let n = n.trim();
                ensure!(
                    valid_name(n),
                    "Use letters, numbers, spaces, - or _ for the profile name"
                );
                let base = profiles.join(n);
                fs::create_dir_all(&base)?;
                let p = fields.get();
                ensure!(
                    Path::new(&p.output).is_absolute(),
                    "Choose an absolute output folder"
                );
                ensure!(
                    !p.command.is_empty() || Path::new(&p.program).is_file(),
                    "Choose an executable or enter a command"
                );
                let conf = base.join("settings.json");
                let new = !conf.exists();
                let session = Session::launch(&p, &base)?;
                fs::write(&conf, serde_json::to_vec_pretty(&p)?)?;
                if new {
                    saved.append_text(n);
                }
                *live.borrow_mut() = Some(session);
                mode(true);
                Ok(format!(
                    "{}   •   {} × {}   •   Click inside the preview to type",
                    n, p.width, p.height
                ))
            })())
        }
    });
    capture.connect_clicked({
        let live = live.clone();
        let area = area.clone();
        move |button| {
            let Some(result) = live
                .borrow_mut()
                .as_mut()
                .map(|s| s.capture(PathBuf::from(fields.output.text().as_str())))
            else {
                return;
            };
            area.grab_focus();
            match result {
                Err(e) => report(Err(e)),
                Ok(job) => {
                    button.set_sensitive(false);
                    report(Ok("Saving PNG…".into()));
                    let button = button.clone();
                    let report = report.clone();
                    let mut pending = Some(job);
                    glib::timeout_add_local(Duration::from_millis(30), move || {
                        if !pending.as_ref().unwrap().is_finished() {
                            return glib::ControlFlow::Continue;
                        }
                        let result = pending
                            .take()
                            .unwrap()
                            .join()
                            .unwrap_or_else(|_| Err(anyhow::anyhow!("Saving failed")));
                        report(result.map(|p| format!("Saved {}", p.display())));
                        button.set_sensitive(true);
                        glib::ControlFlow::Break
                    });
                }
            }
        }
    });
    stop.connect_clicked({
        let live = live.clone();
        let mode = mode.clone();
        let status = status.clone();
        move |_| {
            live.borrow_mut().take();
            mode(false);
            status.set_text("Session stopped");
        }
    });
    glib::timeout_add_local(Duration::from_millis(16), {
        let live = live.clone();
        let mode = mode.clone();
        move || {
            let mut state = live.borrow_mut();
            if let Some(s) = state.as_mut() {
                if s.exited().unwrap_or(true) {
                    state.take();
                    drop(state);
                    mode(false);
                    status.set_text(
                        "Application exited. Check session.log in the profile folder for details.",
                    );
                } else {
                    match s.changed() {
                        Ok(true) => area.queue_draw(),
                        Ok(false) => {}
                        Err(e) => status.set_text(&format!("Preview error: {e}")),
                    }
                }
            }
            glib::ControlFlow::Continue
        }
    });
    win.connect_delete_event(move |_, _| {
        if !capture.is_sensitive() {
            return glib::Propagation::Stop;
        }
        live.borrow_mut().take();
        gtk::main_quit();
        glib::Propagation::Proceed
    });
    win.show_all();
    mode(false);
    gtk::main();
    Ok(())
}
