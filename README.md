<p align="center">
  <img src="assets/icons/ReleaseFrame_Logo.png" alt="ReleaseFrame Logo" width="128" />
</p>

# ReleaseFrame — 4K screenshots for software releases

Create crisp **4K screenshots of your Linux desktop application using a 1080p monitor**. ReleaseFrame gives your app a virtual 3840 × 2160 display and shows you an interactive preview that fits on your screen. Arrange your product, capture the result, and save a full-resolution PNG for your website, release announcement, documentation, or app listing.

A 4K monitor is not required. ReleaseFrame runs the application on a virtual desktop, so you can open dialogs, prepare sample content, and capture the interface as it appears in the app.


![ReleaseFrame previewing a 4K desktop application](docs/releaseframe.png)

## Prepare screenshots for your next release

- **Capture in 4K from a 1080p monitor.** The preview fits your screen while the saved image keeps its full 3840 × 2160 resolution.
- **Stage the real desktop app.** Use the mouse and keyboard to arrange windows, open files, and show dialogs before capturing.
- **Make the interface readable.** Set the app's UI scale before launch, then adjust preview zoom independently while framing a shot.
- **Keep release setups ready.** Save separate profiles for different themes, products, or screenshot collections.
- **Work with Linux desktop apps.** Choose an X11 or Wayland session and launch an executable or a development command.
- **Export lossless PNGs.** Capture the complete virtual display without the ReleaseFrame controls or host desktop.

The preview can also use custom resolutions up to 7680 × 4320. Your application's scaling support and the available system resources affect the result.

## Install and run

Use a Linux desktop running X11 or Wayland. You need Git, a current Rust toolchain with Cargo, a C compiler, pkg-config, GTK 3 development files, Xvfb, xauth, and D-Bus with `dbus-run-session`. Install Openbox for X11 apps and Weston with the X11 backend and kiosk shell for Wayland apps.

**Arch Linux**

```sh
sudo pacman -S --needed git base-devel rust pkgconf gtk3 xorg-server-xvfb xorg-xauth dbus openbox weston
```

If you use rustup, omit `rust` from that command.

**Debian or Ubuntu**

```sh
sudo apt update
sudo apt install git build-essential pkg-config libgtk-3-dev xvfb xauth dbus-daemon openbox weston
```

Install a current stable Rust toolchain if `cargo --version` or `rustc --version` fails, or if your distribution ships an older compiler.

**Clone and launch**

```sh
git clone https://github.com/BeetleBot/ReleaseFrame.git
cd ReleaseFrame
cargo run --locked
```

Cargo downloads the Rust dependencies and builds the app on the first run. For later launches, run `cargo run --locked` from the same folder. The included `./"ReleaseFrame"` launcher also starts the debug binary, but only builds it when missing. Use Cargo after pulling updates.

## Take a 4K product screenshot on a 1080p monitor

1. Enter a **Profile** name, or keep **Default**.
2. Next to **Executable**, click **Browse** and choose the Linux application you want to capture. Leave **Command** empty.
3. Choose **X11** or **Wayland** for the guest app. For a first 4K capture, try **3840 × 2160** and **200% UI scale**.
4. Choose **Save PNGs to** or keep `~/Pictures/ReleaseFrame/`.
5. Click **Launch**, then click inside the preview. Use your mouse and keyboard to arrange the app, open a document, or show a dialog.
6. Click **Capture PNG**. Wait for the status line to show the saved path. Each filename includes the resolution and a timestamp. You can take more shots without restarting the session.
7. Save your work in the app before clicking **Stop**. Stopping the session or closing ReleaseFrame terminates the guest processes.

### Launch a development project

Set **Working directory** to the project folder and enter its usual start command, such as `npm run dev` for a project with a desktop development script. The command must start a graphical app in the foreground. A server alone will leave the display empty.

