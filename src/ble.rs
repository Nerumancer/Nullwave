//! Bluetooth Low Energy link.
//!
//! Nullwave keeps the radio quiet unless the user asks for something:
//!
//! * Idle: the app advertises its small GATT service at a slow interval so
//!   another device can find it. It does not scan.
//! * Device list: the user opens DEVICES and Nullwave scans for up to 8
//!   seconds. The list shows each Nullwave device it hears.
//! * Chat request: the user picks a device. Nullwave connects to it and sends
//!   a `Request` with its name and a fresh public key. The other device shows
//!   the request in its window. Nothing is shared until the user there
//!   accepts.
//! * Chat: both sides mix the two keys into session keys. Every text and
//!   image is encrypted before it is split into BLE packets. A small keepalive
//!   goes out every 10 seconds. When the chat ends, the scan and advertising
//!   state goes back to idle.
//!
//! The link logic is the same on Linux, macOS and Windows. The `webbluetooth`
//! crate uses BlueZ on Linux, Apple's CoreBluetooth on macOS and WinRT on
//! Windows (both scanning and
//! the advertising/GATT server side). Only the error hints differ.

use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio::time::timeout;
use webbluetooth::peripheral::{
    Advertising, AttError, Characteristic, Peripheral, PublishedCharacteristic, Request, Requests,
    Service,
};
use webbluetooth::prelude::*;
use webbluetooth::{
    Availability, Bluetooth, BluetoothDevice, Candidates, DeviceChooser, DeviceFilter,
    LeScanOptions, RequestDeviceOptions,
};

use crate::crypto::{self, Handshake, Session};
use crate::identity::{Identity, parse_adv_name};
use crate::link::{DeviceInfo, LinkEvent, Outgoing};
use crate::proto::{
    Assembler, Kind, MAX_PACKET, MAX_PLAIN_BYTES, MIN_PACKET, Message, PUBLIC_KEY_LEN, RX_UUID,
    SERVICE_UUID, TX_UUID, decline_payload, fragment, handshake_payload,
};

/// Slow advertising interval: about one short advertisement per second, so
/// other Bluetooth apps keep most of the radio time.
const ADV_MIN: Duration = Duration::from_millis(1000);
const ADV_MAX: Duration = Duration::from_millis(1200);
/// One device-list scan is limited to this window.
const SCAN_WINDOW: Duration = Duration::from_secs(8);
const IO_TIMEOUT: Duration = Duration::from_secs(15);
const HELLO_TIMEOUT: Duration = Duration::from_secs(12);
/// How long the acceptor has to click ACCEPT or DECLINE.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the requester waits for that answer (a little longer, so the
/// acceptor's timeout or decline arrives first).
const REPLY_TIMEOUT: Duration = Duration::from_secs(70);
/// Small traffic while a chat is open.
const HEARTBEAT: Duration = Duration::from_secs(10);
const PEER_TIMEOUT: Duration = Duration::from_secs(25);
/// Small pause between notifications so slower stacks do not drop them.
const NOTIFY_GAP: Duration = Duration::from_millis(10);

/// Shown when the local Bluetooth stack does not answer at all.
#[cfg(target_os = "linux")]
const RADIO_NO_ANSWER: &str =
    "Bluetooth is not answering (is bluetoothd running and an adapter present?)";
#[cfg(target_os = "macos")]
const RADIO_NO_ANSWER: &str =
    "Bluetooth is not answering (is Bluetooth turned on and allowed for Nullwave?)";
#[cfg(target_os = "windows")]
const RADIO_NO_ANSWER: &str = "Bluetooth is not answering (is Bluetooth turned on in Settings, and is a Bluetooth LE adapter present?)";
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
const RADIO_NO_ANSWER: &str =
    "Bluetooth is not answering (is a Bluetooth Low Energy adapter present?)";

/// Start the radio worker on its own thread.
pub fn spawn(
    identity: Identity,
    outgoing: mpsc::UnboundedReceiver<Outgoing>,
    events: mpsc::UnboundedSender<LinkEvent>,
) {
    let _ = std::thread::Builder::new()
        .name("nullwave-radio".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = events.send(LinkEvent::Status(format!("radio thread failed: {e}")));
                    return;
                }
            };
            runtime.block_on(run(identity, outgoing, events));
        });
}

fn send_status(events: &mpsc::UnboundedSender<LinkEvent>, text: impl Into<String>) {
    let _ = events.send(LinkEvent::Status(text.into()));
}

fn send_event(events: &mpsc::UnboundedSender<LinkEvent>, event: LinkEvent) {
    let _ = events.send(event);
}

enum SessionEnd {
    /// The user quit.
    Shutdown,
    /// An open chat ended. Tell the UI and go back to idle.
    Lost(String),
    /// A request or handshake ended before a chat opened (the peer left).
    Ended(String),
    /// The user (or the peer) declined the request.
    Declined { peer: String, by_me: bool },
    /// The link could not open.
    Failed(String),
}

enum ScanOutcome {
    Done,
    Shutdown,
    /// A peer connected to our GATT server while we were scanning.
    Incoming,
    /// The user picked a device and it answered.
    Picked(BluetoothDevice),
    RequestStreamEnded,
}

enum ReqItem {
    Subscribed,
    StreamEnded,
    Ignored,
}

