//! GTK4 desktop window for Nullwave.
//!
//! The window looks like a small chat app in a dark terminal style: a top
//! bar with the device picker, a status line, the chat log, a message box with
//! a SEND button, action chips, and overlay panels for DEVICES, SETTINGS, a
//! chat request, INFO, HELP and CLEAR.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use gtk4 as gtk;
use tokio::sync::mpsc;

use crate::app::{App, Body, ChatItem, MAX_MESSAGE_CHARS, SendResult, Tone, help_content};
use crate::ble;
use crate::desktop::APP_ID;
use crate::identity::Identity;
use crate::image;
use crate::link::{LinkEvent, Outgoing};
use crate::update::{self, Outcome as UpdateOutcome};

const STYLE: &str = include_str!("../assets/style.css");
const LOGO_PNG: &[u8] = include_bytes!("../assets/logo-mark.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelKind {
    Info,
    Help,
    Clear,
    Devices,
    Settings,
    Request,
}

/// State of the in-app update shown in the SETTINGS panel.
#[derive(Clone)]
enum UpdateStatus {
    Idle,
    Busy,
    Message { text: String, tone: Tone },
}

struct ViewState {
    chat_epoch: u64,
    shown_items: usize,
    rows: Vec<gtk::Widget>,
    /// The open panel, when there is one.
    panel_root: Option<gtk::Box>,
    panel_kind: Option<PanelKind>,
    /// Device list state the open DEVICES panel was built from.
    devices_epoch: u64,
    /// Update status shown in the SETTINGS panel.
    update: UpdateStatus,
    /// Receiver for the outcome of a running update try.
    update_rx: Option<mpsc::UnboundedReceiver<UpdateOutcome>>,
    /// Bumped whenever the update status changes.
    update_epoch: u64,
    /// Update status the open SETTINGS panel was built from.
    settings_epoch: u64,
}

#[derive(Clone)]
struct Widgets {
    window: gtk::ApplicationWindow,
    overlay: gtk::Overlay,
    root: gtk::Box,
    scrim: gtk::Box,
    host_label: gtk::Label,
    status_word: gtk::Label,
    chat_name: gtk::Label,
    chat_scroll: gtk::ScrolledWindow,
    chat_box: gtk::Box,
    hint: gtk::Label,
    entry: gtk::Entry,
}

/// Point GTK, GSettings and fontconfig at the copies inside Nullwave.app when
/// the app was built with its GTK 4 libraries bundled (the Intel build).
#[cfg(target_os = "macos")]
fn setup_bundle_environment() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(contents) = exe.parent().and_then(|path| path.parent()) else {
        return;
    };
    let resources = contents.join("Resources");
    let schemas = resources.join("share/glib-2.0/schemas");
    if schemas.join("gschemas.compiled").is_file() {
        // SAFETY: this runs at the start of gui::run, before GTK starts any
        // threads, and it only sets variables that are not already set.
        unsafe {
            if std::env::var_os("GSETTINGS_SCHEMA_DIR").is_none() {
                std::env::set_var("GSETTINGS_SCHEMA_DIR", &schemas);
            }
            if std::env::var_os("XDG_DATA_DIRS").is_none() {
                std::env::set_var("XDG_DATA_DIRS", resources.join("share"));
            }
        }
    }
    let fonts_conf = resources.join("etc/fonts/fonts.conf");
    if fonts_conf.is_file() {
        // SAFETY: same as above.
        unsafe {
            if std::env::var_os("FONTCONFIG_FILE").is_none() {
                std::env::set_var("FONTCONFIG_FILE", &fonts_conf);
            }
            if std::env::var_os("FONTCONFIG_PATH").is_none() {
                if let Some(fonts_dir) = fonts_conf.parent() {
                    std::env::set_var("FONTCONFIG_PATH", fonts_dir);
                }
            }
        }
    }
}

/// Open the Nullwave window. Returns the process exit code.
pub fn run() -> i32 {
    #[cfg(target_os = "macos")]
    setup_bundle_environment();
    if let Err(error) = gtk::init() {
        eprintln!("nullwave: cannot open a desktop window: {error}");
        eprintln!(
            "Start nullwave from a desktop session; `nullwave --check` checks the setup without a window."
        );
        return 1;
    }
    glib::set_application_name("Nullwave");
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(true);
    }
    install_style();
    gtk::Window::set_default_icon_name(APP_ID);

    let application = gtk::Application::builder().application_id(APP_ID).build();

    let window_slot: Rc<RefCell<Option<gtk::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    let slot = window_slot.clone();
    application.connect_activate(move |application| {
        if let Some(window) = slot.borrow().as_ref() {
            window.present();
            return;
        }
        let window = build_window(application);
        *slot.borrow_mut() = Some(window.clone());
        window.present();
    });

    let quit = gio::SimpleAction::new("quit", None);
    let slot_quit = window_slot.clone();
    quit.connect_activate(move |_, _| {
        if let Some(window) = slot_quit.borrow().as_ref() {
            window.close();
        }
    });
    application.add_action(&quit);
    application.set_accels_for_action("app.quit", &["<Control>q"]);

    application.run();
    0
}

