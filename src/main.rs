//! Nullwave — a tiny standalone desktop messenger.
//! It links two devices directly over Bluetooth Low Energy.

mod app;
mod ble;
mod crypto;
mod desktop;
mod doctor;
mod gui;
mod identity;
mod image;
mod link;
mod proto;
mod update;

use std::io::Write;

const HELP: &str = "\
nullwave — a tiny standalone desktop messenger over Bluetooth Low Energy

USAGE:
  nullwave                    open the Nullwave window
  nullwave --check            read-only check of Bluetooth, GTK and the desktop session
                              (full check on Linux; basic platform check on macOS and Windows)
  nullwave --install-desktop  add the app icon and menu entry for this user (Linux)
  nullwave --uninstall-desktop remove the app icon and menu entry (Linux)
  nullwave --help             show this help
  nullwave --version          print the version

Run it on both devices. Open DEVICES on one device, pick the other device, then
accept the request on that device. Each chat is encrypted and shows a 6-digit
code that must match on both screens. Open SETTINGS in the window to update
Nullwave from GitHub. No browser, no web view, no account, no server, no root.
Primary target: Fedora Linux (GNOME, or Niri with DMS); needs GTK 4.12 or newer.
macOS: ./macos-app.sh builds Nullwave.app on a Mac (GTK 4 from Homebrew, Apple
CoreBluetooth); GitHub Actions also builds it. See README.
Windows: GitHub Actions builds a zip with nullwave.exe and the GTK 4 runtime
(WinRT Bluetooth LE). See README.";

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(first) = args.next() else {
        std::process::exit(gui::run());
    };
    if args.next().is_some() {
        eprintln!("nullwave: too many arguments\n");
        eprintln!("{HELP}");
        std::process::exit(2);
    }
    match first.as_str() {
        "--help" | "-h" => print_stdout(&format!("{HELP}\n")),
        "--version" | "-V" => print_stdout(concat!("nullwave ", env!("CARGO_PKG_VERSION"), "\n")),
        "--check" | "doctor" => std::process::exit(doctor::run()),
        "--install-desktop" => std::process::exit(desktop::install_cli()),
        "--uninstall-desktop" => std::process::exit(desktop::uninstall_cli()),
        other => {
            eprintln!("nullwave: unknown option `{other}`\n");
            eprintln!("{HELP}");
            std::process::exit(2);
        }
    }
}

/// Print to stdout and ignore a closed pipe, so `nullwave --help | head` is clean.
fn print_stdout(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
}