/// Answer reads and early writes while waiting for something else. Only a
/// subscription to our TX notifications starts an incoming session.
fn classify_request(request: Option<Request>) -> ReqItem {
    match request {
        Some(Request::Subscribed { characteristic, .. }) if characteristic.as_str() == TX_UUID => {
            ReqItem::Subscribed
        }
        Some(Request::Read(read)) => {
            let _ = read.reject(AttError::ReadNotPermitted);
            ReqItem::Ignored
        }
        Some(Request::Write(write)) => {
            // Writes before the handshake are ignored.
            write.accept();
            ReqItem::Ignored
        }
        Some(_) => ReqItem::Ignored,
        None => ReqItem::StreamEnded,
    }
}

/// Picks the one device the user clicked in the device list.
struct PickChooser {
    target_id: String,
}

impl DeviceChooser for PickChooser {
    fn choose(&self, mut candidates: Candidates) -> BoxFuture<'static, Option<String>> {
        let target_id = self.target_id.clone();
        Box::pin(async move {
            let find = async move {
                while let Some(candidate) = candidates.next().await {
                    if candidate.id == target_id {
                        return Some(candidate.id);
                    }
                }
                None
            };
            match timeout(SCAN_WINDOW, find).await {
                Ok(found) => found,
                Err(_) => None,
            }
        })
    }
}

/// Turn one scan sighting into a device-list entry. Returns `None` for our
/// own advertisement.
fn device_info(sighting: &Candidate, identity: &Identity) -> Option<DeviceInfo> {
    let rssi = sighting.rssi();
    for name in [
        sighting.name.as_deref(),
        sighting.advertisement.local_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(announce) = parse_adv_name(name) {
            if announce.short == identity.short_id() {
                return None;
            }
            return Some(DeviceInfo {
                id: sighting.id.clone(),
                short: announce.short,
                name: announce.name,
                rssi,
            });
        }
    }
    // The scan is filtered by our service UUID, so this is a Nullwave device
    // whose advertisement name did not come through. Show it anyway, so a
    // stack that hides the name does not hide the device.
    let name = sighting
        .name
        .clone()
        .or_else(|| sighting.advertisement.local_name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Nullwave device".into());
    Some(DeviceInfo {
        id: sighting.id.clone(),
        short: String::new(),
        name: crate::proto::sanitize_username(&name),
        rssi,
    })
}

async fn run(
    identity: Identity,
    mut outgoing: mpsc::UnboundedReceiver<Outgoing>,
    events: mpsc::UnboundedSender<LinkEvent>,
) {
    send_status(&events, "starting Bluetooth...");

    let bluetooth = Bluetooth::new();
    let filter = match DeviceFilter::new().service(SERVICE_UUID) {
        Ok(filter) => filter,
        Err(e) => {
            send_status(&events, format!("bad service filter: {e}"));
            return;
        }
    };

    'radio: loop {
        // Wait until a usable radio is present.
        match timeout(Duration::from_secs(6), bluetooth.availability()).await {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => {
                send_status(
                    &events,
                    format!("Bluetooth unavailable: {}", describe_availability(reason)),
                );
                if wait_or_note_scan(Duration::from_secs(3), &mut outgoing, &events).await {
                    return;
                }
                continue;
            }
            Err(_) => {
                send_status(&events, RADIO_NO_ANSWER);
                if wait_or_note_scan(Duration::from_secs(3), &mut outgoing, &events).await {
                    return;
                }
                continue;
            }
        }

        // Publish our own GATT service. If that fails (for example BlueZ or
        // CoreBluetooth refuses the peripheral role), do not stop: we can
        // still scan and connect to a device the user picks.
        let (peripheral, mut requests) = Peripheral::new();
        let mut tx_char: Option<PublishedCharacteristic> = None;
        let mut advertising: Option<Advertising> = None;
        let mut setup_problem: Option<String> = None;

        let service = (|| -> webbluetooth::Result<Service> {
            Ok(Service::new(SERVICE_UUID)?
                .characteristic(Characteristic::new(RX_UUID)?.write())
                .characteristic(Characteristic::new(TX_UUID)?.notify()))
        })();
        let adv = (|| -> webbluetooth::Result<Advertising> {
            // Apple has no advertising interval; the crate ignores this
            // preference there and advertises while the app is in front.
            Ok(Advertising::new()
                .local_name(identity.adv_name())
                .service(SERVICE_UUID)?
                .interval(ADV_MIN, ADV_MAX)?)
        })();
        match (service, adv) {
            (Ok(service), Ok(adv)) => match peripheral.publish(service).await {
                Ok(published) => match published.characteristic(TX_UUID) {
                    Some(characteristic) => {
                        tx_char = Some(characteristic);
                        advertising = Some(adv);
                    }
                    None => {
                        setup_problem = Some("TX characteristic missing after publish".into());
                    }
                },
                Err(e) => {
                    setup_problem = Some(format!(
                        "GATT server unavailable: {}",
                        radio_hint(&e.to_string())
                    ));
                }
            },
            (Err(e), _) | (_, Err(e)) => {
                setup_problem = Some(format!("GATT setup failed: {e}"));
            }
        }

        'idle: loop {
            // Advertise slowly so others can find us, and so the radio stays
            // mostly free for headphones and other Bluetooth apps.
            let mut discoverable = false;
            if let (Some(_), Some(adv)) = (tx_char.as_ref(), advertising.as_ref()) {
                if !peripheral.is_advertising() {
                    match peripheral.start_advertising(adv.clone()).await {
                        Ok(()) => {}
                        Err(e) => {
                            setup_problem = Some(format!(
                                "advertising unavailable: {}",
                                radio_hint(&e.to_string())
                            ));
                        }
                    }
                }
                discoverable = peripheral.is_advertising();
            }
            match (&setup_problem, discoverable) {
                (_, true) => send_status(&events, "idle — open DEVICES to find a peer"),
                (Some(problem), false) => send_status(
                    &events,
                    format!("{problem} — you can still find a peer with DEVICES"),
                ),
                (None, false) => send_status(&events, "idle — open DEVICES to find a peer"),
            }

            // While idle we only wait for commands and for an incoming
            // request. No scan runs here.
            let run_scan = tokio::select! {
                cmd = outgoing.recv() => {
                    match cmd {
                        None | Some(Outgoing::Shutdown) => return,
                        Some(Outgoing::StartScan) => true,
                        // Nothing to send to, and no request to answer.
                        Some(_) => false,
                    }
                }
                request = requests.next() => {
                    match classify_request(request) {
                        ReqItem::Subscribed if tx_char.is_some() => {
                            peripheral.stop_advertising();
                            let tx = tx_char.as_ref().expect("checked above");
                            if serve_session(tx, &mut requests, &mut outgoing, &events, &identity).await {
                                return;
                            }
                            if drain_outgoing(&mut outgoing) {
                                return;
                            }
                        }
                        ReqItem::Subscribed => {}
                        ReqItem::Ignored => {}
                        ReqItem::StreamEnded => {
                            send_status(&events, "GATT request stream ended — restarting radio");
                            continue 'radio;
                        }
                    }
                    false
                }
            };
            if !run_scan {
                continue 'idle;
            }

            match scan_for_devices(
                &bluetooth,
                &filter,
                &mut requests,
                &mut outgoing,
                &events,
                &identity,
            )
            .await
            {
                ScanOutcome::Done => {}
                ScanOutcome::Shutdown => return,
                ScanOutcome::RequestStreamEnded => {
                    send_status(&events, "GATT request stream ended — restarting radio");
                    continue 'radio;
                }
                ScanOutcome::Incoming => {
                    if let Some(tx) = tx_char.as_ref() {
                        peripheral.stop_advertising();
                        if serve_session(tx, &mut requests, &mut outgoing, &events, &identity).await
                        {
                            return;
                        }
                    }
                    if drain_outgoing(&mut outgoing) {
                        return;
                    }
                }
                ScanOutcome::Picked(device) => {
                    peripheral.stop_advertising();
                    let mut assembler = Assembler::new();
                    let end =
                        client_session(device, &mut outgoing, &events, &identity, &mut assembler)
                            .await;
                    match end {
                        SessionEnd::Shutdown => return,
                        SessionEnd::Lost(reason) => {
                            send_event(&events, LinkEvent::Disconnected { reason });
                        }
                        SessionEnd::Declined { peer, by_me } => {
                            send_event(&events, LinkEvent::Declined { peer, by_me });
                        }
                        SessionEnd::Ended(reason) | SessionEnd::Failed(reason) => {
                            send_event(&events, LinkEvent::ConnectFailed { reason });
                        }
                    }
                    if drain_outgoing(&mut outgoing) {
                        return;
                    }
                }
            }
        }
    }
}