fn install_style() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(STYLE);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn build_window(application: &gtk::Application) -> gtk::ApplicationWindow {
    let identity = Identity::from_device();
    let (out_tx, out_rx) = mpsc::unbounded_channel::<Outgoing>();
    let (events_tx, events_rx) = mpsc::unbounded_channel::<LinkEvent>();
    ble::spawn(identity.clone(), out_rx, events_tx);
    let model = Rc::new(RefCell::new(App::new(identity, out_tx, events_rx)));
    let view = Rc::new(RefCell::new(ViewState {
        chat_epoch: 0,
        shown_items: 0,
        rows: Vec::new(),
        panel_root: None,
        panel_kind: None,
        devices_epoch: 0,
        update: UpdateStatus::Idle,
        update_rx: None,
        update_epoch: 0,
        settings_epoch: 0,
    }));

    let window = gtk::ApplicationWindow::new(application);
    window.set_title(Some("Nullwave"));
    window.set_default_size(920, 700);
    window.set_size_request(680, 560);

    let overlay = gtk::Overlay::new();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("root");
    overlay.set_child(Some(&root));

    // ---- Top bar ----------------------------------------------------------
    let topbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    topbar.add_css_class("topbar");
    if let Some(texture) = texture_from_png(LOGO_PNG) {
        let logo = gtk::Picture::for_paintable(&texture);
        logo.add_css_class("logo");
        logo.set_content_fit(gtk::ContentFit::Contain);
        logo.set_size_request(64, 24);
        logo.set_halign(gtk::Align::Center);
        logo.set_valign(gtk::Align::Center);
        logo.set_tooltip_text(Some("Nullwave"));
        topbar.append(&logo);
    }
    let brand = gtk::Label::new(Some("NULLWAVE"));
    brand.add_css_class("brand");
    brand.set_valign(gtk::Align::Center);
    topbar.append(&brand);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    topbar.append(&spacer);
    let host_label = gtk::Label::new(Some(""));
    host_label.add_css_class("host");
    host_label.add_css_class("warn");
    host_label.set_valign(gtk::Align::Center);
    host_label.set_ellipsize(pango::EllipsizeMode::End);
    topbar.append(&host_label);
    let devices_button = chip_button("[ DEVICES ]");
    devices_button.set_tooltip_text(Some("Find a nearby device and pick one to chat with"));
    topbar.append(&devices_button);
    let settings_button = chip_button("[ SETTINGS ]");
    settings_button.set_tooltip_text(Some("App version and update from GitHub"));
    topbar.append(&settings_button);
    let info_button = chip_button("[ INFO ]");
    info_button.set_tooltip_text(Some("Device, link and security details"));
    topbar.append(&info_button);
    let help_button = chip_button("[ HELP ]");
    help_button.set_tooltip_text(Some("Controls and buttons"));
    topbar.append(&help_button);
    root.append(&topbar);

    // ---- Status line ------------------------------------------------------
    let statusline = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    statusline.add_css_class("statusline");
    let status_label = gtk::Label::new(Some("STATUS"));
    status_label.add_css_class("status-label");
    statusline.append(&status_label);
    let status_word = gtk::Label::new(Some("IDLE"));
    status_word.add_css_class("status-word");
    status_word.add_css_class("warn");
    statusline.append(&status_word);
    let status_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    status_spacer.set_hexpand(true);
    statusline.append(&status_spacer);
    let chat_name = gtk::Label::new(Some("NEW CHAT"));
    chat_name.add_css_class("chat-name");
    statusline.append(&chat_name);
    root.append(&statusline);

    // ---- Chat log ---------------------------------------------------------
    let chat_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    chat_box.add_css_class("chat");
    let hint = gtk::Label::new(Some(""));
    hint.add_css_class("hint");
    hint.set_xalign(0.0);
    hint.set_hexpand(true);
    hint.set_wrap(true);
    hint.set_wrap_mode(pango::WrapMode::WordChar);
    chat_box.append(&hint);
    let chat_scroll = gtk::ScrolledWindow::new();
    chat_scroll.add_css_class("chat-scroll");
    chat_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    chat_scroll.set_vexpand(true);
    chat_scroll.set_hexpand(true);
    chat_scroll.set_child(Some(&chat_box));
    root.append(&chat_scroll);

    // ---- Composer ---------------------------------------------------------
    let entry_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    entry_box.add_css_class("entry-box");
    let prompt = gtk::Label::new(Some(">"));
    prompt.add_css_class("prompt");
    entry_box.append(&prompt);
    let entry = gtk::Entry::new();
    entry.add_css_class("entry");
    entry.set_hexpand(true);
    entry.set_placeholder_text(Some("type a message, press enter"));
    entry.set_max_length(MAX_MESSAGE_CHARS as i32);
    entry_box.append(&entry);
    let send_button = gtk::Button::with_label("SEND");
    send_button.add_css_class("send");
    send_button.set_valign(gtk::Align::Center);
    entry_box.append(&send_button);
    root.append(&entry_box);

    // ---- Action chips -----------------------------------------------------
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.add_css_class("actions");
    let img_button = chip_button("[ IMG ]");
    img_button.set_tooltip_text(Some("Send a PNG or JPEG picture"));
    actions.append(&img_button);
    let clear_button = chip_button("[ CLEAR ]");
    clear_button.set_tooltip_text(Some("Clear this chat on this device"));
    actions.append(&clear_button);
    root.append(&actions);

    // ---- Footer note ------------------------------------------------------
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    footer.add_css_class("note");
    let note_left = gtk::Label::new(Some("no server . no account . chats are not saved"));
    note_left.set_xalign(0.0);
    note_left.set_hexpand(true);
    note_left.set_ellipsize(pango::EllipsizeMode::End);
    footer.append(&note_left);
    root.append(&footer);

    // ---- Overlay scrim ----------------------------------------------------
    // Dims the window behind an open panel. It takes no input itself; the
    // window-level click handler below closes the panel for clicks outside it.
    let scrim = gtk::Box::new(gtk::Orientation::Vertical, 0);
    scrim.add_css_class("overlay");
    scrim.set_can_target(false);
    scrim.set_hexpand(true);
    scrim.set_vexpand(true);
    scrim.set_halign(gtk::Align::Fill);
    scrim.set_valign(gtk::Align::Fill);
    scrim.set_visible(false);
    overlay.add_overlay(&scrim);
    window.set_child(Some(&overlay));

    let widgets = Widgets {
        window: window.clone(),
        overlay,
        root: root.clone(),
        scrim,
        host_label,
        status_word,
        chat_name,
        chat_scroll,
        chat_box,
        hint,
        entry,
    };

    // ---- Signals ----------------------------------------------------------
    {
        // A press outside the open panel closes it. A chat request is not a
        // normal panel: it stays until the user picks ACCEPT or DECLINE.
        let (win, w2, m2, v2) = (window.clone(), widgets.clone(), model.clone(), view.clone());
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        click.connect_pressed(move |_, _, x, y| {
            let (panel, kind) = {
                let v = v2.borrow();
                (v.panel_root.clone(), v.panel_kind)
            };
            if kind == Some(PanelKind::Request) {
                return;
            }
            let Some(panel) = panel else { return };
            let Some(bounds) = panel.compute_bounds(&win) else {
                return;
            };
            let (bx, by) = (bounds.x() as f64, bounds.y() as f64);
            let inside = x >= bx
                && x < bx + bounds.width() as f64
                && y >= by
                && y < by + bounds.height() as f64;
            if !inside {
                close_panel_deferred(&m2, &w2, &v2);
            }
        });
        window.add_controller(click);
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        send_button.connect_clicked(move |_| do_send(&m, &w, &v));
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        widgets.entry.connect_activate(move |_| do_send(&m, &w, &v));
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        devices_button.connect_clicked(move |_| {
            let is_open = v.borrow().panel_kind == Some(PanelKind::Devices);
            if is_open {
                close_panel(&m, &w, &v);
                return;
            }
            let scanning = {
                let mut model = m.borrow_mut();
                if model.is_connected() {
                    false
                } else {
                    model.start_scan();
                    true
                }
            };
            open_panel(PanelKind::Devices, &m, &w, &v);
            if scanning {
                sync(&m, &w, &v);
            }
        });
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        settings_button.connect_clicked(move |_| open_panel(PanelKind::Settings, &m, &w, &v));
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        info_button.connect_clicked(move |_| open_panel(PanelKind::Info, &m, &w, &v));
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        help_button.connect_clicked(move |_| open_panel(PanelKind::Help, &m, &w, &v));
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        clear_button.connect_clicked(move |_| open_panel(PanelKind::Clear, &m, &w, &v));
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        img_button.connect_clicked(move |_| {
            let allowed = m.borrow_mut().can_pick_image();
            sync(&m, &w, &v);
            if allowed {
                pick_image(&m, &w, &v);
            } else {
                w.entry.grab_focus();
            }
        });
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        let key = gtk::EventControllerKey::new();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                let open_kind = v.borrow().panel_kind;
                match open_kind {
                    // A chat request waits for ACCEPT or DECLINE.
                    Some(PanelKind::Request) => {}
                    Some(_) => close_panel(&m, &w, &v),
                    None => {
                        w.entry.set_text("");
                        w.entry.grab_focus();
                    }
                }
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        widgets.window.add_controller(key);
    }
    {
        let m = model.clone();
        widgets.window.connect_close_request(move |_| {
            m.borrow_mut().shutdown();
            glib::Propagation::Proceed
        });
    }
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        let drop = gtk::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
        drop.connect_drop(move |_, value, _, _| {
            let Ok(file) = value.get::<gio::File>() else {
                return false;
            };
            let Some(path) = file.path() else {
                return false;
            };
            let allowed = m.borrow_mut().can_pick_image();
            if allowed {
                let _ = m.borrow_mut().send_image_path(&path);
            }
            sync(&m, &w, &v);
            w.entry.grab_focus();
            true
        });
        widgets.window.add_controller(drop);
    }

    // Radio events and update results arrive on tokio channels; poll them
    // from the GTK main loop.
    {
        let (m, w, v) = (model.clone(), widgets.clone(), view.clone());
        glib::timeout_add_local(Duration::from_millis(50), move || {
            let mut changed = m.borrow_mut().handle_events();
            {
                let mut state = v.borrow_mut();
                let outcome = match state.update_rx.as_mut().map(|rx| rx.try_recv()) {
                    Some(Ok(outcome)) => Some(outcome),
                    Some(Err(mpsc::error::TryRecvError::Disconnected)) => {
                        Some(UpdateOutcome::Failed(
                            "the update stopped before it finished. nothing was changed.".into(),
                        ))
                    }
                    _ => None,
                };
                if let Some(outcome) = outcome {
                    state.update_rx = None;
                    state.update = update_status(&outcome);
                    state.update_epoch = state.update_epoch.wrapping_add(1);
                    changed = true;
                }
            }
            if changed {
                sync(&m, &w, &v);
            }
            glib::ControlFlow::Continue
        });
    }

    sync(&model, &widgets, &view);
    let focus_entry = widgets.entry.clone();
    glib::timeout_add_local_once(Duration::from_millis(60), move || {
        focus_entry.grab_focus();
    });
    window
}

