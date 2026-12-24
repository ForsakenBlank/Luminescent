//! Hosting: Luminescent only ever hosts. It shows this computer's address and a 6 digit code, Atlas connects,
//! compares both sides and shows every change in both directions before anything is written.
//!
//! The host listens on an "atlas-sync" thread of its own and answers one request per connection, one at a time,
//! as Python's does. Reading and writing the notes happens where the app keeps them ([`Local`]), and the store
//! is shared with the module behind a mutex that is never held while the app is asked for anything.

use std::collections::HashSet;
use std::io::{self, Read};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::SyncError;
use crate::records::{self, PROTOCOL, truthy};
use crate::store::{Applied, Store};
use crate::wire::{self, ERROR, Key, SEALED};

/// After this many wrong codes hosting stops, so a code can not be guessed.
const MAX_WRONG: u32 = 10;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(300);
/// A device that has not shown the code yet has this long for a whole request of at most this size. Requests are
/// answered one at a time, so whoever connects and says nothing keeps Atlas waiting.
const STRANGER_TIMEOUT: Duration = Duration::from_secs(10);
const STRANGER_FRAME: usize = 64 * 1024;

/// What the app has for a sync: its notes (raw, as in `notes.json`), the activity log's lines and the theme it
/// sends (`None` when Send my theme to Atlas is off).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Snapshot {
    pub notes: Vec<Value>,
    pub activity: Vec<Value>,
    pub theme: Option<Value>,
}

/// A change to the notes, made where the app keeps them; it returns what else the app should write.
pub type Change = Box<dyn FnOnce(&mut Vec<Value>) -> Applied + Send>;

/// Where the notes, timers and theme live. Both calls come from the host's thread and may wait for the app.
pub trait Local: Send + Sync {
    fn read(&self) -> Result<Snapshot, SyncError>;
    fn write(&self, change: Change) -> Result<(), SyncError>;
    /// A line for the panel ("Comparing with Pixel…").
    fn status(&self, text: &str);
    /// The same for a wrong code, which is no sign that anyone syncs.
    fn wrong_code(&self, text: &str) {
        self.status(text);
    }
}

pub fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(|e| e.into_inner())
}

/// Answers decrypted requests: `hello`, `records` and `apply`.
pub struct Answerer {
    store: Arc<Mutex<Store>>,
    name: String,
    local: Arc<dyn Local>,
    applied: HashSet<String>,
}

fn text<'a>(request: &'a Value, key: &str) -> &'a str {
    request.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn list(request: &Value, key: &str) -> Vec<Value> {
    request.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
}

impl Answerer {
    pub fn new(store: Arc<Mutex<Store>>, name: &str, local: Arc<dyn Local>) -> Answerer {
        Answerer { store, name: name.to_owned(), local, applied: HashSet::new() }
    }

    pub fn answer(&mut self, request: &Value) -> Result<Value, SyncError> {
        let who = match request.get("name") {
            Some(name) if truthy(Some(name)) => name.as_str().unwrap_or("Atlas"),
            _ => "Atlas",
        };
        match text(request, "action") {
            "hello" => {
                self.local.status(&format!("{who} connected"));
                Ok(
                    json!({"app": "luminescent", "protocol": PROTOCOL, "deviceId": lock(&self.store).device_id(),
                          "name": self.name, "kind": "PC", "accepts": records::accepts()}),
                )
            }
            "records" => {
                self.local.status(&format!("Comparing with {who}…"));
                let got = self.local.read()?;
                let mut store = lock(&self.store);
                let list = store.records(&got.notes, &got.activity, got.theme.as_ref());
                let digest = records::baseline_digest(&store.baseline(text(request, "peerId")));
                Ok(json!({"records": list, "baseDigest": digest}))
            }
            "apply" => self.apply(request, who),
            _ => Err(SyncError::new("Luminescent doesn't know that request")),
        }
    }