/// Run the advertising side of one incoming request and chat. Returns true
/// when the user quit.
async fn serve_session(
    tx: &PublishedCharacteristic,
    requests: &mut Requests,
    outgoing: &mut mpsc::UnboundedReceiver<Outgoing>,
    events: &mpsc::UnboundedSender<LinkEvent>,
    identity: &Identity,
) -> bool {
    let mut assembler = Assembler::new();
    let end = server_session(tx, requests, outgoing, events, identity, &mut assembler).await;
    match end {
        SessionEnd::Shutdown => true,
        SessionEnd::Lost(reason) => {
            send_event(events, LinkEvent::Disconnected { reason });
            false
        }
        SessionEnd::Ended(_) => {
            send_event(events, LinkEvent::RequestGone);
            false
        }
        SessionEnd::Declined { peer, by_me } => {
            send_event(events, LinkEvent::Declined { peer, by_me });
            false
        }
        SessionEnd::Failed(reason) => {
            send_event(events, LinkEvent::RequestGone);
            send_event(events, LinkEvent::ConnectFailed { reason });
            false
        }
    }
}

/// One scan window. When the user picks a device, the scan stops and a short
/// connect request looks for that same device again.
async fn scan_for_devices(
    bluetooth: &Bluetooth,
    filter: &DeviceFilter,
    requests: &mut Requests,
    outgoing: &mut mpsc::UnboundedReceiver<Outgoing>,
    events: &mpsc::UnboundedSender<LinkEvent>,
    identity: &Identity,
) -> ScanOutcome {
    let scan_options = LeScanOptions::new()
        .filter(filter.clone())
        .keep_repeated_devices(true);
    let mut scan = match bluetooth.request_le_scan(scan_options).await {
        Ok(scan) => scan,
        Err(e) => {
            send_event(
                events,
                LinkEvent::ScanFailed(format!(
                    "could not start a scan: {}",
                    radio_hint(&e.to_string())
                )),
            );
            return ScanOutcome::Done;
        }
    };
    send_event(
        events,
        LinkEvent::Devices {
            devices: Vec::new(),
            scanning: true,
        },
    );

    let mut seen: Vec<DeviceInfo> = Vec::new();
    let mut chosen: Option<String> = None;
    let mut shutdown = false;
    let deadline = tokio::time::sleep(SCAN_WINDOW);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            cmd = outgoing.recv() => {
                match cmd {
                    None | Some(Outgoing::Shutdown) => {
                        shutdown = true;
                        break;
                    }
                    Some(Outgoing::StopScan) => break,
                    Some(Outgoing::Connect { id }) => {
                        chosen = Some(id);
                        break;
                    }
                    Some(_) => {}
                }
            }
            request = requests.next() => {
                match classify_request(request) {
                    ReqItem::Subscribed => {
                        send_event(events, LinkEvent::Devices { devices: seen.clone(), scanning: false });
                        return ScanOutcome::Incoming;
                    }
                    ReqItem::StreamEnded => {
                        send_event(events, LinkEvent::Devices { devices: seen.clone(), scanning: false });
                        return ScanOutcome::RequestStreamEnded;
                    }
                    ReqItem::Ignored => {}
                }
            }
            sighting = scan.next() => {
                match sighting {
                    Some(sighting) => {
                        if let Some(info) = device_info(&sighting, identity) {
                            let mut changed = false;
                            match seen.iter_mut().find(|known| known.id == info.id) {
                                Some(known) => {
                                    if known.rssi != info.rssi || known.name != info.name || known.short != info.short {
                                        *known = info;
                                        changed = true;
                                    }
                                }
                                None => {
                                    seen.push(info);
                                    changed = true;
                                }
                            }
                            if changed {
                                send_event(
                                    events,
                                    LinkEvent::Devices {
                                        devices: seen.clone(),
                                        scanning: true,
                                    },
                                );
                            }
                        }
                    }
                    None => break,
                }
            }
        }
    }
    scan.stop();
    send_event(
        events,
        LinkEvent::Devices {
            devices: seen.clone(),
            scanning: false,
        },
    );
    if shutdown {
        return ScanOutcome::Shutdown;
    }
    let Some(target_id) = chosen else {
        return ScanOutcome::Done;
    };

    // Ask the platform to hand us the device the user picked. The chooser
    // waits up to one scan window for that device to answer, then gives up.
    send_status(events, "connecting to the selected device...");
    let chooser = PickChooser { target_id };
    let options = RequestDeviceOptions::new().filter(filter.clone());
    let find = bluetooth.request_device_with(options, &chooser);
    tokio::pin!(find);
    let mut shutdown = false;
    let result = loop {
        tokio::select! {
            result = &mut find => break Some(result),
            cmd = outgoing.recv() => {
                match cmd {
                    None | Some(Outgoing::Shutdown) => {
                        shutdown = true;
                        break None;
                    }
                    Some(_) => {}
                }
            }
            request = requests.next() => {
                match classify_request(request) {
                    ReqItem::Subscribed => {
                        send_event(events, LinkEvent::Devices { devices: seen.clone(), scanning: false });
                        return ScanOutcome::Incoming;
                    }
                    ReqItem::StreamEnded => {
                        send_event(events, LinkEvent::Devices { devices: seen.clone(), scanning: false });
                        return ScanOutcome::RequestStreamEnded;
                    }
                    ReqItem::Ignored => {}
                }
            }
        }
    };
    if shutdown {
        return ScanOutcome::Shutdown;
    }
    match result {
        Some(Ok(device)) => ScanOutcome::Picked(device),
        Some(Err(e)) => {
            send_event(
                events,
                LinkEvent::ConnectFailed {
                    reason: connect_problem(&e),
                },
            );
            ScanOutcome::Done
        }
        None => ScanOutcome::Done,
    }
}

