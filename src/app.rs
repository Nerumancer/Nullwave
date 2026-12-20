//! Chat state and radio events for the Nullwave desktop app.
//!
//! This module has no widget code, so message flow, link states and error
//! cases can be tested without a display.

use std::path::Path;

use gtk4::glib;
use tokio::sync::mpsc;

use crate::identity::Identity;
use crate::image;
use crate::link::{DeviceInfo, LinkEvent, Outgoing};

pub const MAX_MESSAGE_CHARS: usize = 2000;

/// Text for the chat hint shown while the chat log is empty.
const HINT_IDLE: &str = "open DEVICES to find another device. run Nullwave on both devices.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mine,
    Peer,
    System,
    Error,
}

#[derive(Debug, Clone)]
pub enum Body {
    Text(String),
    Image {
        jpeg: Vec<u8>,
        width: u32,
        height: u32,
    },
}

#[derive(Debug, Clone)]
pub struct ChatItem {
    pub kind: Kind,
    pub from: String,
    pub body: Body,
    pub time: String,
}

impl ChatItem {
    fn text(kind: Kind, from: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            kind,
            from: from.into(),
            body: Body::Text(text.into()),
            time: clock_now(),
        }
    }

    fn image(kind: Kind, from: impl Into<String>, jpeg: Vec<u8>, width: u32, height: u32) -> Self {
        Self {
            kind,
            from: from.into(),
            body: Body::Image {
                jpeg,
                width,
                height,
            },
            time: clock_now(),
        }
    }

    /// Text shown in the left label column of a chat row.
    pub fn label(&self) -> String {
        match self.kind {
            Kind::Mine => "YOU".into(),
            Kind::Peer => self.from.to_uppercase(),
            Kind::System => "SYS".into(),
            Kind::Error => "ERROR".into(),
        }
    }

    pub fn kind_class(&self) -> &'static str {
        match self.kind {
            Kind::Mine => "mine",
            Kind::Peer => "peer",
            Kind::System => "sys",
            Kind::Error => "error",
        }
    }

    pub fn image_caption(&self) -> Option<String> {
        match &self.body {
            Body::Image {
                jpeg,
                width,
                height,
            } => Some(format!(
                "[IMAGE {width}×{height} PX · {}]",
                format_kb(jpeg.len())
            )),
            Body::Text(_) => None,
        }
    }

    /// Small line under the message body: the image caption and the time.
    pub fn meta_text(&self) -> String {
        match self.image_caption() {
            Some(caption) => format!("{caption} · {}", self.time),
            None => self.time.clone(),
        }
    }
}

/// An incoming chat request that waits for ACCEPT or DECLINE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRequest {
    pub peer: String,
    pub code: String,
}