fn chip_button(label: &str) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.add_css_class("chip");
    button.set_valign(gtk::Align::Center);
    button
}

fn do_send(model: &Rc<RefCell<App>>, w: &Widgets, view: &Rc<RefCell<ViewState>>) {
    let text = w.entry.text().to_string();
    let result = model.borrow_mut().submit(&text);
    if matches!(result, SendResult::Sent | SendResult::Empty) {
        w.entry.set_text("");
    } else {
        // Keep the draft in the box, with the cursor at the end and nothing
        // selected, so the next Enter sends the same text again. GtkEntry
        // selects all text after an activate signal, so clear that selection
        // on the next idle turn.
        let entry = w.entry.clone();
        glib::idle_add_local_once(move || {
            entry.select_region(0, 0);
            entry.set_position(-1);
        });
    }
    sync(model, w, view);
    w.entry.grab_focus();
}

fn set_tone(label: &gtk::Label, tone: Tone) {
    for class in ["ok", "warn", "bad"] {
        label.remove_css_class(class);
    }
    label.add_css_class(tone.css_class());
}

fn near_bottom(scroll: &gtk::ScrolledWindow) -> bool {
    let adj = scroll.vadjustment();
    let upper = adj.upper();
    let page = adj.page_size();
    adj.value() + page >= upper - 32.0
}