fn connect_problem(error: &webbluetooth::Error) -> String {
    let text = error.to_string();
    let lower = text.to_ascii_lowercase();
    if lower.contains("not found") || lower.contains("notfound") || lower.contains("canceled") {
        return "the device did not answer. is Nullwave open on it and in range?".into();
    }
    format!("could not connect: {}", radio_hint(&text))
}

/// The advertising side: wait for a Request, ask the user, then chat.
async fn server_session(
    tx_char: &PublishedCharacteristic,
    requests: &mut Requests,
    outgoing: &mut mpsc::UnboundedReceiver<Outgoing>,
    events: &mpsc::UnboundedSender<LinkEvent>,
    identity: &Identity,
    assembler: &mut Assembler,
) -> SessionEnd {
    // The connecting side must say who it is and send a public key.
    let request = match timeout(
        HELLO_TIMEOUT,
        wait_for_request(requests, outgoing, events, assembler),
    )
    .await
    {
        Ok(WaitRequest::Request {
            username,
            max_packet,
            public_key,
        }) => (username, max_packet, public_key),
        Ok(WaitRequest::Shutdown) => return SessionEnd::Shutdown,
        Ok(WaitRequest::Closed(reason)) => return SessionEnd::Ended(reason),
        Err(_) => {
            return SessionEnd::Ended("the other device did not send a request in time".into());
        }
    };
    let (peer_name, peer_reported_limit, peer_public) = request;
    // The connecting side tells us the ATT payload size. Both directions of a
    // BLE connection share the same MTU, so we use it for notifications too.
    let peer_limit = (peer_reported_limit as usize).clamp(MIN_PACKET, MAX_PACKET);

    let handshake = match Handshake::new() {
        Ok(handshake) => handshake,
        Err(e) => return SessionEnd::Failed(e),
    };
    let code = crypto::safety_code(
        &peer_public,
        &handshake.public_key(),
        &peer_name,
        &identity.username,
    );
    send_event(
        events,
        LinkEvent::Request {
            peer: peer_name.clone(),
            code,
        },
    );

    let answer = match timeout(ANSWER_TIMEOUT, wait_for_answer(requests, outgoing)).await {
        Ok(answer) => answer,
        Err(_) => Answer::Closed("no answer in time".into()),
    };
    let mut msg_id = 0u8;
    match answer {
        Answer::Accept => {}
        Answer::Decline => {
            let payload = decline_payload(&identity.username);
            let _ = notify_message(
                tx_char,
                Kind::Decline,
                &mut msg_id,
                &payload,
                peer_limit,
                false,
            )
            .await;
            return SessionEnd::Declined {
                peer: peer_name,
                by_me: true,
            };
        }
        Answer::Shutdown => return SessionEnd::Shutdown,
        Answer::Closed(reason) => {
            if reason == "no answer in time" {
                let payload = decline_payload(&identity.username);
                let _ = notify_message(
                    tx_char,
                    Kind::Decline,
                    &mut msg_id,
                    &payload,
                    peer_limit,
                    false,
                )
                .await;
            }
            return SessionEnd::Ended(reason);
        }
    }

    // Send our name and public key, then mix both keys into the chat keys.
    let accept = handshake_payload(
        &identity.username,
        peer_limit as u16,
        &handshake.public_key(),
    );
    if let Err(e) = notify_message(
        tx_char,
        Kind::Accept,
        &mut msg_id,
        &accept,
        peer_limit,
        false,
    )
    .await
    {
        return SessionEnd::Failed(format!("sending accept failed: {e}"));
    }
    let mut session = match handshake.finish(peer_public, &peer_name, &identity.username, false) {
        Ok(session) => session,
        Err(e) => return SessionEnd::Failed(e),
    };
    send_event(
        events,
        LinkEvent::Connected {
            peer: peer_name,
            code: session.code().to_string(),
        },
    );

    let mut last_rx = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            cmd = outgoing.recv() => {
                match cmd {
                    None | Some(Outgoing::Shutdown) => return SessionEnd::Shutdown,
                    Some(Outgoing::Text(text)) => {
                        let plain = text.into_bytes();
                        if plain.len() > MAX_PLAIN_BYTES {
                            send_event(events, LinkEvent::Notice("text is too long to send".into()));
                            continue;
                        }
                        let sealed = match session.seal(&plain) {
                            Ok(sealed) => sealed,
                            Err(e) => {
                                send_event(events, LinkEvent::Notice(format!("not sent: {e}")));
                                continue;
                            }
                        };
                        if let Err(e) = notify_message(tx_char, Kind::Text, &mut msg_id, &sealed, peer_limit, true).await {
                            return SessionEnd::Lost(format!("send failed: {e}"));
                        }
                    }
                    Some(Outgoing::Image(jpeg)) => {
                        if jpeg.len() > MAX_PLAIN_BYTES {
                            send_event(events, LinkEvent::Notice("image is too large to send".into()));
                            continue;
                        }
                        let sealed = match session.seal(&jpeg) {
                            Ok(sealed) => sealed,
                            Err(e) => {
                                send_event(events, LinkEvent::Notice(format!("image not sent: {e}")));
                                continue;
                            }
                        };
                        if let Err(e) = notify_message(tx_char, Kind::Image, &mut msg_id, &sealed, peer_limit, true).await {
                            return SessionEnd::Lost(format!("send failed: {e}"));
                        }
                    }
                    Some(_) => {}
                }
            }
            request = requests.next() => {
                match request {
                    Some(Request::Write(write)) => {
                        for w in write.writes() {
                            if w.characteristic.as_str() != RX_UUID {
                                continue;
                            }
                            match assembler.push(&w.value) {
                                Ok(Some(message)) => {
                                    if let Some(end) = open_incoming(message, &mut session, events) {
                                        return end;
                                    }
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    assembler.reset();
                                    send_event(events, LinkEvent::Notice(format!("protocol: {e}")));
                                }
                            }
                        }
                        write.accept();
                        last_rx = Instant::now();
                    }
                    Some(Request::Unsubscribed { .. }) => {
                        return SessionEnd::Lost("peer disconnected".into());
                    }
                    Some(Request::Read(read)) => {
                        let _ = read.reject(AttError::ReadNotPermitted);
                    }
                    Some(_) => {}
                    None => return SessionEnd::Lost("link closed".into()),
                }
            }
            _ = tick.tick() => {
                if last_rx.elapsed() > PEER_TIMEOUT {
                    return SessionEnd::Lost("peer stopped answering".into());
                }
            }
        }
    }
}