**Command** overrides **Executable** and runs through `/bin/sh -c`. Only run commands you trust. If a project depends on tools installed in your usual home directory, a compiled executable may be easier to launch from a fresh profile.

## Size the app and the preview

| Control | What it changes | When to use it |
| --- | --- | --- |
| **Width** and **Height** | Output size from 640–7680 pixels wide and 480–4320 pixels high | Set before launch. Choose 1920 × 1080 for HD, 3840 × 2160 for 4K, or 7680 × 4320 for 8K. |
| **UI scale %** | Size of supported app controls and text in the PNG | Set 50–300% before launch. Stop and relaunch to change it. |
| **Fit** | Fits the whole display into the preview | Use for framing, especially on a smaller monitor. |
| **Preview zoom** | Magnification on your monitor only | Type 5–400% and press Enter, or adjust in 1% steps. Use the scrollbars to pan. |
| **Focus Mode** | Expands the preview across your monitor | Use the bottom bar to zoom, capture, check the saved path, or **Exit Focus**. |

If controls look tiny **in the saved PNG**, increase UI scale. At 200%, supported apps on a 4K display have roughly the layout of a 1920 × 1080 desktop. GTK uses whole-number widget scaling with a separate text adjustment for intermediate values. Qt supports fractional scaling. Some applications use their own zoom settings.

If you only want to inspect a detail, increase preview zoom. Even when you can see just one corner, **Capture PNG** saves the entire virtual display, including visible dialogs.

## Profiles and files on your PC

A successful launch saves the app path, command, working directory, display settings, and output folder. Choose **Load profile…** to restore them. Use a different name to start with a separate app home, preferences, data, and cache. Names can contain letters, numbers, spaces, hyphens, and underscores.

**Open a local file** from the guest app's file picker. Its Home shortcut points to the profile home. In GTK file pickers, press **Ctrl+L** and enter an absolute path such as `/home/alex/Documents/example.txt`. Other file pickers may use a location bar. Use your actual home path instead of `~`.

**Profile isolation does not protect your files.** Guest apps run as your Linux user. Saving changes to an original document changes the file on your PC. Use a copy for staging screenshots. Commands are saved in plain text, so keep secrets out of them.

## Compatibility and troubleshooting

- **X11** uses Openbox on an authenticated Xvfb display with TCP disabled. **Wayland** runs native clients in a nested Weston compositor using software rendering. Its kiosk shell can maximize windows. Both modes require Xvfb, regardless of your host desktop.
- **App exits or the preview stays empty.** Check `~/.local/share/releaseframe/profiles/<name>/session.log`. If set, `$XDG_DATA_HOME` replaces `~/.local/share`. The log is replaced on each launch. Check the executable path, permissions, and working directory. Some single-instance apps redirect to an existing window.
- **Input differs from your desktop.** Click the preview to focus it. ReleaseFrame forwards physical key codes, so the guest keyboard layout matters. Host shortcuts, clipboard contents, and desktop portals may behave differently.
- **Slow preview.** Try a smaller display while composing. Higher resolutions require more memory. Where available, MIT-SHM reuses a shared pixel buffer and XDamage skips unchanged frames. The preview checks for updates every 16 ms. PNG encoding runs in the background only when you capture.
- **Missing display tools.** The binary looks for utilities under `runtime/usr` beside the executable, then on `PATH`. A fresh checkout includes no bundled display utilities. Sandboxed packages and GPU-dependent apps may need additional configuration.

## Development checks

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

With Xvfb and Openbox installed, run the optional 4K transfer and idle-refresh test.

```sh
cargo test --locked preview_transfer -- --ignored --nocapture
```

## A note from the creator

I made ReleaseFrame for my own needs, so there may be issues I haven't encountered. If you find a problem, please [open an issue](https://github.com/BeetleBot/ReleaseFrame/issues) and I'll work on fixing it. If you'd like to contribute a fix for your own use case, pull requests are welcome. Thanks!