fn scroll_to_bottom(scroll: &gtk::ScrolledWindow) {
    let scroll = scroll.clone();
    glib::timeout_add_local_once(Duration::from_millis(25), move || {
        let adj = scroll.vadjustment();
        adj.set_value((adj.upper() - adj.page_size()).max(0.0));
    });
}

/// Copy the model state into the widgets and append any new chat rows.
fn sync(model: &Rc<RefCell<App>>, w: &Widgets, view: &Rc<RefCell<ViewState>>) {
    let (
        link_label,
        link_tone,
        status_text,
        status_tone,
        chat_name,
        hint_text,
        epoch,
        total,
        pending,
        devices_epoch,
    ) = {
        let m = model.borrow();
        let (link_word, link_tone) = m.link_word();
        let (status_word, status_tone) = m.status_word();
        (
            format!("{} :: {link_word}", m.identity().adv_name()),
            link_tone,
            status_word,
            status_tone,
            m.chat_name(),
            m.hint_text(),
            m.chat_epoch(),
            m.items().len(),
            m.pending_request().is_some(),
            m.devices_epoch(),
        )
    };
    w.host_label.set_label(&link_label);
    set_tone(&w.host_label, link_tone);
    w.status_word.set_label(status_text);
    set_tone(&w.status_word, status_tone);
    w.chat_name.set_label(&chat_name);
    w.hint.set_label(&hint_text);

    let (follow, added, open_kind, view_epoch, settings_epoch, update_epoch) = {
        let mut view = view.borrow_mut();
        let cleared = view.chat_epoch != epoch;
        if cleared {
            for row in view.rows.drain(..) {
                w.chat_box.remove(&row);
            }
            view.shown_items = 0;
            view.chat_epoch = epoch;
            w.chat_scroll.vadjustment().set_value(0.0);
        }
        let follow = near_bottom(&w.chat_scroll);
        let mut added = false;
        {
            let m = model.borrow();
            while view.shown_items < total {
                let item: &ChatItem = &m.items()[view.shown_items];
                let row = build_row(item);
                w.chat_box.append(&row);
                view.rows.push(row);
                view.shown_items += 1;
                added = true;
            }
        }
        (
            follow,
            added,
            view.panel_kind,
            view.devices_epoch,
            view.settings_epoch,
            view.update_epoch,
        )
    };
    w.hint.set_visible(total == 0);
    if added && follow {
        scroll_to_bottom(&w.chat_scroll);
    }

    // Panels that follow the model state.
    if pending && open_kind != Some(PanelKind::Request) {
        open_panel(PanelKind::Request, model, w, view);
    } else if !pending && open_kind == Some(PanelKind::Request) {
        close_panel(model, w, view);
    } else if open_kind == Some(PanelKind::Devices) && view_epoch != devices_epoch {
        replace_panel(PanelKind::Devices, model, w, view);
    } else if open_kind == Some(PanelKind::Settings) && settings_epoch != update_epoch {
        replace_panel(PanelKind::Settings, model, w, view);
    }
}

/// Text and color for an update result in the SETTINGS panel.
fn update_status(outcome: &UpdateOutcome) -> UpdateStatus {
    match outcome {
        UpdateOutcome::UpToDate { version } => UpdateStatus::Message {
            text: format!("you already have the newest version ({version})."),
            tone: Tone::Ok,
        },
        UpdateOutcome::Updated { from, to } => UpdateStatus::Message {
            text: format!(
                "updated from {from} to {to}. close Nullwave and open it again to use the new version."
            ),
            tone: Tone::Ok,
        },
        UpdateOutcome::Failed(reason) => UpdateStatus::Message {
            text: reason.clone(),
            tone: Tone::Bad,
        },
    }
}