enum WaitRequest {
    Request {
        username: String,
        max_packet: u16,
        public_key: [u8; PUBLIC_KEY_LEN],
    },
    Shutdown,
    Closed(String),
}

async fn wait_for_request(
    requests: &mut Requests,
    outgoing: &mut mpsc::UnboundedReceiver<Outgoing>,
    events: &mpsc::UnboundedSender<LinkEvent>,
    assembler: &mut Assembler,
) -> WaitRequest {
    loop {
        tokio::select! {
            cmd = outgoing.recv() => {
                if matches!(cmd, None | Some(Outgoing::Shutdown)) {
                    return WaitRequest::Shutdown;
                }
            }
            request = requests.next() => {
                match request {
                    Some(Request::Write(write)) => {
                        let mut found = None;
                        for w in write.writes() {
                            if w.characteristic.as_str() != RX_UUID {
                                continue;
                            }
                            match assembler.push(&w.value) {
                                Ok(Some(Message::Request { username, max_packet, public_key })) => {
                                    found = Some((username, max_packet, public_key));
                                }
                                Ok(Some(_)) | Ok(None) => {}
                                Err(e) => {
                                    assembler.reset();
                                    send_event(events, LinkEvent::Notice(format!("protocol: {e}")));
                                }
                            }
                        }
                        write.accept();
                        if let Some((username, max_packet, public_key)) = found {
                            return WaitRequest::Request { username, max_packet, public_key };
                        }
                    }
                    Some(Request::Unsubscribed { .. }) => {
                        return WaitRequest::Closed("the other device left".into());
                    }
                    Some(Request::Read(read)) => {
                        let _ = read.reject(AttError::ReadNotPermitted);
                    }
                    Some(_) => {}
                    None => return WaitRequest::Closed("link closed".into()),
                }
            }
        }
    }
}