/// Status text that means the radio cannot work at all right now.
fn status_is_radio_error(status: &str) -> bool {
    let lower = status.to_ascii_lowercase();
    [
        "radio thread failed",
        "bad service filter",
        "bluetooth unavailable",
        "bluetooth is not answering",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn format_kb(bytes: usize) -> String {
    let kb = bytes as f64 / 1024.0;
    if kb < 10.0 {
        format!("{kb:.1} KB")
    } else {
        format!("{kb:.0} KB")
    }
}

/// Local wall clock time as `HH:MM`, for the small line under each message.
fn clock_now() -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|time| time.format("%H:%M").ok())
        .map(|text| text.to_string())
        .unwrap_or_else(|| "--:--".into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Bad,
}

impl Tone {
    pub fn css_class(self) -> &'static str {
        match self {
            Tone::Ok => "ok",
            Tone::Warn => "warn",
            Tone::Bad => "bad",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendResult {
    Sent,
    Empty,
    NotLinked,
    RadioDown,
}

pub struct InfoData {
    pub device: String,
    pub node_id: String,
    pub adv_name: String,
    pub link: String,
    pub security: String,
    pub radio: String,
    pub messages: String,
    pub images: String,
}

impl InfoData {
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        vec![
            ("DEVICE", self.device.clone()),
            ("NODE ID", self.node_id.clone()),
            ("ADVERTISEMENT", self.adv_name.clone()),
            ("LINK", self.link.clone()),
            ("SECURITY", self.security.clone()),
            ("RADIO", self.radio.clone()),
            ("MESSAGES", self.messages.clone()),
            ("IMAGES", self.images.clone()),
            ("VERSION", format!("v{}", env!("CARGO_PKG_VERSION"))),
        ]
    }
}

/// Text for the Help panel.
pub struct HelpContent {
    pub controls: &'static [(&'static str, &'static str)],
    pub buttons: &'static [(&'static str, &'static str)],
    pub notes: &'static [&'static str],
}

pub fn help_content() -> HelpContent {
    HelpContent {
        controls: &[
            ("Enter", "send the message"),
            ("Esc", "close a panel, or clear the message box"),
            ("Ctrl+Q", "close Nullwave"),
        ],
        buttons: &[
            (
                "[ DEVICES ]",
                "scan for nearby devices and pick one to chat with",
            ),
            (
                "[ SETTINGS ]",
                "app version and the [ UPDATE ] button from GitHub",
            ),
            ("[ IMG ]", "send a PNG or JPEG picture"),
            ("[ CLEAR ]", "clear this chat on this device"),
            ("[ INFO ]", "device and link details"),
            ("[ HELP ]", "this panel"),
        ],
        notes: &[
            "Run Nullwave on both devices. Open DEVICES on one device, pick the other device, then accept the request on that device.",
            "Each chat is encrypted. The 6-digit code must match on both screens before you trust the chat.",
            "Your name is your device login user. There are no accounts.",
            "Chats stay in memory only and vanish when Nullwave closes.",
            "Nullwave scans only while DEVICES is open, advertises slowly and sends a small keepalive every 10 seconds during a chat.",
            "Drag a PNG or JPEG file onto the window, or click [ IMG ], to send a picture. Only the small compressed copy is sent.",
        ],
    }
}

pub struct App {
    identity: Identity,
    out_tx: mpsc::UnboundedSender<Outgoing>,
    events_rx: mpsc::UnboundedReceiver<LinkEvent>,
    connected: Option<String>,
    session_code: Option<String>,
    pending_request: Option<PendingRequest>,
    selected: Option<String>,
    devices: Vec<DeviceInfo>,
    scanning: bool,
    scan_note: Option<String>,
    devices_epoch: u64,
    status: String,
    radio_dead: bool,
    items: Vec<ChatItem>,
    chat_epoch: u64,
}

impl App {
    pub fn new(
        identity: Identity,
        out_tx: mpsc::UnboundedSender<Outgoing>,
        events_rx: mpsc::UnboundedReceiver<LinkEvent>,
    ) -> Self {
        Self {
            identity,
            out_tx,
            events_rx,
            connected: None,
            session_code: None,
            pending_request: None,
            selected: None,
            devices: Vec::new(),
            scanning: false,
            scan_note: None,
            devices_epoch: 0,
            status: "starting Bluetooth...".into(),
            radio_dead: false,
            items: Vec::new(),
            chat_epoch: 0,
        }
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    #[cfg(test)]
    pub fn connected(&self) -> Option<&str> {
        self.connected.as_deref()
    }

    pub fn items(&self) -> &[ChatItem] {
        &self.items
    }

    /// Goes up when the chat is cleared, so the view knows to drop its rows.
    pub fn chat_epoch(&self) -> u64 {
        self.chat_epoch
    }

    pub fn pending_request(&self) -> Option<&PendingRequest> {
        self.pending_request.as_ref()
    }

    pub fn is_connected(&self) -> bool {
        self.connected.is_some()
    }

    pub fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning
    }

    pub fn scan_note(&self) -> Option<&str> {
        self.scan_note.as_deref()
    }

    /// Goes up when the device list changes, so the open panel can redraw.
    pub fn devices_epoch(&self) -> u64 {
        self.devices_epoch
    }

    fn radio_failed(&self) -> bool {
        status_is_radio_error(&self.status)
    }

    fn starting(&self) -> bool {
        self.status.starts_with("starting")
    }

    /// Word shown on the status line, with the colour tone to use.
    pub fn status_word(&self) -> (&'static str, Tone) {
        if self.connected.is_some() {
            ("READY", Tone::Ok)
        } else if self.radio_failed() {
            ("RADIO ERROR", Tone::Bad)
        } else if self.pending_request.is_some() {
            ("REQUEST", Tone::Warn)
        } else if self.scanning {
            ("SCANNING", Tone::Warn)
        } else if self.selected.is_some() {
            ("WAITING", Tone::Warn)
        } else if self.starting() {
            ("STARTING", Tone::Warn)
        } else {
            ("IDLE", Tone::Ok)
        }
    }

    /// Link state shown after the radio address in the top bar.
    pub fn link_word(&self) -> (&'static str, Tone) {
        if self.connected.is_some() {
            ("LINKED", Tone::Ok)
        } else if self.radio_failed() {
            ("RADIO ERROR", Tone::Bad)
        } else if self.pending_request.is_some() {
            ("REQUEST", Tone::Warn)
        } else if self.scanning {
            ("SCANNING", Tone::Warn)
        } else if self.selected.is_some() {
            ("WAITING", Tone::Warn)
        } else if self.starting() {
            ("STARTING", Tone::Warn)
        } else {
            ("IDLE", Tone::Ok)
        }
    }

    /// Name of the current chat, shown on the right side of the status line.
    pub fn chat_name(&self) -> String {
        match &self.connected {
            Some(peer) => format!("{} · ENCRYPTED", peer.to_uppercase()),
            None => "NEW CHAT".into(),
        }
    }

    /// Line shown in the chat log while it is empty.
    pub fn hint_text(&self) -> String {
        if let Some(peer) = &self.connected {
            format!("encrypted chat with {peer} — type a message.")
        } else if self.pending_request.is_some() {
            "answer the chat request in the window.".into()
        } else if let Some(name) = &self.selected {
            format!("waiting for {name} to accept the chat request...")
        } else if self.scanning {
            "scanning for nearby devices. keep Nullwave open on the other device.".into()
        } else {
            HINT_IDLE.into()
        }
    }

    /// Ask the radio worker for a short scan and clear the old list.
    pub fn start_scan(&mut self) {
        self.scan_note = None;
        self.scanning = true;
        self.devices.clear();
        self.devices_epoch = self.devices_epoch.wrapping_add(1);
        if self.radio_failed() {
            // The radio worker cannot scan: say so instead of spinning.
            self.scanning = false;
            self.scan_note = Some(format!(
                "{} — fix Bluetooth first, then scan again.",
                self.status
            ));
            return;
        }
        if self.out_tx.send(Outgoing::StartScan).is_err() {
            self.scanning = false;
            self.scan_note = Some(
                "the radio worker is not running. run nullwave --check and restart nullwave."
                    .into(),
            );
            self.devices_epoch = self.devices_epoch.wrapping_add(1);
        }
    }

    /// Stop a running scan, e.g. when the device list closes.
    pub fn stop_scan(&mut self) {
        if self.scanning {
            self.scanning = false;
            self.devices_epoch = self.devices_epoch.wrapping_add(1);
            let _ = self.out_tx.send(Outgoing::StopScan);
        }
    }

    /// Ask the radio worker to connect to a device from the list.
    pub fn connect(&mut self, id: &str, name: &str) {
        if self.connected.is_some() || self.selected.is_some() || self.pending_request.is_some() {
            return;
        }
        self.scanning = false;
        self.selected = Some(name.to_string());
        self.status = format!("asking {name} to accept...");
        if self
            .out_tx
            .send(Outgoing::Connect { id: id.to_string() })
            .is_err()
        {
            self.selected = None;
            self.status = "idle — open DEVICES to find a peer".into();
            self.push_error(
                "the radio worker is not running. run nullwave --check and restart nullwave.",
            );
        }
    }

    /// Answer the incoming chat request. Nothing is shared until ACCEPT.
    pub fn respond(&mut self, accept: bool) {
        let Some(request) = self.pending_request.take() else {
            return;
        };
        if self.out_tx.send(Outgoing::Respond { accept }).is_err() {
            self.push_error(
                "the radio worker is not running. run nullwave --check and restart nullwave.",
            );
            return;
        }
        if accept {
            self.status = format!("opening the encrypted chat with {}...", request.peer);
        } else {
            self.status = "idle — open DEVICES to find a peer".into();
        }
    }

    /// Take every event the radio worker has sent so far. Returns true when
    /// there was at least one event.
    pub fn handle_events(&mut self) -> bool {
        let mut any = false;
        while let Ok(event) = self.events_rx.try_recv() {
            any = true;
            match event {
                LinkEvent::Status(status) => {
                    if status_is_radio_error(&status) && !self.radio_dead {
                        self.radio_dead = true;
                        self.push_error(format!(
                            "radio: {status}. open INFO for details, or run nullwave --check."
                        ));
                    }
                    self.status = status;
                }
                LinkEvent::Devices { devices, scanning } => {
                    self.devices = devices;
                    self.scanning = scanning;
                    if scanning {
                        self.scan_note = None;
                    }
                    self.devices_epoch = self.devices_epoch.wrapping_add(1);
                }
                LinkEvent::ScanFailed(note) => {
                    self.scanning = false;
                    self.scan_note = Some(note);
                    self.devices_epoch = self.devices_epoch.wrapping_add(1);
                }
                LinkEvent::Request { peer, code } => {
                    self.status = format!("chat request from {peer} — answer it in the window");
                    self.pending_request = Some(PendingRequest { peer, code });
                }
                LinkEvent::RequestGone => {
                    if let Some(request) = self.pending_request.take() {
                        self.push_system(format!("the chat request from {} ended", request.peer));
                    }
                }
                LinkEvent::Connected { peer, code } => {
                    self.connected = Some(peer.clone());
                    self.session_code = Some(code.clone());
                    self.selected = None;
                    self.pending_request = None;
                    self.scanning = false;
                    self.status = format!("linked with {peer} — encrypted");
                    self.push_system(format!("encrypted chat with {peer} · check code {code}"));
                }
                LinkEvent::Disconnected { reason } => {
                    let peer = self.connected.take().unwrap_or_else(|| "peer".into());
                    self.session_code = None;
                    self.status = "idle — open DEVICES to find a peer".into();
                    self.push_system(format!("chat with {peer} ended ({reason})"));
                }
                LinkEvent::Declined { peer, by_me } => {
                    self.selected = None;
                    if by_me {
                        self.pending_request = None;
                    }
                    self.status = "idle — open DEVICES to find a peer".into();
                    if by_me {
                        self.push_system(format!("you declined {peer}'s chat request"));
                    } else {
                        self.push_system(format!("{peer} declined the chat request"));
                    }
                }
                LinkEvent::ConnectFailed { reason } => {
                    self.selected = None;
                    self.pending_request = None;
                    self.status = "idle — open DEVICES to find a peer".into();
                    self.push_error(format!("connection failed: {reason}"));
                }
                LinkEvent::Text { text } => {
                    let peer = self.connected.clone().unwrap_or_else(|| "peer".to_string());
                    self.push_peer_text(peer, text);
                }
                LinkEvent::Image { jpeg } => {
                    let peer = self.connected.clone().unwrap_or_else(|| "peer".to_string());
                    match image::decode(&jpeg) {
                        Ok(img) => {
                            let (width, height) = (img.width(), img.height());
                            self.push_item(ChatItem::image(Kind::Peer, peer, jpeg, width, height));
                        }
                        Err(_) => {
                            self.push_error("received an image, but it could not be decoded");
                        }
                    }
                }
                LinkEvent::Notice(note) => {
                    self.push_system(note);
                }
            }
        }
        any
    }

    fn push_item(&mut self, item: ChatItem) {
        self.items.push(item);
    }

    fn push_system(&mut self, text: impl Into<String>) {
        self.push_item(ChatItem::text(Kind::System, "", text));
    }

    fn push_error(&mut self, text: impl Into<String>) {
        self.push_item(ChatItem::text(Kind::Error, "", text));
    }

    fn push_mine_text(&mut self, text: String) {
        let from = self.identity.username.clone();
        self.push_item(ChatItem::text(Kind::Mine, from, text));
    }

    fn push_peer_text(&mut self, peer: String, text: String) {
        self.push_item(ChatItem::text(Kind::Peer, peer, text));
    }

    /// Send the text in the message box.
    ///
    /// On `NotLinked` and `RadioDown` the caller keeps the draft in the box and
    /// an `ERROR` row explains why it was not sent.
    pub fn submit(&mut self, text: &str) -> SendResult {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return SendResult::Empty;
        }
        if self.connected.is_none() {
            self.push_error(
                "not linked — open DEVICES and pick a peer first. i'll keep it in the box; send again when the chat is open.",
            );
            return SendResult::NotLinked;
        }
        let message = trimmed.to_string();
        if self.out_tx.send(Outgoing::Text(message.clone())).is_err() {
            self.push_error(
                "the radio worker is not running — message not sent. run nullwave --check and restart nullwave.",
            );
            return SendResult::RadioDown;
        }
        self.push_mine_text(message);
        SendResult::Sent
    }

    /// Check whether the image picker may open. When no peer is linked this
    /// adds an `ERROR` row and returns false.
    pub fn can_pick_image(&mut self) -> bool {
        if self.connected.is_none() {
            self.push_error("not linked — open DEVICES and start a chat before sending an image.");
            return false;
        }
        true
    }

    /// Compress a PNG or JPEG file and send it over the encrypted link.
    pub fn send_image_path(&mut self, path: &Path) -> Result<(), String> {
        if self.connected.is_none() {
            let message = "not linked — image not sent. start a chat first.";
            self.push_error(message);
            return Err(message.into());
        }
        let prepared = match image::prepare(path) {
            Ok(prepared) => prepared,
            Err(error) => {
                let message = format!("image not sent: {error}");
                self.push_error(message.clone());
                return Err(message);
            }
        };
        if self
            .out_tx
            .send(Outgoing::Image(prepared.jpeg.clone()))
            .is_err()
        {
            let message = "the radio worker is not running — image not sent. run nullwave --check and restart nullwave.";
            self.push_error(message);
            return Err(message.into());
        }
        let from = self.identity.username.clone();
        self.push_item(ChatItem::image(
            Kind::Mine,
            from,
            prepared.jpeg,
            prepared.width,
            prepared.height,
        ));
        Ok(())
    }

    /// Add an `ERROR` row, e.g. when a desktop dialog fails.
    pub fn report_error(&mut self, text: impl Into<String>) {
        self.push_error(text);
    }

    /// Clear the chat on this device only.
    pub fn clear_chat(&mut self) {
        self.items.clear();
        self.chat_epoch = self.chat_epoch.wrapping_add(1);
    }

    /// Tell the radio worker to stop when the window closes.
    pub fn shutdown(&mut self) {
        let _ = self.out_tx.send(Outgoing::Shutdown);
    }

    pub fn info(&self) -> InfoData {
        let mut sent_text = 0usize;
        let mut recv_text = 0usize;
        let mut sent_images = 0usize;
        let mut recv_images = 0usize;
        for item in &self.items {
            match (item.kind, &item.body) {
                (Kind::Mine, Body::Text(_)) => sent_text += 1,
                (Kind::Peer, Body::Text(_)) => recv_text += 1,
                (Kind::Mine, Body::Image { .. }) => sent_images += 1,
                (Kind::Peer, Body::Image { .. }) => recv_images += 1,
                _ => {}
            }
        }
        let link = if let Some(peer) = &self.connected {
            format!("LINKED TO {}", peer.to_uppercase())
        } else if let Some(request) = &self.pending_request {
            format!("REQUEST FROM {}", request.peer.to_uppercase())
        } else if let Some(name) = &self.selected {
            format!("WAITING FOR {} TO ACCEPT", name.to_uppercase())
        } else {
            format!("{} — NO PEER YET", self.link_word().0)
        };
        let security = match (&self.connected, &self.session_code) {
            (Some(_), Some(code)) => format!("ENCRYPTED · CODE {code}"),
            _ => "NO OPEN CHAT".into(),
        };
        InfoData {
            device: self.identity.username.clone(),
            node_id: format!("{:016x}", self.identity.id),
            adv_name: self.identity.adv_name(),
            link,
            security,
            radio: self.status.clone(),
            messages: format!("{sent_text} SENT · {recv_text} RECEIVED"),
            images: format!("{sent_images} SENT · {recv_images} RECEIVED"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use tokio::sync::mpsc;

    fn test_app_with_events() -> (
        App,
        mpsc::UnboundedSender<LinkEvent>,
        mpsc::UnboundedReceiver<Outgoing>,
    ) {
        let identity = Identity {
            username: "tester".into(),
            id: 0x1234_5678_9abc_def0,
        };
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        (App::new(identity, out_tx, ev_rx), ev_tx, out_rx)
    }

    fn test_app() -> (App, mpsc::UnboundedReceiver<Outgoing>) {
        let (app, ev_tx, out_rx) = test_app_with_events();
        drop(ev_tx);
        (app, out_rx)
    }

    fn make_test_png(width: u32, height: u32) -> PathBuf {
        let img = ::image::RgbImage::from_fn(width, height, |x, y| {
            ::image::Rgb([(x * 2) as u8, (y * 3) as u8, 120])
        });
        let path = std::env::temp_dir().join(format!(
            "nullwave-app-test-{}-{}-{}.png",
            std::process::id(),
            width,
            height
        ));
        img.save(&path).unwrap();
        path
    }

    fn jpeg_for_test() -> Vec<u8> {
        let img = ::image::DynamicImage::ImageRgb8(::image::RgbImage::from_fn(40, 30, |x, y| {
            ::image::Rgb([(x * 6) as u8, (y * 8) as u8, 120])
        }));
        let mut jpeg = Vec::new();
        let mut encoder = ::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 60);
        encoder.encode_image(&img).unwrap();
        jpeg
    }

    fn link_to(app: &mut App, ev_tx: &mpsc::UnboundedSender<LinkEvent>, peer: &str, code: &str) {
        ev_tx
            .send(LinkEvent::Connected {
                peer: peer.into(),
                code: code.into(),
            })
            .unwrap();
        app.handle_events();
    }

    #[test]
    fn welcome_state_starts_then_idles() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        assert_eq!(app.status_word(), ("STARTING", Tone::Warn));
        assert_eq!(app.link_word(), ("STARTING", Tone::Warn));
        assert_eq!(app.chat_name(), "NEW CHAT");
        assert!(app.hint_text().contains("DEVICES"));
        ev_tx
            .send(LinkEvent::Status(
                "idle — open DEVICES to find a peer".into(),
            ))
            .unwrap();
        app.handle_events();
        assert_eq!(app.status_word(), ("IDLE", Tone::Ok));
        assert_eq!(app.link_word(), ("IDLE", Tone::Ok));
        assert!(app.items().is_empty());
        assert_eq!(app.chat_epoch(), 0);
    }

    #[test]
    fn blank_text_is_ignored() {
        let (mut app, _rx) = test_app();
        assert_eq!(app.submit("   \n "), SendResult::Empty);
        assert!(app.items().is_empty());
    }

    #[test]
    fn typing_without_a_peer_keeps_the_draft_as_an_error() {
        let (mut app, mut rx) = test_app();
        assert_eq!(app.submit("hello"), SendResult::NotLinked);
        assert!(rx.try_recv().is_err(), "nothing should reach the radio");
        assert_eq!(app.items().len(), 1);
        assert_eq!(app.items()[0].kind, Kind::Error);
        assert_eq!(app.items()[0].label(), "ERROR");
        match &app.items()[0].body {
            Body::Text(text) => {
                assert!(text.contains("not linked"));
                assert!(text.contains("DEVICES"));
                assert!(text.contains("box"));
            }
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn scan_then_pick_waits_for_acceptance() {
        let (mut app, ev_tx, mut rx) = test_app_with_events();
        let epoch = app.devices_epoch();
        app.start_scan();
        assert!(app.is_scanning());
        assert_eq!(app.devices_epoch(), epoch + 1);
        assert_eq!(app.status_word(), ("SCANNING", Tone::Warn));
        assert!(matches!(rx.try_recv().unwrap(), Outgoing::StartScan));

        let alice = DeviceInfo {
            id: "dev-1".into(),
            short: "1a2b3c4d".into(),
            name: "alice".into(),
            rssi: Some(-52),
        };
        ev_tx
            .send(LinkEvent::Devices {
                devices: vec![alice.clone(), alice],
                scanning: false,
            })
            .unwrap();
        assert!(app.handle_events());
        assert!(!app.is_scanning());
        assert_eq!(app.devices().len(), 2);
        assert_eq!(app.devices()[0].detail(), "nw-1a2b3c4d · -52 dBm");

        app.connect("dev-1", "alice");
        match rx.try_recv().unwrap() {
            Outgoing::Connect { id } => assert_eq!(id, "dev-1"),
            other => panic!("unexpected outgoing: {other:?}"),
        }
        assert_eq!(app.status_word(), ("WAITING", Tone::Warn));
        assert_eq!(app.link_word(), ("WAITING", Tone::Warn));
        assert_eq!(app.info().link, "WAITING FOR ALICE TO ACCEPT");
        assert!(app.hint_text().contains("waiting for alice"));

        link_to(&mut app, &ev_tx, "alice", "123 456");
        assert_eq!(app.connected(), Some("alice"));
        assert_eq!(app.status_word(), ("READY", Tone::Ok));
        assert_eq!(app.link_word(), ("LINKED", Tone::Ok));
        assert_eq!(app.chat_name(), "ALICE · ENCRYPTED");
        assert!(app.hint_text().contains("encrypted chat with alice"));
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::System);
        match &last.body {
            Body::Text(text) => assert!(text.contains("check code 123 456")),
            _ => panic!("expected text"),
        }
        assert_eq!(app.info().security, "ENCRYPTED · CODE 123 456");
    }

    #[test]
    fn scanning_while_the_radio_is_down_explains_itself() {
        let (mut app, ev_tx, mut rx) = test_app_with_events();
        ev_tx
            .send(LinkEvent::Status(
                "Bluetooth unavailable: Bluetooth is turned off".into(),
            ))
            .unwrap();
        app.handle_events();
        app.start_scan();
        assert!(!app.is_scanning());
        assert!(
            rx.try_recv().is_err(),
            "no scan command reaches a dead radio"
        );
        let note = app.scan_note().unwrap();
        assert!(note.contains("fix Bluetooth first"), "note: {note}");
        assert_eq!(app.status_word(), ("RADIO ERROR", Tone::Bad));
    }

    #[test]
    fn starting_a_new_scan_clears_the_old_list() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        ev_tx
            .send(LinkEvent::Devices {
                devices: vec![DeviceInfo {
                    id: "d".into(),
                    short: "aaaaaaaa".into(),
                    name: "bob".into(),
                    rssi: None,
                }],
                scanning: false,
            })
            .unwrap();
        app.handle_events();
        assert_eq!(app.devices().len(), 1);
        app.start_scan();
        assert!(app.devices().is_empty());
        assert!(app.is_scanning());
    }

    #[test]
    fn scan_failure_is_shown_and_stops_the_spinner() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        ev_tx
            .send(LinkEvent::Status(
                "idle — open DEVICES to find a peer".into(),
            ))
            .unwrap();
        app.handle_events();
        app.start_scan();
        ev_tx
            .send(LinkEvent::ScanFailed("scan failed: bluetooth off".into()))
            .unwrap();
        app.handle_events();
        assert!(!app.is_scanning());
        assert_eq!(app.scan_note(), Some("scan failed: bluetooth off"));
        assert_eq!(app.status_word(), ("IDLE", Tone::Ok));
    }

    #[test]
    fn incoming_request_must_be_answered() {
        let (mut app, ev_tx, mut rx) = test_app_with_events();
        ev_tx
            .send(LinkEvent::Request {
                peer: "bob".into(),
                code: "111 222".into(),
            })
            .unwrap();
        app.handle_events();
        let request = app.pending_request().cloned().unwrap();
        assert_eq!(request.peer, "bob");
        assert_eq!(request.code, "111 222");
        assert_eq!(app.status_word(), ("REQUEST", Tone::Warn));
        assert_eq!(app.info().link, "REQUEST FROM BOB");
        assert!(app.info().security.contains("NO OPEN CHAT"));

        app.respond(true);
        assert!(app.pending_request().is_none());
        match rx.try_recv().unwrap() {
            Outgoing::Respond { accept } => assert!(accept),
            other => panic!("unexpected outgoing: {other:?}"),
        }

        ev_tx
            .send(LinkEvent::Request {
                peer: "carol".into(),
                code: "333 444".into(),
            })
            .unwrap();
        app.handle_events();
        app.respond(false);
        match rx.try_recv().unwrap() {
            Outgoing::Respond { accept } => assert!(!accept),
            other => panic!("unexpected outgoing: {other:?}"),
        }
        assert_eq!(app.status_word(), ("IDLE", Tone::Ok));
        ev_tx
            .send(LinkEvent::Declined {
                peer: "carol".into(),
                by_me: true,
            })
            .unwrap();
        app.handle_events();
        let last = app.items().last().unwrap();
        match &last.body {
            Body::Text(text) => assert_eq!(text, "you declined carol's chat request"),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn answering_without_a_request_does_nothing() {
        let (mut app, mut rx) = test_app();
        app.respond(true);
        assert!(rx.try_recv().is_err());
        assert!(app.items().is_empty());
    }

    #[test]
    fn request_gone_and_failed_requests_are_handled() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        ev_tx
            .send(LinkEvent::Request {
                peer: "bob".into(),
                code: "111 222".into(),
            })
            .unwrap();
        ev_tx.send(LinkEvent::RequestGone).unwrap();
        app.handle_events();
        assert!(app.pending_request().is_none());
        let last = app.items().last().unwrap();
        match &last.body {
            Body::Text(text) => assert!(text.contains("chat request from bob ended")),
            _ => panic!("expected text"),
        }

        ev_tx
            .send(LinkEvent::Request {
                peer: "bob".into(),
                code: "111 222".into(),
            })
            .unwrap();
        app.handle_events();
        ev_tx
            .send(LinkEvent::ConnectFailed {
                reason: "sending accept failed".into(),
            })
            .unwrap();
        app.handle_events();
        assert!(app.pending_request().is_none());
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Error);
        match &last.body {
            Body::Text(text) => assert!(text.contains("connection failed: sending accept failed")),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn peer_can_decline_or_fail_to_connect() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        app.connect("dev-1", "alice");
        ev_tx
            .send(LinkEvent::Declined {
                peer: "alice".into(),
                by_me: false,
            })
            .unwrap();
        app.handle_events();
        assert_eq!(app.status_word(), ("IDLE", Tone::Ok));
        assert!(app.hint_text().starts_with("open DEVICES"));
        let last = app.items().last().unwrap();
        match &last.body {
            Body::Text(text) => assert_eq!(text, "alice declined the chat request"),
            _ => panic!("expected text"),
        }

        app.connect("dev-2", "bob");
        ev_tx
            .send(LinkEvent::ConnectFailed {
                reason: "the device did not answer".into(),
            })
            .unwrap();
        app.handle_events();
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Error);
        match &last.body {
            Body::Text(text) => {
                assert!(text.contains("connection failed: the device did not answer"))
            }
            _ => panic!("expected text"),
        }
        assert_eq!(app.info().link, "IDLE — NO PEER YET");
    }

    #[test]
    fn linked_send_goes_to_the_radio_and_the_chat() {
        let (mut app, ev_tx, mut rx) = test_app_with_events();
        link_to(&mut app, &ev_tx, "bob", "654 321");
        assert_eq!(app.status_word(), ("READY", Tone::Ok));
        assert_eq!(app.link_word(), ("LINKED", Tone::Ok));
        assert_eq!(app.chat_name(), "BOB · ENCRYPTED");

        assert_eq!(app.submit("  hi bob  "), SendResult::Sent);
        match rx.try_recv().unwrap() {
            Outgoing::Text(text) => assert_eq!(text, "hi bob"),
            other => panic!("unexpected outgoing: {other:?}"),
        }
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Mine);
        assert_eq!(last.label(), "YOU");
        assert_eq!(last.time.len(), 5);
        assert!(last.time.contains(':'));
        match &last.body {
            Body::Text(text) => assert_eq!(text, "hi bob"),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn send_failure_when_the_radio_worker_is_gone() {
        let (mut app, rx) = test_app();
        drop(rx);
        app.connected = Some("bob".into());
        assert_eq!(app.submit("hello"), SendResult::RadioDown);
        assert!(!app.items().iter().any(|item| item.kind == Kind::Mine));
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Error);
        match &last.body {
            Body::Text(text) => assert!(text.contains("radio worker is not running")),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn link_events_update_chat_status_and_radio_error() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        link_to(&mut app, &ev_tx, "bob", "123 456");
        ev_tx
            .send(LinkEvent::Text {
                text: "hi there".into(),
            })
            .unwrap();
        ev_tx
            .send(LinkEvent::Image {
                jpeg: jpeg_for_test(),
            })
            .unwrap();
        ev_tx
            .send(LinkEvent::Notice("protocol: bad packet".into()))
            .unwrap();
        assert!(app.handle_events());
        assert_eq!(app.connected(), Some("bob"));
        let labels: Vec<String> = app.items().iter().map(|item| item.label()).collect();
        assert_eq!(labels[0], "SYS");
        assert_eq!(labels[1], "BOB");
        assert_eq!(labels[2], "BOB");
        assert_eq!(labels[3], "SYS");
        match &app.items()[1].body {
            Body::Text(text) => assert_eq!(text, "hi there"),
            _ => panic!("expected text"),
        }
        let caption = app.items()[2].image_caption().unwrap();
        assert!(
            caption.starts_with("[IMAGE 40×30 PX · "),
            "caption: {caption}"
        );
        assert!(app.items()[2].meta_text().contains(" · "));
        match &app.items()[3].body {
            Body::Text(text) => assert_eq!(text, "protocol: bad packet"),
            _ => panic!("expected text"),
        }

        ev_tx
            .send(LinkEvent::Disconnected {
                reason: "timeout".into(),
            })
            .unwrap();
        assert!(app.handle_events());
        assert!(app.connected().is_none());
        assert_eq!(app.status_word(), ("IDLE", Tone::Ok));
        assert_eq!(app.chat_name(), "NEW CHAT");
        assert_eq!(app.info().security, "NO OPEN CHAT");
        let last = app.items().last().unwrap();
        match &last.body {
            Body::Text(text) => assert_eq!(text, "chat with bob ended (timeout)"),
            _ => panic!("expected text"),
        }

        ev_tx
            .send(LinkEvent::Status("radio thread failed: boom".into()))
            .unwrap();
        ev_tx
            .send(LinkEvent::Status("radio thread failed: boom".into()))
            .unwrap();
        assert!(app.handle_events());
        assert_eq!(app.status_word(), ("RADIO ERROR", Tone::Bad));
        assert_eq!(app.link_word(), ("RADIO ERROR", Tone::Bad));
        let error_rows: Vec<_> = app
            .items()
            .iter()
            .filter(|item| item.kind == Kind::Error)
            .collect();
        assert_eq!(error_rows.len(), 1, "the fatal radio error is shown once");
        match &error_rows[0].body {
            Body::Text(text) => assert!(text.contains("radio: radio thread failed: boom")),
            _ => panic!("expected text"),
        }

        ev_tx
            .send(LinkEvent::Status("bluetooth unavailable: nope".into()))
            .unwrap();
        assert!(app.handle_events());
        assert_eq!(app.status_word(), ("RADIO ERROR", Tone::Bad));
    }

    #[test]
    fn radio_unavailable_status_explains_itself_once() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        ev_tx
            .send(LinkEvent::Status("bluetooth unavailable: denied".into()))
            .unwrap();
        ev_tx
            .send(LinkEvent::Status("bluetooth unavailable: denied".into()))
            .unwrap();
        assert!(app.handle_events());
        assert_eq!(app.status_word(), ("RADIO ERROR", Tone::Bad));
        assert_eq!(app.link_word(), ("RADIO ERROR", Tone::Bad));
        let errors: Vec<_> = app
            .items()
            .iter()
            .filter(|item| item.kind == Kind::Error)
            .collect();
        assert_eq!(errors.len(), 1, "one error row explains the radio problem");
        match &errors[0].body {
            Body::Text(text) => {
                assert!(text.contains("radio: bluetooth unavailable: denied"));
                assert!(text.contains("nullwave --check"));
            }
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn text_without_a_link_and_broken_images_are_handled() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        ev_tx.send(LinkEvent::Text { text: "boo".into() }).unwrap();
        ev_tx
            .send(LinkEvent::Image {
                jpeg: b"nope".to_vec(),
            })
            .unwrap();
        assert!(app.handle_events());
        assert_eq!(app.items()[0].label(), "PEER");
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Error);
        match &last.body {
            Body::Text(text) => assert!(text.contains("could not be decoded")),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn image_needs_a_peer_before_picking() {
        let (mut app, _rx) = test_app();
        assert!(!app.can_pick_image());
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Error);
        match &last.body {
            Body::Text(text) => assert!(text.contains("not linked")),
            _ => panic!("expected text"),
        }
        app.connected = Some("bob".into());
        assert!(app.can_pick_image());
        assert_eq!(app.items().len(), 1);
    }

    #[test]
    fn image_path_sends_and_adds_a_picture_row() {
        let (mut app, ev_tx, mut rx) = test_app_with_events();
        link_to(&mut app, &ev_tx, "bob", "123 456");
        let path = make_test_png(40, 30);
        assert!(app.send_image_path(&path).is_ok());
        let _ = fs::remove_file(&path);
        match rx.try_recv().unwrap() {
            Outgoing::Image(jpeg) => assert!(jpeg.len() > 50),
            other => panic!("unexpected outgoing: {other:?}"),
        }
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Mine);
        let caption = last.image_caption().unwrap();
        assert!(
            caption.starts_with("[IMAGE 40×30 PX · "),
            "caption: {caption}"
        );

        assert!(
            app.send_image_path(Path::new("/definitely/not/here.png"))
                .is_err()
        );
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Error);
        match &last.body {
            Body::Text(text) => assert!(text.contains("image not sent")),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn image_failure_when_the_radio_worker_is_gone() {
        let (mut app, rx) = test_app();
        drop(rx);
        app.connected = Some("bob".into());
        let path = make_test_png(24, 16);
        assert!(app.send_image_path(&path).is_err());
        let _ = fs::remove_file(&path);
        assert!(!app.items().iter().any(|item| item.kind == Kind::Mine));
        let last = app.items().last().unwrap();
        assert_eq!(last.kind, Kind::Error);
        match &last.body {
            Body::Text(text) => assert!(text.contains("radio worker is not running")),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn clear_chat_removes_rows_and_bumps_the_epoch() {
        let (mut app, _rx) = test_app();
        app.push_system("one");
        app.push_error("two");
        let epoch = app.chat_epoch();
        app.clear_chat();
        assert!(app.items().is_empty());
        assert_eq!(app.chat_epoch(), epoch + 1);
    }

    #[test]
    fn info_lists_device_link_security_and_counts() {
        let (mut app, ev_tx, _rx) = test_app_with_events();
        app.handle_events();
        let info = app.info();
        assert_eq!(info.device, "tester");
        assert_eq!(info.node_id, "123456789abcdef0");
        assert_eq!(info.adv_name, "nw-9abcdef0-tester");
        assert_eq!(info.link, "STARTING — NO PEER YET");
        assert_eq!(info.security, "NO OPEN CHAT");
        assert_eq!(info.radio, "starting Bluetooth...");
        let labels: Vec<&str> = info.rows().iter().map(|(label, _)| *label).collect();
        for wanted in [
            "DEVICE",
            "NODE ID",
            "ADVERTISEMENT",
            "LINK",
            "SECURITY",
            "RADIO",
            "MESSAGES",
            "IMAGES",
            "VERSION",
        ] {
            assert!(labels.contains(&wanted), "missing {wanted}");
        }
        link_to(&mut app, &ev_tx, "bob", "123 456");
        ev_tx
            .send(LinkEvent::Text {
                text: "hello".into(),
            })
            .unwrap();
        app.handle_events();
        app.submit("hi back");
        let info = app.info();
        assert_eq!(info.link, "LINKED TO BOB");
        assert_eq!(info.security, "ENCRYPTED · CODE 123 456");
        assert_eq!(info.radio, "linked with bob — encrypted");
        assert_eq!(info.messages, "1 SENT · 1 RECEIVED");
        assert_eq!(info.images, "0 SENT · 0 RECEIVED");
    }

    #[test]
    fn help_lists_desktop_controls_buttons_and_notes() {
        let help = help_content();
        let controls: Vec<&str> = help.controls.iter().map(|(key, _)| *key).collect();
        assert!(controls.contains(&"Enter"));
        assert!(controls.contains(&"Esc"));
        assert!(controls.contains(&"Ctrl+Q"));
        let buttons: Vec<&str> = help.buttons.iter().map(|(key, _)| *key).collect();
        for wanted in [
            "[ DEVICES ]",
            "[ SETTINGS ]",
            "[ IMG ]",
            "[ CLEAR ]",
            "[ INFO ]",
            "[ HELP ]",
        ] {
            assert!(buttons.contains(&wanted), "missing {wanted}");
        }
        assert!(help.notes.iter().any(|note| note.contains("memory only")));
        assert!(help.notes.iter().any(|note| note.contains("Drag")));
        assert!(help.notes.iter().any(|note| note.contains("encrypted")));
        assert!(
            help.notes
                .iter()
                .any(|note| note.contains("accept the request"))
        );
    }

    #[test]
    fn captions_and_labels_use_plain_text() {
        let item = ChatItem::image(Kind::Peer, "alice", vec![0; 3113], 112, 75);
        assert_eq!(item.label(), "ALICE");
        assert_eq!(
            item.image_caption().as_deref(),
            Some("[IMAGE 112×75 PX · 3.0 KB]")
        );
        assert_eq!(format_kb(900), "0.9 KB");
        assert_eq!(format_kb(12 * 1024 + 300), "12 KB");
        let sys = ChatItem::text(Kind::System, "", "hello");
        assert_eq!(sys.label(), "SYS");
        assert_eq!(sys.kind_class(), "sys");
        assert!(sys.image_caption().is_none());
    }

    #[test]
    fn device_detail_shows_short_id_and_signal() {
        let full = DeviceInfo {
            id: "x".into(),
            short: "1a2b3c4d".into(),
            name: "alice".into(),
            rssi: Some(-60),
        };
        assert_eq!(full.detail(), "nw-1a2b3c4d · -60 dBm");
        let bare = DeviceInfo {
            id: "x".into(),
            short: String::new(),
            name: "Nullwave device".into(),
            rssi: None,
        };
        assert_eq!(bare.detail(), "");
    }

    #[test]
    fn stop_scan_tells_the_radio_only_when_scanning() {
        let (mut app, mut rx) = test_app();
        app.stop_scan();
        assert!(rx.try_recv().is_err());
        app.start_scan();
        let _ = rx.try_recv().unwrap();
        app.stop_scan();
        assert!(!app.is_scanning());
        match rx.try_recv().unwrap() {
            Outgoing::StopScan => {}
            other => panic!("unexpected outgoing: {other:?}"),
        }
    }

    #[test]
    fn shutdown_tells_the_radio_worker() {
        let (mut app, mut rx) = test_app();
        app.shutdown();
        match rx.try_recv().unwrap() {
            Outgoing::Shutdown => {}
            other => panic!("unexpected outgoing: {other:?}"),
        }
    }
}