fn build_row(item: &ChatItem) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.add_css_class("msg");

    let label = gtk::Label::new(Some(&item.label()));
    label.add_css_class("msg-label");
    label.add_css_class(item.kind_class());
    label.set_xalign(1.0);
    label.set_valign(gtk::Align::Start);
    label.set_width_chars(10);
    label.set_max_width_chars(10);
    label.set_ellipsize(pango::EllipsizeMode::End);
    if !item.from.is_empty() {
        label.set_tooltip_text(Some(&item.from));
    }
    row.append(&label);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 3);
    body.set_hexpand(true);
    match &item.body {
        Body::Text(text) => {
            let text_label = gtk::Label::new(Some(text));
            text_label.add_css_class("msg-body");
            text_label.set_xalign(0.0);
            text_label.set_hexpand(true);
            text_label.set_wrap(true);
            text_label.set_wrap_mode(pango::WrapMode::WordChar);
            text_label.set_selectable(true);
            body.append(&text_label);
        }
        Body::Image {
            jpeg,
            width,
            height,
        } => {
            let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
            frame.add_css_class("msg-image-wrap");
            frame.set_halign(gtk::Align::Start);
            if let Some(texture) = texture_from_rgba(jpeg) {
                let picture = gtk::Picture::for_paintable(&texture);
                picture.set_content_fit(gtk::ContentFit::Contain);
                picture.set_can_shrink(true);
                let scale = (96.0_f64 / f64::from((*width).max(1))).max(1.0);
                let disp_w = ((f64::from(*width) * scale).round() as i32).clamp(1, 240);
                let disp_h = ((f64::from(*height) * scale).round() as i32).clamp(1, 240);
                picture.set_size_request(disp_w, disp_h);
                frame.append(&picture);
            } else {
                let broken = gtk::Label::new(Some("[image could not be shown]"));
                broken.add_css_class("msg-body");
                frame.append(&broken);
            }
            body.append(&frame);
        }
    }
    let meta = gtk::Label::new(Some(&item.meta_text()));
    meta.add_css_class("msg-meta");
    meta.set_xalign(0.0);
    body.append(&meta);

    row.append(&body);
    row.upcast()
}

/// Close the panel on the next idle turn, after the clicked button has
/// finished its own handling.
fn close_panel_deferred(model: &Rc<RefCell<App>>, w: &Widgets, view: &Rc<RefCell<ViewState>>) {
    let (m, w, view) = (model.clone(), w.clone(), view.clone());
    glib::idle_add_local_once(move || close_panel(&m, &w, &view));
}

fn close_panel(model: &Rc<RefCell<App>>, w: &Widgets, view: &Rc<RefCell<ViewState>>) {
    let was_kind = {
        let mut v = view.borrow_mut();
        let kind = v.panel_kind.take();
        if let Some(panel) = v.panel_root.take() {
            w.overlay.remove_overlay(&panel);
        }
        kind
    };
    if was_kind == Some(PanelKind::Devices) {
        model.borrow_mut().stop_scan();
    }
    w.scrim.set_visible(false);
    // Give the keyboard back to the chat. The root box is insensitive while a
    // panel is open, so Tab and Enter cannot reach the buttons behind it.
    w.root.set_sensitive(true);
    w.entry.grab_focus();
    // Keep the draft ready to edit: cursor at the end, nothing selected.
    let entry = w.entry.clone();
    glib::idle_add_local_once(move || {
        entry.select_region(0, 0);
        entry.set_position(-1);
    });
}

/// Show a panel. An already open panel is replaced.
fn open_panel(
    kind: PanelKind,
    model: &Rc<RefCell<App>>,
    w: &Widgets,
    view: &Rc<RefCell<ViewState>>,
) {
    let had_panel = view.borrow().panel_root.is_some();
    if had_panel {
        let old = view.borrow_mut().panel_root.take();
        if let Some(old) = old {
            w.overlay.remove_overlay(&old);
        }
    }
    w.scrim.set_visible(true);
    if !had_panel {
        // Make the chat behind the panel insensitive on the next idle turn,
        // after the clicked button has finished its own handling. This keeps
        // Tab and Enter inside the panel while it is open.
        let root = w.root.clone();
        glib::idle_add_local_once(move || root.set_sensitive(false));
    }
    show_panel(kind, model, w, view);
}

/// Redraw the open panel with fresh model data.
fn replace_panel(
    kind: PanelKind,
    model: &Rc<RefCell<App>>,
    w: &Widgets,
    view: &Rc<RefCell<ViewState>>,
) {
    let old = view.borrow_mut().panel_root.take();
    if let Some(old) = old {
        w.overlay.remove_overlay(&old);
    }
    show_panel(kind, model, w, view);
}

fn show_panel(
    kind: PanelKind,
    model: &Rc<RefCell<App>>,
    w: &Widgets,
    view: &Rc<RefCell<ViewState>>,
) {
    let (panel, focus_target) = build_panel(kind, model, w, view);
    w.overlay.add_overlay(&panel);
    let update_epoch = view.borrow().update_epoch;
    {
        let mut v = view.borrow_mut();
        v.panel_root = Some(panel);
        v.panel_kind = Some(kind);
        v.devices_epoch = model.borrow().devices_epoch();
        v.settings_epoch = update_epoch;
    }
    if let Some(target) = focus_target {
        target.grab_focus();
    }
}

