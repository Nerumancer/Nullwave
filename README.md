# Nullwave
An app that allows device 2 device communication via bluetooth so me and my friend can communicate in class even if the school wifi is down.

Nullwave is a small standalone **desktop app** for Linux. It links two devices
directly over Bluetooth Low Energy. It opens its own native window (GTK 4) with
a chat layout and a dark terminal-style look: a top bar, a status line, a
message log, a message box and buttons. It is one small Rust program with no
terminal, no browser, no web view, no server and no account. You open the
device list, pick the other device, and the other user accepts the request in
their window. Each chat is encrypted end to end. Both sides can send at any
time.

**Primary target: Fedora Linux** (latest release; GNOME or Niri with DMS). It
needs the GTK 4.12 or newer runtime, which Fedora Workstation already has.
Wayland and X11 both work. Linux packages (`.deb`, `.rpm`, AppImage, Flatpak),
macOS builds for Apple Silicon and Intel, and Windows builds for x86_64 and
arm64 are made by GitHub Actions. See
[Downloads and releases](#downloads-and-releases). The macOS and Windows builds
have not been started by hand on a real Mac or Windows machine yet.

## What it is
- **One small standalone Rust binary** (about 1.4 MB) with a native GTK 4
  desktop window. It is not a terminal app and not a web app.
- **Your logo as the app icon.** The cyan and magenta wave ribbon is in the
  top bar, in the window icon, and in the app menu icon. The installer adds
  icons at several sizes for the current user.
- **Launcher entry.** The installer adds a "Nullwave" entry to your app menu
  (the desktop file `io.github.nerumancer.Nullwave.desktop`). Start it from
  the app menu, from a launcher like the DMS launcher or fuzzel, or with the
  `nullwave` command.
- **Name from the device.** Your login user name (`USER`) is your display name.
  There is no sign-up and no profile.
- **Pick the device, accept the request.** Nullwave does not connect to the
  first device it hears. Click `[ DEVICES ]` to scan for up to 8 seconds and
  pick a device from the list. The other device shows a chat request in its
  window: nothing is shared until that user clicks `[ ACCEPT ]`. `[ DECLINE ]`
  closes the request. Both sides can type and send images once the chat is
  open.
- **Encrypted chats.** Each chat gets fresh keys on both devices (X25519 key
  exchange, HKDF-SHA256) and every text and image is sealed with
  ChaCha20-Poly1305 before it goes on the radio. Both windows show the same
  6-digit check code; compare it with the other person to rule out a
  man-in-the-middle. The keys live only in memory and are gone when the chat
  ends.
- **Quiet radio.** Nullwave scans only while the `DEVICES` panel is open,
  advertises slowly (about once a second) so others can find it, and sends a
  small keepalive every 10 seconds during a chat. It does not keep the radio
  busy between these moments, so headphones and other Bluetooth apps keep
  working.
- **Update from the app.** Open `[ SETTINGS ]` and click `[ UPDATE ]`. Nullwave
  reads `install.sh` from GitHub, downloads the newest Linux x86_64 build,
  checks it against the SHA-256 in `install.sh`, and swaps it in for the
  running program. Close and reopen Nullwave to use the new build. If the
  check fails, nothing is changed.
- **Text and images.** Text is sent as UTF-8. Pick a PNG or JPEG picture with
  the `[ IMG ]` button or drag and drop a file onto the window. An image is
  shrunk to at most 112 px on its long edge and re-encoded as low-quality JPEG
  (first try: quality 45; it falls back to smaller sizes if it is still over
  10 KB). In a test, a 1.97 MB, 1184×880 photo became a 3.1 KB, 112×83 JPEG.
  The receiver sees it as a small picture right in the chat log (about 96 px
  wide for a 112 px image; smaller pictures scale up to 96 px wide, capped at
  240 px). The original file stays on the sending device.
- **Messaging-app layout with a terminal look.** Dark background, monospace
  text and green highlights. The top bar holds the logo, `NULLWAVE`, your
  advertisement name `nw-…` with the link state, and the `[ DEVICES ]`,
  `[ SETTINGS ]`, `[ INFO ]` and `[ HELP ]` buttons. Below it is a status line (`IDLE`,
  `SCANNING`, `WAITING`, `REQUEST`, `READY`, `STARTING` or `RADIO ERROR`) and
  the chat name (`NEW CHAT` or the peer's user name with `ENCRYPTED`). The
  chat log has `YOU`, peer, `SYS` and `ERROR` rows with times, selectable text
  and inline image thumbnails. Below it are the message row (`>` prompt, text
  box and `SEND` button) and the `[ IMG ]` and `[ CLEAR ]` buttons.
  `DEVICES`, `SETTINGS`, a chat request, `INFO`, `HELP` and the clear-chat
  question open in a centered panel on a dimmed window. Close a normal panel with its
  `[ X ]` button, with `Esc`, or by clicking outside it. A chat request has no
  close button: the user must click `[ ACCEPT ]` or `[ DECLINE ]`. There are
  no slash commands to learn.
- **No image generation.** Nullwave only sends the picture you choose. It never
  creates, downloads or edits pictures.

## Install on Fedora (one command)
Open a terminal and run one line:

```sh
curl -fsSL https://raw.githubusercontent.com/Nerumancer/Nullwave/main/install.sh | sh
```

That one line is the whole installation. You do not need to download
anything first.

The installer runs as your normal user and:
- downloads the ready-made Nullwave binary for x86_64 Linux (about 1.4 MB);
- checks its SHA-256 before installing;
- installs it as `~/.local/bin/nullwave`;
- adds `~/.local/bin` to PATH in your shell config (bash, zsh, fish; it
  respects `ZDOTDIR` and `XDG_CONFIG_HOME`);
- runs `nullwave --install-desktop`, which adds the "Nullwave" app-menu entry
  and the wave icons under `~/.local/share` (or `$XDG_DATA_HOME`);
- runs `nullwave --check` and prints any Bluetooth or GTK steps that still
  need you.

It downloads and installs about **1.4 MB** in total. It does not need Rust,
Cargo, rustup, gcc, `sudo`, or any other package. It changes nothing on the
system: no package installs, no Bluetooth settings, drivers, kernel modules,
udev rules, services or `/etc/bluetooth` edits. To update Nullwave later, open
`[ SETTINGS ]` in the window and click `[ UPDATE ]` (see
[Updates](#updates)), or run the same one-line command again.

**Requirement:** the GTK 4.12 or newer runtime (`libgtk-4.so.1`). Fedora
Workstation with GNOME already has it. If it is missing, run
`sudo dnf install gtk4` first; `nullwave --check` shows the GTK version it
finds.

After the install, open your app menu and start **Nullwave** (or open a new
terminal and run `nullwave`) on both devices. If the check says Bluetooth is
off, turn it on in GNOME Settings or the DMS quick panel.

The prebuilt binary is for x86_64 Linux (Fedora 40 or newer; built against
glibc 2.39) with GTK 4.12 or newer. On another CPU type or OS, build from
source below.

### Uninstall (one command)
Run this line to remove Nullwave:

```sh
curl -fsSL https://raw.githubusercontent.com/Nerumancer/Nullwave/main/install.sh | sh -s -- --uninstall
```

It removes the "Nullwave" app-menu entry and icons (with
`nullwave --uninstall-desktop`), removes `~/.local/bin/nullwave`, and removes
the PATH block the installer added to your shell config (bash, zsh, fish). The
rest of your shell config stays as it is. Nullwave stores no chat history or
settings, so there is nothing else to remove.

### Other CPU types and OSes (build from source)
The full source code is always in this repository:
https://github.com/Nerumancer/Nullwave. Use this section only when the
prebuilt x86_64 Linux binary cannot run on your machine. The one-line install
above does not need Rust, git, or a compiler.

**Linux with another CPU type** (aarch64, riscv64, loongarch64, ...): the
installer can build and install Nullwave from source:

```sh
curl -fsSL https://raw.githubusercontent.com/Nerumancer/Nullwave/main/install.sh | sh -s -- --from-source
```

It needs `rustc` 1.94 or newer, Cargo, a C linker (`cc`), `pkg-config`, and
the GTK 4.12 or newer development files. On Fedora install them first with
`sudo dnf install gcc pkgconf-pkg-config gtk4-devel`. On Debian or Ubuntu use
`sudo apt install build-essential pkg-config libgtk-4-dev`. If `cargo
--version` fails, install Rust from https://rustup.rs first and open a new
terminal. The script stops with a clear message when Cargo, `pkg-config` or
GTK 4 development files are missing; it never installs Rust or packages for
you. A source build downloads tens of MB of Cargo crates and uses a few
hundred MB on disk for the build. The normal prebuilt install stays at about
1.4 MB.

On immutable Fedora variants (Silverblue, Kinoite and derivatives), the
one-command installer works as-is because it only writes to your home folder.
For a source build, use a Toolbox or Distrobox container with the packages
above instead of layering packages on the host.

**macOS and Windows:** built by GitHub Actions, not by `install.sh`.
`install.sh` stops on macOS and Windows. See
[Downloads and releases](#downloads-and-releases).

## Downloads and releases
The workflow in `.github/workflows/build.yml` runs on GitHub for every push and
pull request and uploads these files as artifacts on the run page in the
Actions tab:

| Build | File | Contents |
| --- | --- | --- |
| Linux x86_64 | `nullwave-linux-x86_64.tar.gz` | `nullwave` release binary (same code as `dist/`) |
| Debian / Ubuntu | `nullwave_0.1.1_amd64.deb` | binary, desktop entry, icons, AppStream metainfo |
| Fedora / RPM | `nullwave-0.1.1-1.x86_64.rpm` | binary, desktop entry, icons, AppStream metainfo |
| AppImage | `nullwave-0.1.1-x86_64.AppImage` | portable directory image, run with `chmod +x` and start |
| Flatpak | `nullwave-0.1.1-x86_64.flatpak` | bundle for `org.gnome.Platform//49` |
| macOS (Apple Silicon) | `nullwave-macos-arm64.zip` | `Nullwave.app`, built by `./macos-app.sh` |
| macOS (Intel) | `nullwave-macos-x86_64.zip` | `Nullwave.app` with bundled GTK 4 (macOS 12 or newer), built by `./macos-gtk4-intel.sh` and `./macos-app.sh` |
| Windows x86_64 | `nullwave-windows-x86_64.zip` | `bin/nullwave.exe`, GTK 4 runtime, loaders, schemas, icons, `README.txt` |
| Windows arm64 | `nullwave-windows-arm64.zip` | same layout, Windows on ARM build |

There is no 32-bit Windows (x86) build: MSYS2, which supplies the GTK 4
runtime used by the Windows zip, no longer ships GTK 4 for 32-bit Windows.

A GitHub Release also includes `SHA256SUMS.txt`.

**To make a release**, push a tag that starts with `v`, for example
`git tag v0.1.1 && git push origin v0.1.1`. The release job waits for every
build, makes `SHA256SUMS.txt`, and attaches all files to the release page under
**Releases**. Tags that start with `v0.` are marked as pre-releases.

**Linux packages** (each keeps the GTK 4.12+ runtime of your desktop):
- `.deb`: `sudo apt install ./nullwave_0.1.1_amd64.deb` (needs `libgtk-4-1`,
glibc 2.39 or newer).
- `.rpm`: `sudo dnf install ./nullwave-0.1.1-1.x86_64.rpm` (needs `gtk4`,
glibc 2.39 or newer).
- AppImage: `chmod +x nullwave-0.1.1-x86_64.AppImage && ./nullwave-0.1.1-x86_64.AppImage`.
- Flatpak: `flatpak install --user ./nullwave-0.1.1-x86_64.flatpak`.

All four Linux packages add `/usr/bin/nullwave` (or `/app/bin/nullwave` inside
the Flatpak), the "Nullwave" app-menu entry and the wave icons. The `.deb`,
`.rpm` and AppImage packages are x86_64 only; the Flatpak is built on x86_64.

**Windows (GitHub Actions build, not yet run on Windows)**
1. Unzip `nullwave-windows-x86_64.zip` (or the `-arm64` zip for Windows on
   ARM) and keep `bin`, `lib` and `share` together in one folder.
2. Turn Bluetooth on in **Settings → Bluetooth & devices**.
3. Start `bin\nullwave.exe` (or make a shortcut to it). A console window
   opens with it; leave that window open while Nullwave runs.

The Windows zip carries its own GTK 4 runtime; nothing is installed. Nullwave
uses the Windows Bluetooth LE API (WinRT) through the `webbluetooth` crate,
the same link code as Linux and macOS. It needs Windows 10 (1809 or newer) or
Windows 11 and a Bluetooth LE adapter. The in-app `[ SETTINGS ]` → `[ UPDATE ]`
works on Linux x86_64 only; on Windows, download the newest zip from Releases
and replace the folder. On Windows, `--check` prints basic facts only, and
`--install-desktop` is not used.

**macOS (port in progress)**
The Apple Silicon build needs GTK 4 from Homebrew at run time (it is not
bundled in the `.app`). The Intel build bundles GTK 4 inside the `.app`, needs
macOS 12 (Monterey) or newer, and needs no Homebrew GTK install. Both are
signed ad hoc (for the machine that made it, not for distribution). They have
not been started by hand on a Mac yet. See
[macOS port (in progress)](#macos-port-in-progress).

### macOS port (in progress)
GitHub Actions builds `dist/Nullwave.app` for Apple Silicon
(`aarch64-apple-darwin`) and Intel (`x86_64-apple-darwin`) on every push and
uploads each as a zip (see [Downloads and releases](#downloads-and-releases)).
The Intel job pours pinned Homebrew Intel GTK 4 bottles into
`/usr/local/nw-gtk` because Homebrew no longer ships Intel bottles of gtk4;
`macos-app.sh` then copies those libraries, GSettings schemas, icons and
fontconfig config into the `.app`. The Intel zip therefore needs no Homebrew
install, but it needs macOS 12 (Monterey) or newer (the bottles' minimum
version). There is no macOS installer. The app has not been started by hand on
a Mac yet. `install.sh` stops on macOS.

**What is prepared**
- The BlueZ, `/proc` and `/sys` code in `--check`, the BlueZ error hints in
  the radio code, and the freedesktop launcher (`--install-desktop`) sit
  behind Linux-only checks. On macOS, `nullwave --check` prints basic
  platform, display and GTK facts, and `--install-desktop` /
  `--uninstall-desktop` explain that they are Linux-only (exit status 1).
- The radio layer shares one code path: the `webbluetooth` crate talks to
  Apple's CoreBluetooth on macOS instead of BlueZ. The crate supports macOS on
  both Apple Silicon and Intel, for scanning and connecting, and for
  advertising with a GATT server.
- The `.app` bundle pieces are in place: `macos-app.sh` builds the release
  binary, wraps it in `dist/Nullwave.app` with `Contents/Info.plist` (from
  `macos/Info.plist.in`: bundle id, version and
  `NSBluetoothAlwaysUsageDescription`), makes `Nullwave.icns` from
  `assets/icon-1024.png` with `sips` and `iconutil`, and signs the bundle ad
  hoc for this Mac. `install.sh` and `--install-desktop` stay Linux-only.
- What was checked on the Linux build machine: the macOS branches of `ble.rs`,
  `crypto.rs`, `desktop.rs` and `doctor.rs` type-check for
  `aarch64-apple-darwin` and `x86_64-apple-darwin` (the radio and crypto files
  use the real crates, including the `webbluetooth` Apple backend; GTK is
  stubbed for `doctor.rs`), and all 61 Linux tests pass.
  `macos-app.sh` was run with stand-ins for the macOS tools, and its
  `Info.plist` template was parsed as a plist. Nothing was linked, built with
  real GTK or run on macOS yet.

**Bluetooth notes (macOS)**
- macOS has no BlueZ, `bluetoothd`, rfkill or system D-Bus. The first time
  Nullwave uses the radio, macOS asks for Bluetooth permission. Allow it in
  **System Settings → Privacy & Security → Bluetooth**.
- The app needs `NSBluetoothAlwaysUsageDescription` in its `Info.plist` (for a
  `.app` bundle) or built into the binary (for a plain command-line build).
  Without it, macOS can stop the app or deny the request. For a command-line
  binary, the permission prompt belongs to the program that starts it
  (Terminal, iTerm, an IDE), so that program also needs Bluetooth access.
- Apple's advertisement holds only the device name and service UUIDs, in a
  28-byte budget. The Nullwave name is up to 22 bytes (`nw-`, 8 hex digits,
  `-` and up to 10 name characters) and the service UUID is 16 bytes, so the
  UUID can move to the overflow area. Apple devices that ask for the UUID
  still see it; other scanners may miss it. Discovery must be tested between a
  Mac and a Linux device.
- Apple has no advertising interval setting. Nullwave's interval preference is
  ignored on macOS, and the radio advertises quickly while the app is in the
  foreground. Keep Nullwave in the foreground during a link.
- The link is Bluetooth Low Energy only. Nullwave does not pair or bond
  devices on any system, including macOS.

**GTK notes (macOS)**
- GTK 4 is bundled in the Intel build (4.14.5, from pinned Homebrew Intel
  bottles) and the app finds it inside `Contents/Frameworks`. The Apple
  Silicon build is not bundled: install GTK 4 with Homebrew (`brew install gtk4
  pkgconf`) and keep it installed; Nullwave loads those libraries at run time.
- For a local Apple Silicon build, use the Homebrew GTK 4 files:
  `export PKG_CONFIG_PATH="$(brew --prefix)/lib/pkgconfig:${PKG_CONFIG_PATH:-}"`.
  GTK 4.12 or newer is needed. For an Intel build against the isolated stack,
  run `./macos-gtk4-intel.sh` first (it needs `sudo` to create
  `/usr/local/nw-gtk`), then `./macos-app.sh`.
- A build needs Xcode Command Line Tools (`xcode-select --install`, for `cc`
  and the macOS SDK) and Rust 1.94 or newer. The iOS SDK is not needed for a
  Mac build; this port is for macOS only.
- `macos-app.sh` sets `PKG_CONFIG_PATH` for you, wraps the binary in
  `dist/Nullwave.app`, and adds `Info.plist` and `Nullwave.icns` (made from
  `assets/icon-1024.png`; `assets/icon.svg` is the source). There is no
  download or one-line installer for macOS yet.

**Build Nullwave.app on a Mac (one command, not tested yet)**
```sh
xcode-select --install                  # if the command line tools are missing
brew install gtk4 pkgconf
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust 1.94+
git clone https://github.com/Nerumancer/Nullwave.git
cd Nullwave
./macos-app.sh                          # builds dist/Nullwave.app
open dist/Nullwave.app                  # or double-click it in Finder
```

`./macos-app.sh` checks for Cargo, the Xcode Command Line Tools, `pkg-config`,
GTK 4 (4.12 or newer; Homebrew or the isolated `/usr/local/nw-gtk` stack),
`sips` and `iconutil`. It then builds with
`cargo build --release --locked`, writes `dist/Nullwave.app` with
`Contents/MacOS/Nullwave`, `Contents/Info.plist`, `Contents/PkgInfo` and
`Contents/Resources/Nullwave.icns`, and adds an ad-hoc signature for this Mac.
`./macos-app.sh --target aarch64-apple-darwin` or
`--target x86_64-apple-darwin` builds for a Mac CPU (the GitHub Actions jobs
run natively on an Apple Silicon and an Intel runner); that needs the Rust
target (`rustup target add ...`) and GTK 4 libraries for the same CPU.
`./macos-app.sh --help` lists the details.

The first start from Finder asks for Bluetooth permission; allow Nullwave in
**System Settings → Privacy & Security → Bluetooth**. The Apple Silicon app
loads GTK 4 from Homebrew, so keep the Homebrew `gtk4` package installed. The
Intel app carries its GTK 4 inside `Contents/Frameworks` and needs no Homebrew
install.

**What still needs a real Mac (not done here)**
1. **Start the built app on a real Mac.** GitHub Actions now compiles, links
   and packages `Nullwave.app` on macOS runners for Apple Silicon and Intel,
   and the bundled Intel app loads its bundled GTK 4 and prints its version
   there. Launch it from Finder on a physical Mac with Bluetooth, check
   `plutil -lint dist/Nullwave.app/Contents/Info.plist` and
   `codesign --verify dist/Nullwave.app`, and fix any runtime or window
   problem found there.
2. **Run `cargo test` on macOS** on Apple Silicon too and check for failures
   there (the Intel job runs it in CI). The Linux-only doctor and desktop-entry
   tests are skipped on macOS.
3. **Check the bundle on a real Mac**: the wave `.icns` icon in Finder and the
   Dock, launch from Finder, the app menu and Dock name, the file picker, drag
   and drop, HiDPI screens, and the quit shortcut (`Ctrl+Q` today; Mac users
   expect Command-Q). Check that the Bluetooth permission prompt shows the
   usage text from `Info.plist`.
4. **Check Bluetooth on real Macs**: does the radio start after permission is
   allowed? Test Mac ↔ Linux and Mac ↔ Mac, on Apple Silicon and Intel: the
   device list, an accepted request, a declined request, text, images, the
   check code and the next chat. Also check whether the Linux side can find
   the Mac (28-byte advertisement limit above).
5. **Decide on distribution.** The bundle from the script is signed ad hoc and
   works on this Mac only. To give a build to other people, you need Developer
   ID code signing and notarization with the paid Apple Developer Program. A
   download or one-line installer is not set up.
6. **Update this README** with the tested commands, app size and a download or
   install option once the first Mac builds work.

### Check before you run
On Linux, `nullwave --check` reads `/etc/os-release`, the kernel version, the
desktop and session variables, the display variables (`WAYLAND_DISPLAY` /
`DISPLAY`), the GTK version loaded from the system, `/sys/class/bluetooth`,
`/sys/class/rfkill`, and asks BlueZ over the system D-Bus one question: is a
powered adapter there? It prints hints and exits with status 1 if something
needs attention. It writes no files and opens no window. On macOS it only
prints basic platform, display and GTK facts and exits 0; it does not ask
CoreBluetooth.

### GNOME and Niri + DMS
- **GNOME**: turn Bluetooth on in Settings → Bluetooth. Start Nullwave from
  the app menu (or run `nullwave`). The wave icon shows in the app menu and
  the app switcher. GNOME 46 and newer ship GTK 4.14, which works.
- **Niri + DMS**: turn Bluetooth on in the DMS quick panel. Start Nullwave
  from the DMS launcher, fuzzel, or with `nullwave`. It is a normal GTK 4
  window on Wayland and does not need a terminal to stay open.
- **Window controls**: Nullwave draws its own title bar with minimize,
  maximize and close buttons. `Ctrl+Q` also closes the window.

## Does it touch my system?
Nullwave itself runs as your normal user and changes no Bluetooth or system
settings:

- **No system-wide install, no background service, no root needed.** Nullwave
  is one binary. The installer downloads it into `~/.local/bin/nullwave`, adds
  a marked PATH block to your own shell config, and calls
  `nullwave --install-desktop` to write the launcher entry and icons under
  your own data folder (`~/.local/share`, or `$XDG_DATA_HOME`). Use the
  uninstall command above to remove all of it.
- **The normal installer needs no root and installs no packages.** It does not
  run `dnf`, `rustup`, or `cargo`. It downloads one 1.4 MB binary and checks
  its SHA-256 before installing. It uses the GTK 4 runtime that your desktop
  already has. The optional `--from-source` mode needs an existing Rust 1.94+
  toolchain and GTK 4 development files, and builds with Cargo in its normal
  cache and build folder.
- **Nullwave makes no kernel or driver changes.** It loads no kernel modules,
  sets no module options, installs no udev rules, and does not edit
  `/etc/bluetooth/main.conf` or any other system file.
- **No pairing or bonding.** It never asks BlueZ to pair with a device.
- **Only BlueZ over the system D-Bus.** It uses the same Bluetooth service as
  `bluetoothctl`, GNOME Settings and DMS. Current BlueZ (5.88 on Fedora 45)
  lets any local user talk to `org.bluez` by default, so no group change is
  needed. It opens no raw HCI socket and needs no `CAP_NET_RAW`.
- **Clean exit.** When Nullwave quits or is killed, closing the D-Bus
  connection makes BlueZ remove its advertisement and GATT service.
- **Fallback instead of failing.** If BlueZ refuses the advertising or GATT
  server role, Nullwave keeps working: the status message says why advertising
  is off and `[ INFO ]` → `RADIO` shows the reason. This device can still open
  `[ DEVICES ]`, pick the other device and start an encrypted chat.

### Fedora notes
- **Bluetooth is off or blocked**: turn it on in GNOME Settings or the DMS
  quick panel. If `nullwave --check` shows a soft block, `rfkill unblock
  bluetooth` fixes it until the next toggle. Both commands only change the
  radio switch, nothing else.
- **Old BlueZ with kernel 7.0**: Fedora 44 briefly broke BLE advertising for
  every app (`bluetoothctl advertise on` failed) on kernel 7.0.x with bluez
  before 5.87 (Fedora bug 2489100). It was fixed in bluez 5.86-5.fc44 /
  5.87-2.fc43; current Fedora updates ship bluez 5.88. If advertising fails,
  run `sudo dnf upgrade bluez` (or use the scan-only fallback with an updated
  peer on the other side).
- **Other Bluetooth devices** (keyboards, mice, headphones) are untouched.
  Nullwave does not change adapter settings, power state, or device bonds.
- **If `--check` says BlueZ refused access** while `bluetoothd` is running, your
  system has an old or custom D-Bus policy. The traditional fix is optional and
  changes your user's groups: `sudo usermod -aG bluetooth $USER`, then log out
  and back in. Current Fedora does not need this.

## Using it
Start **Nullwave** from the app menu, or run this on both devices:

```sh
nullwave
```

If you built it by hand (see [Development](#development)), run
`./target/release/nullwave` instead.

Start Nullwave on both devices. Each window starts in `IDLE`: Nullwave
advertises slowly so the other device can find it, and it does not scan.

1. On one device, click `[ DEVICES ]`. Nullwave scans for up to 8 seconds and
   lists every Nullwave device it hears, with its name, short id and signal
   strength. Click `[ SCAN ]` to scan again.
2. Click a device in the list. The status line shows `WAITING` and the other
   device shows a `CHAT REQUEST` panel with your name and a 6-digit check
   code.
3. On the other device, compare the code with the other screen and click
   `[ ACCEPT ]` (or `[ DECLINE ]`). The request panel has no close button and
   `Esc` does nothing there: the user must choose. If nobody answers, the
   request ends after 60 seconds.
4. When both sides accept, the status line changes to `READY`, the chat name
   shows `<NAME> · ENCRYPTED`, and a `SYS encrypted chat with <name> · check
   code 123 456` row appears. If the codes match on both screens, the chat is
   private end to end.

A small error row appears right away when the radio cannot start (for example
when Bluetooth is off), so the window never stays silent about it.

The window works like a small chat app:

- **Top bar**: the wave logo, `NULLWAVE`, your advertisement name (`nw-...`)
  with the link state (`IDLE`, `SCANNING`, `WAITING`, `REQUEST`, `LINKED`,
  `STARTING` or `RADIO ERROR`), and the `[ DEVICES ]`, `[ SETTINGS ]`,
  `[ INFO ]` and `[ HELP ]` buttons.
- **Status line**: `STATUS` with the state word, and the chat name (`NEW CHAT`
  or the peer's user name with `ENCRYPTED`).
- **Chat log**: your messages under `YOU`, the other device's messages under
  its user name, and system or error notes under `SYS` or `ERROR`. Text has a
  time under it and can be selected with the mouse. Images show as a picture
  with a caption line like `[IMAGE 112×83 PX · 3.1 KB] · 09:41`. While the log
  is empty, a hint line tells you what to do next.
- **Message row**: type after `>` and press `Enter` or click `SEND` to send.
  `[ IMG ]` opens a file picker for a PNG or JPEG picture. `[ CLEAR ]` asks
  before it clears this chat on this device.
- **Panels**: `[ DEVICES ]`, `[ SETTINGS ]`, a chat request, `[ INFO ]`,
  `[ HELP ]` and the clear-chat question open in a centered panel over a
  dimmed window. Close a
  normal panel with `Esc`, its `[ X ]` button, or a click outside the panel.
  Scroll a long panel with the mouse wheel.

| Input | Action |
| --- | --- |
| `[ DEVICES ]` | scan for nearby devices (up to 8 seconds) and show the list |
| click a device in the list | send a chat request to that device |
| `[ ACCEPT ]` / `[ DECLINE ]` | answer a chat request on this device |
| `[ SETTINGS ]` | app version, source and the `[ UPDATE ]` button |
| `[ UPDATE ]` | check GitHub for a newer build; install it after the hash check |
| type + `Enter` | send the message |
| `SEND` button | send the message |
| `[ IMG ]` | choose a PNG or JPEG picture to send |
| drag a PNG or JPEG onto the window | send that picture |
| `[ CLEAR ]` | ask before clearing the chat on this device; pick `[ CANCEL ]` or `[ CLEAR ]` |
| `[ INFO ]` | device name, node id, advertisement, link, security code, radio state, message and image counts, version |
| `[ HELP ]` | list controls and buttons |
| `Esc` | close a panel, or clear the message box |
| `Ctrl+Q` | close Nullwave |
| mouse wheel | scroll the chat, or the open panel |

If you press `Enter` or `SEND` while no chat is open, an `ERROR` row appears
and the message stays in the message box. Type more text and it is added to
the end; press `Enter` again once a chat is open.

The same goes for images: when no chat is open, `[ IMG ]` or a dropped file
shows an `ERROR` row and the file is not read or sent. The image picker only
accepts PNG and JPEG files, and the source file stays on the sending device.

Chats are kept in memory only and disappear when Nullwave closes. There is no
saved history on either device. The chat keys are also only in memory, so a new
chat always starts with new keys and a new check code.

To stop a chat, close Nullwave on either device (or wait for the other side to
disappear). Both sides return to `IDLE`, drop the link and go back to slow
advertising.

## Updates
Open `[ SETTINGS ]` in the top bar and click `[ UPDATE ]`. Nullwave then:

1. downloads `install.sh` from the `main` branch of
   `github.com/Nerumancer/Nullwave` with `curl` (https only);
2. reads `BINARY_NAME` and `BINARY_SHA256` from it;
3. compares that version with the running version. If GitHub has no newer
   build, the panel says `you already have the newest version (<version>).`;
4. otherwise downloads that binary from the `dist/` folder on the same branch;
5. checks the download against the SHA-256 from `install.sh`. A mismatch stops
   the update and nothing is changed;
6. writes the new file next to the running program and renames it into place
   (the old file is replaced in one step, mode 0755).

The panel then says `updated from <old> to <new>. close Nullwave and open it
again to use the new version.` The running window keeps the old build until
you close it. If a download or check fails, the panel shows the reason and
the installed program stays as it was.

The in-app update works on **Linux x86_64 only** (there is no prebuilt macOS
app yet). It needs `curl`, which Fedora Workstation already has, and access to
`raw.githubusercontent.com`. It does not run `sudo`, `dnf` or any installer
script. The install folder must be writable by your user: for the normal
install (`~/.local/bin/nullwave`) it is. If not, the panel says so and you can
run the one-line install command instead.

## How the link works
- **GATT service** `b1e5e4d2-7c3a-4f6b-9d21-5a8c3e0f4b10`
  - RX characteristic (`...b11`, write): connecting side -> accepting side.
  - TX characteristic (`...b12`, notify): accepting side -> connecting side.
- **Advertisement name** `nw-<8 hex digits>-<short name>`: the prefix
  identifies Nullwave, the digits are a per-run short id and the name is the
  user name cut to 10 plain ASCII characters. The advertisement goes out about
  once a second.
- **Scan.** `[ DEVICES ]` scans for up to 8 seconds with a filter on the
  Nullwave service UUID. Nullwave does not scan at any other time.
- **Request and accept.** The user picks a device; Nullwave opens a BLE
  connection to it and sends a `Request` with its user name, its ATT payload
  size and a fresh X25519 public key. The other device shows the request with a
  6-digit check code and waits up to 60 seconds. `Accept` carries its user name
  and its own public key; `Decline` carries only its user name.
- **Keys.** Both sides compute the same shared secret (X25519) and derive two
  direction keys with HKDF-SHA256 over a hash of both public keys. The 6-digit
  code is made from both public keys and both user names. Each direction has
  its own key and a counter nonce that goes up by one per message.
- **Encryption.** Every text and image is sealed with ChaCha20-Poly1305
  (16-byte tag) before it is split into BLE packets. The radio only carries
  ciphertext after the handshake. A changed, cut, replayed or misdirected
  message fails the check and ends the chat.
- **Framing.** Every characteristic value is one packet:
  `kind (u8) | msg_id (u8) | index (u16 LE) | total (u16 LE) | data`.
  Messages are split into packets that fit the negotiated ATT payload and are
  joined again by the receiver. A message is capped at 32 KB (about 32 KB of
  plaintext minus the 16-byte tag).
- **Keepalive.** The connecting side writes a tiny unencrypted ping every 10
  seconds when it is idle. The other side drops a silent link after 25 seconds.
- **No automatic reconnect.** When a chat ends, both sides go back to `IDLE`
  and slow advertising. A new chat needs a new pick and a new accept.
- **Scan-only fallback.** If this device cannot advertise (or cannot publish
  its GATT service), it can still open `[ DEVICES ]` and pick a peer; the
  status message says why advertising is off.

## Images
Choose a PNG or JPEG with `[ IMG ]` or drop the file onto the window. Only the
compressed copy is sent. The picture is shrunk to at most 112 px on its long
edge and encoded as JPEG (quality 45, then smaller if it is still over 10 KB).
A received picture is decoded and shown inline in the chat log as a small
picture: about 96 px wide for a 112 px image, at least 96 px wide for smaller
pictures, and never more than 240 px wide or high. The source file stays on
the sending device.

## Platform notes
- **Fedora / Linux**: BlueZ with `bluetoothd` running, a working system
  D-Bus, and the GTK 4.12 or newer runtime. The prebuilt binary is for x86_64
  Linux (Fedora 40 or newer; glibc 2.39); other CPU types can use the
  `--from-source` install command above or build by hand (see
  [Development](#development)). It uses the standard GTK 4 libraries from
  your distribution (`gtk4` on Fedora); the radio code is Rust only.
- **macOS (port in progress)**: built by GitHub Actions for Apple Silicon and
  Intel, or by `./macos-app.sh` on a Mac; not started by hand on a Mac yet. The
  Apple Silicon build needs GTK 4 from Homebrew; the Intel build bundles GTK 4
  and needs macOS 12 (Monterey) or newer. Both use Apple CoreBluetooth instead
  of BlueZ and an `.app` bundle with `NSBluetoothAlwaysUsageDescription`. See
  [macOS port (in progress)](#macos-port-in-progress).
- **Windows**: built by GitHub Actions for x86_64 (`x86_64-pc-windows-gnu`,
  MSYS2 UCRT64) and arm64 (`aarch64-pc-windows-gnullvm`, MSYS2 CLANGARM64);
  there is no 32-bit x86 build because MSYS2 has no GTK 4 for it; not run on a
  Windows
  machine yet. It uses the Windows Bluetooth LE API (WinRT) and ships its
  GTK 4 runtime in the zip. It opens with a console window. The in-app update
  is Linux-only.

## Limits
- **Not yet tested on real Bluetooth radios.** The cloud machine used for this
  build has no Bluetooth adapter and no BlueZ. The window, protocol, crypto,
  image pipeline, `--check` and unit tests run there; the device list, the
  request/accept step, the encrypted link and the quiet-radio timing still
  need a test on two Fedora machines.
- **Window testing.** The desktop window was checked in a virtual display
  (GTK 4.14) with scripted mouse and keyboard input. It has not been tried by
  hand on a physical GNOME desktop or on Niri + DMS yet. The prebuilt binary
  needs GTK 4.12 or newer at runtime.
- **macOS and Windows builds are new and untested.** The workflow in
  `.github/workflows/build.yml` builds `Nullwave.app` for Apple Silicon and
  Intel on Mac runners and `nullwave.exe` for x86_64, x86 and arm64 on Windows runners, but none of these builds has been started on a real Mac or
  Windows machine yet. The Apple Silicon app needs Homebrew GTK 4; the Intel
  app bundles GTK 4 and needs macOS 12 (Monterey) or newer. On Windows, check the zip
  layout (DLLs, loaders, schemas) and the Bluetooth flow first. The in-app
  update works on Linux x86_64 only. See
  [Downloads and releases](#downloads-and-releases) and
  [macOS port (in progress)](#macos-port-in-progress).
- **In-app update is Linux x86_64 only and needs GitHub.** `[ UPDATE ]` checks
  the hash from `install.sh`, so the download must match the file the
  repository points to at that moment. If GitHub is unreachable, if `curl` is
  missing or if the program file is not writable, the panel shows the reason
  and nothing changes. On macOS the button explains that the in-app update is
  Linux-only.
- BLE is for small, chat-sized data. A few KB image is fine; large files are
  not. Link speed depends on the two adapters (typically tens of KB/s).
- **Encryption is new and untested on real radios.** The crypto module has
  unit tests (key agreement, check code, tamper and replay checks), but
  two-device tests over real Bluetooth are still open. There is no account or
  long-term identity: trust comes from comparing the 6-digit code on both
  screens once per chat. If you skip that check, an active attacker in radio
  range could sit in the middle. Text and image contents are encrypted; who
  talks to whom, when, and how much data is sent are not hidden. Bluetooth
  pairing or bonding at the operating system level is unchanged.

## Project layout
```
LICENSE                           full GPL-3.0 license text
install.sh                        installer: prebuilt binary (1.4 MB) or --from-source; desktop entry; PATH; check; --uninstall
macos-app.sh                      macOS build script: builds dist/Nullwave.app (binary, Info.plist, wave icon; bundles GTK 4 on Intel)
macos-gtk4-intel.sh               installs GTK 4 for Intel builds into /usr/local/nw-gtk (creates the folder with sudo)
macos-gtk4-intel.py               pours pinned Homebrew Intel GTK 4 bottles into /usr/local/nw-gtk
macos-bundle-gtk.py               copies GTK 4 libraries and data into dist/Nullwave.app for the Intel build
windows-app.sh                    Windows packaging script (MSYS2 UCRT64, MINGW32 or CLANGARM64): makes dist/nullwave-windows-<arch>
linux-package.sh                  Linux packaging script: makes .deb, .rpm and .AppImage from a built binary
flatpak/build-flatpak.sh          Flatpak bundle builder (stages the binary, icons and manifest)
flatpak/io.github.nerumancer.Nullwave.yaml  Flatpak manifest (org.gnome.Platform//49)
packaging/io.github.nerumancer.Nullwave.desktop     desktop entry used by the Linux packages
packaging/io.github.nerumancer.Nullwave.metainfo.xml  AppStream metainfo for deb, rpm, AppImage and Flatpak
.github/workflows/build.yml       GitHub Actions: builds Linux (tar, deb, rpm, AppImage, Flatpak), macOS (arm64, x86_64) and Windows (x86_64, arm64); makes a Release on v* tags
macos/Info.plist.in               macOS bundle Info.plist template: bundle id, version, Bluetooth usage text
dist/nullwave-0.1.1-linux-x86_64  prebuilt x86_64 Linux binary (about 1.4 MB)
assets/logo.svg                   wave logo mark (source)
assets/icon.svg                   app icon: wave logo on a dark tile
assets/icon-{48,64,128,256,512,1024}.png  app icon sizes (Linux uses 48-256; macOS icon uses 1024)
assets/logo-mark.png              small wave logo for the window top bar
assets/style.css                  dark terminal-style window theme
src/main.rs                       entry point and command-line flags
src/gui.rs                        GTK 4 window: top bar, chat log, message box, device, settings and request panels, file picker, drag and drop
src/app.rs                        chat state, device list, request state and formatting (no widgets; unit tested)
src/desktop.rs                    Linux app-menu entry and icon install/uninstall; a Linux-only note on other systems
src/ble.rs                        Bluetooth LE: slow advertising, on-demand scan, request/accept, encrypted chat, GATT server/client (BlueZ on Linux, CoreBluetooth on macOS, WinRT on Windows)
src/crypto.rs                     X25519 key exchange, HKDF keys, ChaCha20-Poly1305 sealing, 6-digit check code
src/proto.rs                      packet format, request/accept/decline, fragmentation, reassembly, UUIDs
src/image.rs                      shrink + JPEG encode, decode to pixels for the window
src/identity.rs                   device user name, node id, short advertisement name
src/link.rs                       events and commands between the window and the radio worker
src/update.rs                     in-app update: read install.sh from GitHub, download, check SHA-256, replace the binary
src/doctor.rs                     read-only `--check`: full Linux/BlueZ check; basic platform check on macOS and Windows
```

## Development
Inside a clone of the repository, you can run the installer locally:
`./install.sh` for the prebuilt binary, `./install.sh --from-source` to build
from source, or `./install.sh --uninstall` to remove Nullwave. These commands
are only for working on the project; the normal install is the one-line curl
command above.

### Build by hand
To build by hand on Fedora or another Linux with GTK 4.12 or newer:

```sh
# 1. Rust. The radio crate needs rustc 1.94 or newer.
#    If `rustc --version` is missing or too old, install rustup:
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"

# 2. A linker, pkg-config and the GTK 4 development files, if missing:
sudo dnf install gcc pkgconf-pkg-config gtk4-devel
#    On Debian or Ubuntu: sudo apt install build-essential pkg-config libgtk-4-dev

# 3. Get the source and build
git clone https://github.com/Nerumancer/Nullwave.git
cd Nullwave
cargo build --release --locked

# 4. Check your machine (read-only, changes nothing, opens no window)
./target/release/nullwave --check

# 5. Start the app on both devices (from the desktop session)
./target/release/nullwave
```

To install the built binary, copy it to your PATH:
`install -m 0755 target/release/nullwave ~/.local/bin/nullwave`, then run
`nullwave --install-desktop` once to add the menu entry and icon.

### Tests and release builds
```sh
cargo test                # protocol, crypto, image compression, identity, doctor, chat model, update, desktop files
cargo build --release --locked

# Refresh the prebuilt binary used by install.sh. Build it against glibc 2.39
# (for example in an Ubuntu 24.04 container) with GTK 4.12+ development files
# to keep the Fedora 40+ baseline. The binary links against the system GTK 4
# at run time, so it needs GTK 4.12 or newer on the target machine.
cp target/release/nullwave dist/nullwave-0.1.1-linux-x86_64
sha256sum dist/nullwave-0.1.1-linux-x86_64  # put this hash in install.sh BINARY_SHA256

# Check that the hash in install.sh matches the binary:
grep -q "^BINARY_SHA256=\"$(sha256sum dist/nullwave-0.1.1-linux-x86_64 | cut -d' ' -f1)\"$" install.sh

# Make the Linux packages (.deb, .rpm, .AppImage) into dist/:
./linux-package.sh target/release/nullwave
# Needs dpkg-deb, rpmbuild (apt install rpm) and curl (for appimagetool).

# Make the Flatpak bundle into dist/ (needs flatpak and flatpak-builder, plus
# org.gnome.Platform//49 and org.gnome.Sdk//49 from flathub):
./flatpak/build-flatpak.sh target/release/nullwave

# On a version bump, rename the file to dist/nullwave-<version>-linux-x86_64
# and update BINARY_NAME (and BINARY_SHA256) in install.sh.
```

## License
Nullwave is licensed under the GNU General Public License version 3 only
(GPL-3.0-only). See [LICENSE](LICENSE) for the full license text.