    fn apply(&mut self, request: &Value, who: &str) -> Result<Value, SyncError> {
        let sync_id = text(request, "syncId");
        if !sync_id.is_empty() && self.applied.contains(sync_id) {
            return Ok(json!({"ok": true}));
        }
        self.local.status(&format!("Saving what {who} sent…"));
        let upserts = list(request, "upserts");
        let deletes = list(request, "deletes");
        let relinks = list(request, "relinks");
        let store = self.store.clone();
        let (u, d) = (upserts.clone(), deletes.clone());
        self.local.write(Box::new(move |notes| lock(&store).apply(notes, &u, &d, &relinks)))?;
        let kind = request.get("kind").and_then(Value::as_str).unwrap_or("Device");
        let baseline = request.get("baseline").cloned().unwrap_or_else(|| json!({}));
        lock(&self.store).remember(text(request, "peerId"), who, kind, &baseline, &upserts);
        if !sync_id.is_empty() {
            self.applied.insert(sync_id.to_owned());
        }
        let n = upserts.len() + deletes.len();
        let tail = match n {
            0 => " · nothing new".to_owned(),
            1 => " · 1 change received".to_owned(),
            n => format!(" · {n} changes received"),
        };
        self.local.status(&format!("Synced with {who}{tail}"));
        Ok(json!({"ok": true}))
    }
}

/// Listens for Atlas while hosting is on.
pub struct Host {
    code: String,
    port: u16,
    stopping: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").field("port", &self.port).finish_non_exhaustive()
    }
}

struct Session {
    answerer: Answerer,
    local: Arc<dyn Local>,
    key: Key,
    wrong: u32,
    /// The devices that have shown the code.
    known: HashSet<IpAddr>,
}

/// Reads from a connection until a moment: a read's own timeout starts again with every byte.
struct Until<'a>(&'a TcpStream, Instant);

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(buf)
    }
}

impl Host {
    /// Starts listening on `port` (0: any free port, for tests) with a new code. Fails when the port is taken;
    /// the key is worked out on the host's thread, never the caller's.
    pub fn start(store: Arc<Mutex<Store>>, name: &str, local: Arc<dyn Local>, port: u16) -> io::Result<Host> {
        Host::start_with_code(store, name, local, port, wire::new_code())
    }