fn build_panel(
    kind: PanelKind,
    model: &Rc<RefCell<App>>,
    w: &Widgets,
    view: &Rc<RefCell<ViewState>>,
) -> (gtk::Box, Option<gtk::Widget>) {
    let title_text = match kind {
        PanelKind::Info => "INFO",
        PanelKind::Help => "HELP",
        PanelKind::Clear => "CLEAR CHAT",
        PanelKind::Devices => "DEVICES",
        PanelKind::Settings => "SETTINGS",
        PanelKind::Request => "CHAT REQUEST",
    };
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    panel.add_css_class("panel");
    panel.set_halign(gtk::Align::Center);
    panel.set_valign(gtk::Align::Center);
    panel.set_size_request(560, -1);

    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.add_css_class("panel-bar");
    let title = gtk::Label::new(Some(title_text));
    title.add_css_class("panel-title");
    title.set_xalign(0.0);
    title.set_hexpand(true);
    bar.append(&title);
    let mut default_focus: Option<gtk::Widget> = None;
    // A chat request has no close button: the user must accept or decline.
    if kind != PanelKind::Request {
        let close = chip_button("[ X ]");
        {
            let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
            close.connect_clicked(move |_| close_panel_deferred(&m, &ww, &vv));
        }
        bar.append(&close);
        default_focus = Some(close.upcast());
    }
    panel.append(&bar);

    match kind {
        PanelKind::Info => {
            let info = model.borrow().info();
            let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
            body.add_css_class("panel-body");
            for (label_text, value) in info.rows() {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                let label = gtk::Label::new(Some(label_text));
                label.add_css_class("field-label");
                label.set_xalign(0.0);
                label.set_valign(gtk::Align::Start);
                label.set_width_chars(14);
                label.set_size_request(122, -1);
                let val = gtk::Label::new(Some(&value));
                val.add_css_class("field-value");
                val.set_xalign(0.0);
                val.set_hexpand(true);
                val.set_wrap(true);
                val.set_wrap_mode(pango::WrapMode::WordChar);
                val.set_max_width_chars(46);
                val.set_selectable(true);
                row.append(&label);
                row.append(&val);
                body.append(&row);
            }
            let note = gtk::Label::new(Some(
                "Chats stay in memory only and vanish when Nullwave closes.",
            ));
            note.add_css_class("panel-note");
            note.set_xalign(0.0);
            note.set_wrap(true);
            note.set_max_width_chars(60);
            note.set_margin_top(6);
            body.append(&note);
            panel.append(&panel_scroll(&body));
        }
        PanelKind::Help => {
            let help = help_content();
            let body = gtk::Box::new(gtk::Orientation::Vertical, 4);
            body.add_css_class("panel-body");

            let heading = |text: &str| {
                let label = gtk::Label::new(Some(text));
                label.add_css_class("panel-heading");
                label.set_xalign(0.0);
                label
            };
            let entry_row = |key: &str, text: &str| {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                let key_label = gtk::Label::new(Some(key));
                key_label.add_css_class("key-label");
                key_label.set_xalign(0.0);
                key_label.set_valign(gtk::Align::Start);
                key_label.set_width_chars(12);
                key_label.set_size_request(106, -1);
                let desc = gtk::Label::new(Some(text));
                desc.add_css_class("field-value");
                desc.set_xalign(0.0);
                desc.set_hexpand(true);
                desc.set_wrap(true);
                desc.set_wrap_mode(pango::WrapMode::WordChar);
                desc.set_max_width_chars(48);
                row.append(&key_label);
                row.append(&desc);
                row
            };

            body.append(&heading("CONTROLS"));
            for (key, text) in help.controls {
                body.append(&entry_row(key, text));
            }
            body.append(&heading("BUTTONS"));
            for (key, text) in help.buttons {
                body.append(&entry_row(key, text));
            }
            body.append(&heading("NOTES"));
            for note_text in help.notes {
                let note = gtk::Label::new(Some(&format!("· {note_text}")));
                note.add_css_class("panel-note");
                note.set_xalign(0.0);
                note.set_wrap(true);
                note.set_wrap_mode(pango::WrapMode::WordChar);
                note.set_max_width_chars(62);
                note.set_margin_top(2);
                body.append(&note);
            }
            panel.append(&panel_scroll(&body));
        }
        PanelKind::Clear => {
            let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
            body.add_css_class("panel-body");
            let message = gtk::Label::new(Some(
                "Clear this chat on this device?\nThis cannot be undone.",
            ));
            message.add_css_class("panel-warning");
            message.set_xalign(0.0);
            message.set_wrap(true);
            message.set_max_width_chars(60);
            body.append(&message);
            panel.append(&body);

            let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            buttons.add_css_class("panel-buttons");
            buttons.set_halign(gtk::Align::End);
            let cancel = chip_button("[ CANCEL ]");
            let clear = chip_button("[ CLEAR ]");
            clear.add_css_class("danger");
            {
                let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
                cancel.connect_clicked(move |_| close_panel_deferred(&m, &ww, &vv));
            }
            {
                let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
                clear.connect_clicked(move |_| {
                    m.borrow_mut().clear_chat();
                    let (m, ww, vv) = (m.clone(), ww.clone(), vv.clone());
                    glib::idle_add_local_once(move || {
                        close_panel(&m, &ww, &vv);
                        sync(&m, &ww, &vv);
                    });
                });
            }
            buttons.append(&cancel);
            buttons.append(&clear);
            panel.append(&buttons);
            default_focus = Some(cancel.upcast());
        }
        PanelKind::Devices => {
            let (devices, scanning, note, connected) = {
                let m = model.borrow();
                (
                    m.devices().to_vec(),
                    m.is_scanning(),
                    m.scan_note().map(|text| text.to_string()),
                    m.is_connected(),
                )
            };
            let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
            body.add_css_class("panel-body");
            let status_text = if connected {
                "a chat is open. finish it before you pick another device.".to_string()
            } else if scanning {
                "scanning for nearby devices... (up to 8 seconds)".to_string()
            } else if let Some(note) = &note {
                note.clone()
            } else if devices.is_empty() {
                "no Nullwave devices found. run Nullwave on the other device and keep both windows open.".to_string()
            } else {
                format!(
                    "{} device(s) found. pick one to ask for a chat.",
                    devices.len()
                )
            };
            let status_label = gtk::Label::new(Some(&status_text));
            status_label.add_css_class(if note.is_some() && !scanning && !connected {
                "panel-warning"
            } else {
                "panel-note"
            });
            status_label.set_xalign(0.0);
            status_label.set_wrap(true);
            status_label.set_max_width_chars(60);
            body.append(&status_label);

            let mut first_device: Option<gtk::Button> = None;
            for device in &devices {
                let button = gtk::Button::new();
                button.add_css_class("chip");
                button.add_css_class("device");
                button.set_halign(gtk::Align::Fill);
                button.set_sensitive(!connected);
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let name = gtk::Label::new(Some(&device.name));
                name.add_css_class("device-name");
                name.set_xalign(0.0);
                row.append(&name);
                let detail_text = device.detail();
                if !detail_text.is_empty() {
                    let detail = gtk::Label::new(Some(&detail_text));
                    detail.add_css_class("device-detail");
                    detail.set_hexpand(true);
                    detail.set_xalign(1.0);
                    row.append(&detail);
                }
                button.set_child(Some(&row));
                let (id, name) = (device.id.clone(), device.name.clone());
                let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
                button.connect_clicked(move |_| {
                    m.borrow_mut().connect(&id, &name);
                    let (m, ww, vv) = (m.clone(), ww.clone(), vv.clone());
                    glib::idle_add_local_once(move || {
                        close_panel(&m, &ww, &vv);
                        sync(&m, &ww, &vv);
                    });
                });
                if first_device.is_none() {
                    first_device = Some(button.clone());
                }
                body.append(&button);
            }
            panel.append(&panel_scroll(&body));

            let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            buttons.add_css_class("panel-buttons");
            buttons.set_halign(gtk::Align::End);
            let scan = chip_button(if scanning {
                "[ SCANNING... ]"
            } else {
                "[ SCAN ]"
            });
            scan.set_sensitive(!scanning && !connected);
            {
                let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
                scan.connect_clicked(move |_| {
                    m.borrow_mut().start_scan();
                    // sync() sees the new device-list epoch and redraws this
                    // panel, so the button now shows SCANNING.
                    let (m, ww, vv) = (m.clone(), ww.clone(), vv.clone());
                    glib::idle_add_local_once(move || sync(&m, &ww, &vv));
                });
            }
            buttons.append(&scan);
            panel.append(&buttons);
            if !connected {
                default_focus = Some(
                    first_device
                        .map(|button| button.upcast())
                        .unwrap_or_else(|| scan.clone().upcast()),
                );
            }
        }
        PanelKind::Settings => {
            let (status_text, status_tone, busy) = {
                let v = view.borrow();
                let (text, tone) = match &v.update {
                    UpdateStatus::Idle => (
                        format!(
                            "Nullwave {}. press UPDATE to check GitHub for a newer build.",
                            update::CURRENT_VERSION
                        ),
                        Tone::Ok,
                    ),
                    UpdateStatus::Busy => (
                        "checking GitHub and downloading the update...".to_string(),
                        Tone::Warn,
                    ),
                    UpdateStatus::Message { text, tone } => (text.clone(), *tone),
                };
                (text, tone, matches!(v.update, UpdateStatus::Busy))
            };
            let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
            body.add_css_class("panel-body");
            for (label_text, value) in [
                ("VERSION", format!("v{}", update::CURRENT_VERSION)),
                ("SOURCE", "github.com/Nerumancer/Nullwave".to_string()),
            ] {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                let label = gtk::Label::new(Some(label_text));
                label.add_css_class("field-label");
                label.set_xalign(0.0);
                label.set_valign(gtk::Align::Start);
                label.set_width_chars(14);
                label.set_size_request(122, -1);
                let val = gtk::Label::new(Some(&value));
                val.add_css_class("field-value");
                val.set_xalign(0.0);
                val.set_hexpand(true);
                val.set_selectable(true);
                row.append(&label);
                row.append(&val);
                body.append(&row);
            }
            let note = gtk::Label::new(Some(
                "UPDATE reads install.sh and the newest Linux x86_64 build from GitHub (main branch), checks the download against the SHA-256 in install.sh, and replaces this program. Nothing is installed when the check fails. Close and reopen Nullwave to use the new build.",
            ));
            note.add_css_class("panel-note");
            note.set_xalign(0.0);
            note.set_wrap(true);
            note.set_wrap_mode(pango::WrapMode::WordChar);
            note.set_max_width_chars(60);
            note.set_margin_top(6);
            body.append(&note);
            let status = gtk::Label::new(Some(&status_text));
            status.add_css_class("update-status");
            set_tone(&status, status_tone);
            status.set_xalign(0.0);
            status.set_wrap(true);
            status.set_wrap_mode(pango::WrapMode::WordChar);
            status.set_max_width_chars(60);
            status.set_margin_top(4);
            status.set_selectable(true);
            body.append(&status);
            panel.append(&panel_scroll(&body));

            let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            buttons.add_css_class("panel-buttons");
            buttons.set_halign(gtk::Align::End);
            let update_button = chip_button(if busy {
                "[ UPDATING... ]"
            } else {
                "[ UPDATE ]"
            });
            update_button.add_css_class("accept");
            update_button.set_sensitive(!busy);
            {
                let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
                update_button.connect_clicked(move |_| {
                    let (tx, rx) = mpsc::unbounded_channel::<UpdateOutcome>();
                    {
                        let mut state = vv.borrow_mut();
                        if matches!(state.update, UpdateStatus::Busy) {
                            return;
                        }
                        state.update = UpdateStatus::Busy;
                        state.update_rx = Some(rx);
                        state.update_epoch = state.update_epoch.wrapping_add(1);
                    }
                    // The network work runs off the GTK thread; the timer in
                    // build_window picks up the result.
                    std::thread::spawn(move || {
                        let outcome = update::run();
                        let _ = tx.send(outcome);
                    });
                    // sync() sees the new update epoch and redraws this panel.
                    let (m, ww, vv) = (m.clone(), ww.clone(), vv.clone());
                    glib::idle_add_local_once(move || sync(&m, &ww, &vv));
                });
            }
            buttons.append(&update_button);
            panel.append(&buttons);
            if !busy {
                default_focus = Some(update_button.upcast());
            }
        }
        PanelKind::Request => {
            let request = model.borrow().pending_request().cloned();
            let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
            body.add_css_class("panel-body");
            if let Some(request) = request {
                let heading = gtk::Label::new(Some(&format!(
                    "{} wants to start an encrypted chat.",
                    request.peer
                )));
                heading.add_css_class("panel-warning");
                heading.set_xalign(0.0);
                heading.set_wrap(true);
                heading.set_max_width_chars(60);
                body.append(&heading);

                let code_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                let code_label = gtk::Label::new(Some("CHECK CODE"));
                code_label.add_css_class("field-label");
                code_label.set_xalign(0.0);
                code_label.set_size_request(122, -1);
                let code = gtk::Label::new(Some(&request.code));
                code.add_css_class("code");
                code.set_xalign(0.0);
                code.set_selectable(true);
                code_row.append(&code_label);
                code_row.append(&code);
                body.append(&code_row);

                let note = gtk::Label::new(Some(
                    "Accept only if the other screen shows the same code. Nothing is sent until you accept.",
                ));
                note.add_css_class("panel-note");
                note.set_xalign(0.0);
                note.set_wrap(true);
                note.set_max_width_chars(60);
                body.append(&note);
                panel.append(&panel_scroll(&body));

                let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                buttons.add_css_class("panel-buttons");
                buttons.set_halign(gtk::Align::End);
                let decline = chip_button("[ DECLINE ]");
                decline.add_css_class("danger");
                let accept = chip_button("[ ACCEPT ]");
                accept.add_css_class("accept");
                {
                    let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
                    decline.connect_clicked(move |_| {
                        m.borrow_mut().respond(false);
                        // sync() sees the request is gone and closes the panel.
                        let (m, ww, vv) = (m.clone(), ww.clone(), vv.clone());
                        glib::idle_add_local_once(move || sync(&m, &ww, &vv));
                    });
                }
                {
                    let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
                    accept.connect_clicked(move |_| {
                        m.borrow_mut().respond(true);
                        let (m, ww, vv) = (m.clone(), ww.clone(), vv.clone());
                        glib::idle_add_local_once(move || {
                            close_panel(&m, &ww, &vv);
                            sync(&m, &ww, &vv);
                        });
                    });
                }
                buttons.append(&decline);
                buttons.append(&accept);
                panel.append(&buttons);
                default_focus = Some(decline.upcast());
            } else {
                let idle = gtk::Label::new(Some("no chat request is waiting."));
                idle.add_css_class("panel-note");
                idle.set_xalign(0.0);
                body.append(&idle);
                panel.append(&body);
            }
        }
    }
    (panel, default_focus)
}