enum Answer {
    Accept,
    Decline,
    Shutdown,
    Closed(String),
}

/// Wait for the user to click ACCEPT or DECLINE in the window.
async fn wait_for_answer(
    requests: &mut Requests,
    outgoing: &mut mpsc::UnboundedReceiver<Outgoing>,
) -> Answer {
    loop {
        tokio::select! {
            cmd = outgoing.recv() => {
                match cmd {
                    None | Some(Outgoing::Shutdown) => return Answer::Shutdown,
                    Some(Outgoing::Respond { accept: true }) => return Answer::Accept,
                    Some(Outgoing::Respond { accept: false }) => return Answer::Decline,
                    Some(_) => {}
                }
            }
            request = requests.next() => {
                match request {
                    Some(Request::Write(write)) => write.accept(),
                    Some(Request::Unsubscribed { .. }) => {
                        return Answer::Closed("the other device left".into());
                    }
                    Some(Request::Read(read)) => {
                        let _ = read.reject(AttError::ReadNotPermitted);
                    }
                    Some(_) => {}
                    None => return Answer::Closed("link closed".into()),
                }
            }
        }
    }
}

/// The device that opened the connection and sent the chat request.
async fn client_session(
    device: BluetoothDevice,
    outgoing: &mut mpsc::UnboundedReceiver<Outgoing>,
    events: &mpsc::UnboundedSender<LinkEvent>,
    identity: &Identity,
    assembler: &mut Assembler,
) -> SessionEnd {
    let gatt = device.gatt();
    match timeout(IO_TIMEOUT, gatt.connect()).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return SessionEnd::Failed(format!("connect: {e}")),
        Err(_) => return SessionEnd::Failed("connect timed out".into()),
    }

    let setup = async {
        let service = gatt.get_primary_service(SERVICE_UUID).await?;
        let rx = service.get_characteristic(RX_UUID).await?;
        let tx = service.get_characteristic(TX_UUID).await?;
        let write_max = rx.max_write_length(true)?;
        let notifications = tx.start_notifications().await?;
        Ok::<_, webbluetooth::Error>((rx, write_max, notifications))
    };
    let (rx, write_max, notifications) = match timeout(IO_TIMEOUT, setup).await {
        Ok(Ok(parts)) => parts,
        Ok(Err(e)) => {
            gatt.disconnect();
            return SessionEnd::Failed(format!("service setup: {e}"));
        }
        Err(_) => {
            gatt.disconnect();
            return SessionEnd::Failed("service setup timed out".into());
        }
    };

    let limit = write_max.clamp(MIN_PACKET, MAX_PACKET);
    tokio::pin!(notifications);
    let disconnects = device.watch_disconnect();
    tokio::pin!(disconnects);
    let mut next_id = 0u8;

    // Send the chat request with our name, write limit and public key.
    let handshake = match Handshake::new() {
        Ok(handshake) => handshake,
        Err(e) => {
            gatt.disconnect();
            return SessionEnd::Failed(e);
        }
    };
    let request = handshake_payload(&identity.username, limit as u16, &handshake.public_key());
    if let Err(e) = write_message(&rx, Kind::Request, &mut next_id, &request, limit).await {
        gatt.disconnect();
        return SessionEnd::Failed(format!("sending request failed: {e}"));
    }

    // Wait until the other user accepts or declines in their window.
    let wake = async {
        loop {
            tokio::select! {
                cmd = outgoing.recv() => {
                    if matches!(cmd, None | Some(Outgoing::Shutdown)) {
                        return Reply::Shutdown;
                    }
                }
                value = notifications.next() => {
                    match value {
                        Some(value) => match assembler.push(&value) {
                            Ok(Some(Message::Accept { username, public_key, .. })) => {
                                return Reply::Accepted { username, public_key };
                            }
                            Ok(Some(Message::Decline { username })) => {
                                return Reply::Declined { username };
                            }
                            Ok(Some(_)) | Ok(None) => {}
                            Err(e) => {
                                assembler.reset();
                                send_event(events, LinkEvent::Notice(format!("protocol: {e}")));
                            }
                        },
                        None => return Reply::Closed("peer disconnected".into()),
                    }
                }
                _ = disconnects.next() => return Reply::Closed("peer disconnected".into()),
            }
        }
    };
    let (peer_name, peer_public) = match timeout(REPLY_TIMEOUT, wake).await {
        Ok(Reply::Accepted {
            username,
            public_key,
        }) => (username, public_key),
        Ok(Reply::Declined { username }) => {
            gatt.disconnect();
            return SessionEnd::Declined {
                peer: username,
                by_me: false,
            };
        }
        Ok(Reply::Shutdown) => {
            gatt.disconnect();
            return SessionEnd::Shutdown;
        }
        Ok(Reply::Closed(reason)) => {
            gatt.disconnect();
            return SessionEnd::Failed(reason);
        }
        Err(_) => {
            gatt.disconnect();
            return SessionEnd::Failed(
                "the other device did not answer. is someone there to accept?".into(),
            );
        }
    };

    let mut session = match handshake.finish(peer_public, &identity.username, &peer_name, true) {
        Ok(session) => session,
        Err(e) => {
            gatt.disconnect();
            return SessionEnd::Failed(e);
        }
    };
    send_event(
        events,
        LinkEvent::Connected {
            peer: peer_name,
            code: session.code().to_string(),
        },
    );

    let mut last_tx = Instant::now();
    let mut tick = tokio::time::interval(HEARTBEAT);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            cmd = outgoing.recv() => {
                match cmd {
                    None | Some(Outgoing::Shutdown) => {
                        gatt.disconnect();
                        return SessionEnd::Shutdown;
                    }
                    Some(Outgoing::Text(text)) => {
                        let plain = text.into_bytes();
                        if plain.len() > MAX_PLAIN_BYTES {
                            send_event(events, LinkEvent::Notice("text is too long to send".into()));
                            continue;
                        }
                        let sealed = match session.seal(&plain) {
                            Ok(sealed) => sealed,
                            Err(e) => {
                                send_event(events, LinkEvent::Notice(format!("not sent: {e}")));
                                continue;
                            }
                        };
                        if let Err(e) = write_message(&rx, Kind::Text, &mut next_id, &sealed, limit).await {
                            gatt.disconnect();
                            return SessionEnd::Lost(format!("send failed: {e}"));
                        }
                        last_tx = Instant::now();
                    }
                    Some(Outgoing::Image(jpeg)) => {
                        if jpeg.len() > MAX_PLAIN_BYTES {
                            send_event(events, LinkEvent::Notice("image is too large to send".into()));
                            continue;
                        }
                        let sealed = match session.seal(&jpeg) {
                            Ok(sealed) => sealed,
                            Err(e) => {
                                send_event(events, LinkEvent::Notice(format!("image not sent: {e}")));
                                continue;
                            }
                        };
                        if let Err(e) = write_message(&rx, Kind::Image, &mut next_id, &sealed, limit).await {
                            gatt.disconnect();
                            return SessionEnd::Lost(format!("send failed: {e}"));
                        }
                        last_tx = Instant::now();
                    }
                    Some(_) => {}
                }
            }
            value = notifications.next() => {
                match value {
                    Some(value) => match assembler.push(&value) {
                        Ok(Some(message)) => {
                            if let Some(end) = open_incoming(message, &mut session, events) {
                                gatt.disconnect();
                                return end;
                            }
                        }
                        Ok(None) => {}
                        Err(e) => {
                            assembler.reset();
                            send_event(events, LinkEvent::Notice(format!("protocol: {e}")));
                        }
                    },
                    None => {
                        gatt.disconnect();
                        return SessionEnd::Lost("peer disconnected".into());
                    }
                }
            }
            _ = disconnects.next() => {
                gatt.disconnect();
                return SessionEnd::Lost("peer disconnected".into());
            }
            _ = tick.tick() => {
                if last_tx.elapsed() >= HEARTBEAT {
                    // A tiny keepalive lets the other side notice a dead link.
                    if let Err(e) = write_message(&rx, Kind::Ping, &mut next_id, &[], limit).await {
                        gatt.disconnect();
                        return SessionEnd::Lost(format!("heartbeat failed: {e}"));
                    }
                    last_tx = Instant::now();
                }
            }
        }
    }
}