    pub fn start_with_code(
        store: Arc<Mutex<Store>>,
        name: &str,
        local: Arc<dyn Local>,
        port: u16,
        code: String,
    ) -> io::Result<Host> {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?;
        let port = listener.local_addr()?.port();
        let stopping = Arc::new(AtomicBool::new(false));
        let stopped = Arc::new(AtomicBool::new(false));
        local.status("Waiting for Atlas…");
        let answerer = Answerer::new(store, name, local.clone());
        let thread = {
            let (code, stopping, stopped) = (code.clone(), stopping.clone(), stopped.clone());
            std::thread::Builder::new().name("atlas-sync".into()).spawn(move || {
                let mut session = Session {
                    answerer,
                    local,
                    key: wire::derive_key(&code),
                    wrong: 0,
                    known: HashSet::new(),
                };
                serve(&listener, &mut session, &stopping);
                // the port is free again before anyone is told hosting stopped
                drop(listener);
                stopped.store(true, Ordering::SeqCst);
            })?
        };
        Ok(Host { code, port, stopping, stopped, thread: Some(thread) })
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// False once it was stopped, or stopped itself after too many wrong codes.
    pub fn running(&self) -> bool {
        !self.stopped.load(Ordering::SeqCst) && !self.stopping.load(Ordering::SeqCst)
    }

    /// Stops listening. A request being answered finishes first; this does not wait for it.
    pub fn stop(&mut self) {
        if self.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        // accept() has no timeout: a connection of our own wakes it so it sees the flag
        let wake = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let _ = TcpStream::connect_timeout(&wake, Duration::from_millis(500));
        self.thread.take();
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(listener: &TcpListener, session: &mut Session, stopping: &AtomicBool) {
    for conn in listener.incoming() {
        if stopping.load(Ordering::SeqCst) {
            return;
        }
        let Ok(mut conn) = conn else { continue };
        let _ = conn.set_read_timeout(Some(CONNECTION_TIMEOUT));
        let _ = conn.set_write_timeout(Some(CONNECTION_TIMEOUT));
        // one bad request never stops hosting
        match session.serve(&mut conn) {
            Ok(Flow::Go) => {}
            Ok(Flow::Stop) => return,
            Err(e) => {
                let message = e.to_string();
                let message = if message.is_empty() { "Something went wrong".to_owned() } else { message };
                let _ = wire::write_frame(&mut conn, ERROR, message.as_bytes());
            }
        }
    }
}

enum Flow {
    Go,
    Stop,
}

impl Session {
    fn serve(&mut self, conn: &mut TcpStream) -> Result<Flow, SyncError> {
        let who = conn.peer_addr()?.ip();
        let (kind, body) = if self.known.contains(&who) {
            wire::read_frame(conn)?
        } else {
            wire::read_frame_within(&mut Until(conn, Instant::now() + STRANGER_TIMEOUT), STRANGER_FRAME)?
        };
        if self.wrong >= MAX_WRONG {
            wire::write_frame(
                conn,
                ERROR,
                b"Too many wrong codes. Turn hosting off and on again in Luminescent.",
            )?;
            return Ok(Flow::Go);
        }
        let request = if kind == SEALED {
            wire::unseal(&self.key, &body).and_then(|plain| serde_json::from_slice::<Value>(&plain).ok())
        } else {
            None
        };
        let Some(request) = request else {
            self.wrong += 1;
            wire::write_frame(conn, ERROR, b"Wrong code")?;
            if self.wrong >= MAX_WRONG {
                self.local.status("Too many wrong codes, hosting stopped");
                return Ok(Flow::Stop);
            }
            let left = MAX_WRONG - self.wrong;
            self.local
                .wrong_code(&format!("Wrong code, {left} tr{} left", if left == 1 { "y" } else { "ies" }));
            return Ok(Flow::Go);
        };
        self.known.insert(who);
        // Atlas shows the error too, but whoever sits here would go on waiting
        let reply = self.answerer.answer(&request).inspect_err(|e| {
            self.local.status(&format!("The sync did not work: {e}"));
        })?;
        let plain = lum_core::pyjson::to_string(
            &reply,
            lum_core::pyjson::Style { indent: None, ensure_ascii: false },
        );
        wire::write_frame(conn, SEALED, &wire::seal(&self.key, plain.as_bytes()))?;
        Ok(Flow::Go)
    }
}

fn private(addr: &Ipv4Addr) -> bool {
    let [a, b, ..] = addr.octets();
    a == 10 || (a == 192 && b == 168) || (a == 172 && (16..=31).contains(&b))
}

/// This computer's addresses on the local network: the one traffic leaves by, then the host name's own.
pub fn local_addresses(hostname: &str) -> Vec<String> {
    let mut found: Vec<Ipv4Addr> = Vec::new();
    // nothing is sent, connecting a UDP socket only picks the outgoing interface
    let outgoing = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| s.connect(("192.168.255.255", 1)).and_then(|()| s.local_addr()));
    if let Ok(SocketAddr::V4(addr)) = outgoing {
        found.push(*addr.ip());
    }
    if !hostname.is_empty()
        && let Ok(addrs) = (hostname, 0).to_socket_addrs()
    {
        found.extend(addrs.filter_map(|a| match a {
            SocketAddr::V4(v4) => Some(*v4.ip()),
            SocketAddr::V6(_) => None,
        }));
    }
    let mut out: Vec<String> = Vec::new();
    for addr in found.iter().filter(|a| private(a)) {
        let text = addr.to_string();
        if !out.contains(&text) {
            out.push(text);
        }
    }
    out
}
