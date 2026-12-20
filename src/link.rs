//! Messages between the desktop UI and the radio worker.

/// One Nullwave device seen by a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Platform identifier used to connect to this device. Not shown.
    pub id: String,
    /// Short advertisement id, e.g. `1a2b3c4d`. May be empty.
    pub short: String,
    /// Display name from the advertisement.
    pub name: String,
    /// Signal strength in dBm, when the radio reports it.
    pub rssi: Option<i32>,
}

impl DeviceInfo {
    /// Small line beside the device name: short id and signal strength.
    pub fn detail(&self) -> String {
        let mut parts = Vec::new();
        if !self.short.is_empty() {
            parts.push(format!("nw-{}", self.short));
        }
        if let Some(rssi) = self.rssi {
            parts.push(format!("{rssi} dBm"));
        }
        parts.join(" · ")
    }
}

/// Events from the radio worker to the UI.
#[derive(Debug, Clone)]
pub enum LinkEvent {
    /// One line for the status area, e.g. "idle — open DEVICES to find a peer".
    Status(String),
    /// The devices found by a scan, and whether a scan is running now.
    Devices {
        devices: Vec<DeviceInfo>,
        scanning: bool,
    },
    /// A scan could not start or stopped with an error.
    ScanFailed(String),
    /// Another device asks for a chat. `code` must match on both screens.
    Request {
        peer: String,
        code: String,
    },
    /// An incoming request ended before the user answered.
    RequestGone,
    /// An encrypted chat is open. `code` is the 6-digit check code.
    Connected {
        peer: String,
        code: String,
    },
    /// An open chat ended.
    Disconnected {
        reason: String,
    },
    /// A chat request was declined. `by_me` is true on the side that declined.
    Declined {
        peer: String,
        by_me: bool,
    },
    /// The link did not open (timeout, radio error, bad key).
    ConnectFailed {
        reason: String,
    },
    Text {
        text: String,
    },
    Image {
        jpeg: Vec<u8>,
    },
    /// A non-fatal note for the chat, e.g. a protocol error.
    Notice(String),
}

/// Commands from the UI to the radio worker.
#[derive(Debug)]
pub enum Outgoing {
    Text(String),
    /// Already compressed JPEG bytes.
    Image(Vec<u8>),
    /// Scan for nearby Nullwave devices for a short window.
    StartScan,
    /// Stop the running scan now (the user closed the device list).
    StopScan,
    /// Connect to a device from the scan list (platform device id).
    Connect {
        id: String,
    },
    /// Answer the pending incoming chat request.
    Respond {
        accept: bool,
    },
    Shutdown,
}