enum Reply {
    Accepted {
        username: String,
        public_key: [u8; PUBLIC_KEY_LEN],
    },
    Declined {
        username: String,
    },
    Shutdown,
    Closed(String),
}

/// Open one incoming encrypted message. Returns `Some(end)` when the chat must
/// stop because the message did not pass the security check.
fn open_incoming(
    message: Message,
    session: &mut Session,
    events: &mpsc::UnboundedSender<LinkEvent>,
) -> Option<SessionEnd> {
    match message {
        Message::Text(sealed) => match session.open(&sealed) {
            Ok(plain) => match String::from_utf8(plain) {
                Ok(text) => {
                    send_event(events, LinkEvent::Text { text });
                    None
                }
                Err(_) => Some(SessionEnd::Lost(
                    "a message failed the security check".into(),
                )),
            },
            Err(e) => Some(SessionEnd::Lost(e)),
        },
        Message::Image(sealed) => match session.open(&sealed) {
            Ok(jpeg) => {
                send_event(events, LinkEvent::Image { jpeg });
                None
            }
            Err(e) => Some(SessionEnd::Lost(e)),
        },
        // Pings, late handshake messages and anything else carry no chat data.
        Message::Ping
        | Message::Request { .. }
        | Message::Accept { .. }
        | Message::Decline { .. } => None,
    }
}