fn panel_scroll(body: &gtk::Box) -> gtk::ScrolledWindow {
    let scroll = gtk::ScrolledWindow::new();
    scroll.add_css_class("panel-scroll");
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_propagate_natural_height(true);
    scroll.set_max_content_height(380);
    scroll.set_child(Some(body));
    scroll
}

fn pick_image(model: &Rc<RefCell<App>>, w: &Widgets, view: &Rc<RefCell<ViewState>>) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("PNG and JPEG pictures"));
    filter.add_mime_type("image/png");
    filter.add_mime_type("image/jpeg");
    filter.add_suffix("png");
    filter.add_suffix("jpg");
    filter.add_suffix("jpeg");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title("Send an image")
        .modal(true)
        .filters(&filters)
        .build();
    let (m, ww, vv) = (model.clone(), w.clone(), view.clone());
    dialog.open(Some(&w.window), gio::Cancellable::NONE, move |result| {
        match result {
            Ok(file) => {
                if let Some(path) = file.path() {
                    let _ = m.borrow_mut().send_image_path(&path);
                }
            }
            Err(error) => {
                if !error.matches(gtk::DialogError::Dismissed) {
                    m.borrow_mut()
                        .report_error(format!("image picker: {error}"));
                }
            }
        }
        sync(&m, &ww, &vv);
        ww.entry.grab_focus();
    });
}

fn rgba_texture(width: u32, height: u32, pixels: Vec<u8>) -> gdk::Texture {
    let bytes = glib::Bytes::from_owned(pixels);
    let texture = gdk::MemoryTexture::new(
        width as i32,
        height as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        width as usize * 4,
    );
    texture.upcast()
}

fn texture_from_rgba(jpeg: &[u8]) -> Option<gdk::Texture> {
    let (width, height, pixels) = image::rgba(jpeg).ok()?;
    Some(rgba_texture(width, height, pixels))
}

fn texture_from_png(bytes: &[u8]) -> Option<gdk::Texture> {
    let img = ::image::load_from_memory_with_format(bytes, ::image::ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    Some(rgba_texture(width, height, rgba.into_raw()))
}