async fn write_message(
    rx: &RemoteGattCharacteristic,
    kind: Kind,
    msg_id: &mut u8,
    payload: &[u8],
    max_packet: usize,
) -> webbluetooth::Result<()> {
    let packets = fragment(kind, *msg_id, payload, max_packet);
    *msg_id = msg_id.wrapping_add(1);
    for packet in packets {
        rx.write_value_with_response(&packet).await?;
    }
    Ok(())
}

async fn notify_message(
    tx: &PublishedCharacteristic,
    kind: Kind,
    msg_id: &mut u8,
    payload: &[u8],
    max_packet: usize,
    pace: bool,
) -> Result<(), String> {
    let packets = fragment(kind, *msg_id, payload, max_packet);
    *msg_id = msg_id.wrapping_add(1);
    let count = packets.len();
    for (index, packet) in packets.into_iter().enumerate() {
        tx.notify(&packet).await.map_err(|e| e.to_string())?;
        if pace && index + 1 < count {
            tokio::time::sleep(NOTIFY_GAP).await;
        }
    }
    Ok(())
}

/// Wait while the radio is not ready yet. A scan request gets a short note so
/// the device list does not spin; other commands are ignored. Returns `true`
/// on shutdown.
async fn wait_or_note_scan(
    duration: Duration,
    outgoing: &mut mpsc::UnboundedReceiver<Outgoing>,
    events: &mpsc::UnboundedSender<LinkEvent>,
) -> bool {
    let deadline = tokio::time::Instant::now() + duration;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return false,
            cmd = outgoing.recv() => {
                match cmd {
                    None | Some(Outgoing::Shutdown) => return true,
                    Some(Outgoing::StartScan) => send_event(
                        events,
                        LinkEvent::ScanFailed(
                            "Bluetooth is not ready yet. check INFO or run nullwave --check, then scan again."
                                .into(),
                        ),
                    ),
                    Some(_) => {}
                }
            }
        }
    }
}

/// Drop stale commands from an ended chat so they never reach the next one.
fn drain_outgoing(outgoing: &mut mpsc::UnboundedReceiver<Outgoing>) -> bool {
    let mut shutdown = false;
    while let Ok(cmd) = outgoing.try_recv() {
        if matches!(cmd, Outgoing::Shutdown) {
            shutdown = true;
        }
    }
    shutdown
}

fn describe_availability(reason: Availability) -> &'static str {
    match reason {
        Availability::PoweredOff => "Bluetooth is turned off",
        Availability::Unauthorized => "Bluetooth permission was denied",
        Availability::Unsupported => "this machine has no Bluetooth Low Energy adapter",
        Availability::Resetting => "the adapter is resetting",
        Availability::Unknown => "the adapter state is unknown",
    }
}

/// Linux: add a short, distro-friendly hint to common BlueZ error messages.
#[cfg(target_os = "linux")]
fn radio_hint(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("accessdenied")
        || lower.contains("notauthorized")
        || lower.contains("not authorized")
        || lower.contains("notpermitted")
        || lower.contains("not permitted")
    {
        return format!(
            "{message} (BlueZ refused it; check that bluetoothd is running and `nullwave --check` passes)"
        );
    }
    if lower.contains("advertis") || lower.contains("invalid parameters") {
        return format!(
            "{message} (advertising was rejected; on Fedora run `nullwave --check` and keep bluez updated)"
        );
    }
    message.to_string()
}

/// macOS: point at the Bluetooth privacy switch when CoreBluetooth denies
/// access. Apple has no advertising interval and no BlueZ-style setup errors.
#[cfg(target_os = "macos")]
fn radio_hint(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("unauthorized")
        || lower.contains("not authorized")
        || lower.contains("denied")
        || lower.contains("permission")
    {
        return format!(
            "{message} (allow Bluetooth for Nullwave in System Settings → Privacy & Security → Bluetooth)"
        );
    }
    message.to_string()
}

/// Windows: point at the Bluetooth switch and the WinRT error wording.
/// Windows has no BlueZ or `nullwave --check` radio test.
#[cfg(target_os = "windows")]
fn radio_hint(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("access is denied")
        || lower.contains("access denied")
        || lower.contains("not authorized")
        || lower.contains("disabled")
        || lower.contains("consent")
    {
        return format!(
            "{message} (turn Bluetooth on in Settings → Bluetooth & devices, then try again)"
        );
    }
    if lower.contains("not supported") || lower.contains("unsupported") {
        return format!("{message} (this Bluetooth adapter does not support Bluetooth Low Energy)");
    }
    message.to_string()
}

/// Other systems have no platform-specific radio hints.
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn radio_hint(message: &str) -> String {
    message.to_string()
}
