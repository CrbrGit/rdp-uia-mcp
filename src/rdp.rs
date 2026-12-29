//! One RDP session: connection, raw input, and the helper reached through a virtual channel.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use ironrdp_client::config::{ConfigBuilder, Destination};
use ironrdp_client::output_channel::output_channel;
use ironrdp_client::rdp::{RdpClient, RdpInputEvent, RdpInputSender, RdpOutputEvent};
use ironrdp_core::{Encode, EncodeResult, WriteCursor, ensure_size, impl_as_any};
use ironrdp_dvc::{DvcClientProcessor, DvcEncode, DvcMessage, DvcProcessor, encode_dvc_messages};
use ironrdp_pdu::PduResult;
use ironrdp_pdu::input::MousePdu;
use ironrdp_pdu::input::fast_path::{FastPathInputEvent, KeyboardFlags};
use ironrdp_pdu::input::mouse::PointerFlags;
use ironrdp_pdu::rdp::capability_sets::MajorPlatformType;
use ironrdp_rdpdr_native::backend::NixRdpdrBackendFactory;
use ironrdp_svc::ChannelFlags;
use ironrdp_tls::CertificateValidation;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, watch};
use tokio::time::{sleep, timeout};

use crate::config::Target;
use crate::keys;
use crate::screen::{Rect, Screen};

const CHANNEL: &str = "RdpMcp::v1";
const HELPER_PS1: &str = include_str!("../helper/helper.ps1");
const HELPER_CS: &str = include_str!("../helper/helper.cs");
/// Part of the message from `H.Open` in helper.cs.
const NO_CHANNEL: &str = "cannot open RDP channel";
const MAX_MESSAGE: usize = 4 * 1024 * 1024;

/// An error with a stable code the AI can act on.
#[derive(Debug, Clone)]
pub struct Fail {
    pub code: String,
    pub msg: String,
}

pub fn fail(code: &str, msg: impl Into<String>) -> Fail {
    Fail { code: code.to_owned(), msg: msg.into() }
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Connecting,
    Connected,
    LoggedOn,
    Closed(String),
}

#[derive(Clone, Copy)]
struct Area {
    at: Instant,
    left: u16,
    top: u16,
    right: u16,
    bottom: u16,
}

#[derive(Default)]
struct Link {
    channel: Option<u32>,
    inbox: Vec<u8>,
}

struct Shared {
    state: watch::Sender<State>,
    /// Recent screen updates; only their position and time.
    areas: Mutex<Vec<Area>>,
    /// Present only when images are enabled.
    screen: Option<Mutex<Screen>>,
    refused_cert: Mutex<Option<String>>,
    link: Mutex<Link>,
    replies: mpsc::UnboundedSender<Value>,
}

struct Raw(Vec<u8>);
impl Encode for Raw {
    fn encode(&self, dst: &mut WriteCursor<'_>) -> EncodeResult<()> {
        ensure_size!(in: dst, size: self.0.len());
        dst.write_slice(&self.0);
        Ok(())
    }
    fn name(&self) -> &'static str { "RDP_MCP_DATA" }
    fn size(&self) -> usize { self.0.len() }
}
impl DvcEncode for Raw {}

struct HelperChannel(Arc<Shared>);
impl_as_any!(HelperChannel);
impl DvcProcessor for HelperChannel {
    fn channel_name(&self) -> &str { CHANNEL }
    fn start(&mut self, id: u32) -> PduResult<Vec<DvcMessage>> {
        *self.0.link.lock().unwrap() = Link { channel: Some(id), inbox: Vec::new() };
        Ok(Vec::new())
    }
    fn process(&mut self, id: u32, payload: &[u8]) -> PduResult<Vec<DvcMessage>> {
        let mut link = self.0.link.lock().unwrap();
        if link.channel == Some(id) {
            link.inbox.extend_from_slice(payload);
            for v in take_frames(&mut link.inbox) {
                let _ = self.0.replies.send(v);
            }
        }
        Ok(Vec::new())
    }
    fn close(&mut self, id: u32) {
        let mut link = self.0.link.lock().unwrap();
        if link.channel == Some(id) {
            *link = Link::default();
        }
    }
}
impl DvcClientProcessor for HelperChannel {}

/// Removes every complete length-prefixed JSON message from the buffer.
fn take_frames(buf: &mut Vec<u8>) -> Vec<Value> {
    let mut out = Vec::new();
    while let Some(head) = buf.first_chunk::<4>() {
        let len = u32::from_le_bytes(*head) as usize;
        if len > MAX_MESSAGE {
            buf.clear(); // not our protocol; the pending call will time out
            break;
        }
        if buf.len() < 4 + len {
            break;
        }
        if let Ok(v) = serde_json::from_slice(&buf[4..4 + len]) {
            out.push(v);
        }
        buf.drain(..4 + len);
    }
    out
}

fn frame(v: &Value) -> Vec<u8> {
    let body = v.to_string().into_bytes();
    let mut m = (body.len() as u32).to_le_bytes().to_vec();
    m.extend(body);
    m
}

/// Per-session folder shared with Windows; removed when the session is dropped.
struct ShareDir(PathBuf);
impl ShareDir {
    /// Inside the transfer folder when there is one, as copied files pass through here and can be large.
    fn new(files: Option<&Path>) -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let base = files.map(Path::to_path_buf).unwrap_or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(std::env::temp_dir));
        let dir = base.join(format!("{}rdp-uia-mcp-{}-{}", if files.is_some() { "." } else { "" }, std::process::id(), nonce()));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        std::fs::write(dir.join("helper.ps1"), HELPER_PS1)?;
        std::fs::write(dir.join("helper.cs"), HELPER_CS)?;
        Ok(Self(dir))
    }
}
impl Drop for ShareDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn nonce() -> String {
    use std::hash::{BuildHasher, RandomState};
    format!("{:016x}", RandomState::new().hash_one(Instant::now()))
}

pub struct Session {
    tx: RdpInputSender,
    shared: Arc<Shared>,
    replies: mpsc::UnboundedReceiver<Value>,
    share: ShareDir,
    next_id: u64,
    helper_up: bool,
    pub helper_error: Option<Fail>,
    pub size: (u16, u16),
    target: Target,
    images: bool,
    files: Option<PathBuf>,
}

/// SHA-256 and size of a file, copying it on the way if asked.
fn hash(from: &Path, to: Option<&Path>) -> std::io::Result<(String, u64)> {
    use std::io::{Read, Write};
    let mut from = std::fs::File::open(from)?;
    let mut to = to.map(std::fs::File::create).transpose()?;
    let (mut h, mut size, mut buf) = (Sha256::new(), 0, vec![0; 1 << 20]);
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        if let Some(to) = &mut to {
            to.write_all(&buf[..n])?;
        }
        size += n as u64;
    }
    Ok((h.finalize().iter().map(|b| format!("{b:02x}")).collect(), size))
}

/// A plain file name, so that nothing outside the transfer folder can be named.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':']) && !name.contains(char::is_control)
}

/// Links are refused, as they could lead out of the folder.
fn is_file(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_file())
}

impl Session {
    pub async fn connect(t: &Target, images: bool, files: Option<PathBuf>) -> Result<Self, Fail> {
        let bad = |e: anyhow::Error| fail("config", format!("{e:#}"));
        let password = t.password().map_err(bad)?;
        let (replies_tx, replies) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            state: watch::channel(State::Connecting).0,
            areas: Mutex::default(),
            screen: images.then(Mutex::default),
            refused_cert: Mutex::default(),
            link: Mutex::default(),
            replies: replies_tx,
        });
        let share = ShareDir::new(files.as_deref()).map_err(|e| fail("config", format!("cannot create the shared folder{}: {e}", files.as_ref().map_or(String::new(), |f| format!(" in {}", f.display())))))?;

        let (pin, s) = (t.cert_sha256.clone(), shared.clone());
        let chan = shared.clone();
        let mut b = ConfigBuilder::new()
            .with_destination(Destination::new(format!("{}:{}", t.host, t.port)).map_err(bad)?)
            .with_username(&t.user)
            .with_password(password)
            .with_desktop_width(t.width)
            .with_desktop_height(t.height)
            .with_client_name("rdp-uia-mcp")
            .with_client_dir("C:\\Windows\\System32\\mstscax.dll")
            .with_client_build(1)
            .with_platform(MajorPlatformType::UNIX)
            .with_keyboard_layout(0x409) // scancodes in keys.rs are US positions
            .with_autologon(true)
            .with_rdpdr(true)
            .with_certificate_validation(CertificateValidation::Strict)
            // Called only when the certificate does not validate against the system roots.
            .with_certificate_validation_callback(Arc::new(move |der, _, why| {
                let hash = Sha256::digest(der).iter().map(|b| format!("{b:02x}")).collect::<String>();
                let ok = hash == pin;
                if !ok {
                    *s.refused_cert.lock().unwrap() = Some(format!("{hash} ({why})"));
                }
                ok
            }))
            .with_dvc(move |_| Some(HelperChannel(chan.clone())));
        if !t.domain.is_empty() {
            b = b.with_domain(&t.domain);
        }
        let config = b.build().map_err(bad)?;

        let (out_tx, mut out_rx) = output_channel(256);
        let factory = NixRdpdrBackendFactory::new(share.0.to_string_lossy().into_owned()).with_drive(1, "rdpmcp".to_owned());
        let client = RdpClient::new(config, out_tx).with_rdpdr_backend_factory(Box::new(factory)).with_desktop_updates();
        let tx = client.input_sender();
        // The client future is not Send, so it gets its own thread.
        std::thread::Builder::new()
            .name("rdp".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
                rt.block_on(client.run());
            })
            .map_err(|e| fail("not_connected", e.to_string()))?;

        let ev = shared.clone();
        tokio::spawn(async move {
            while let Some(e) = out_rx.recv().await {
                match e {
                    RdpOutputEvent::Connected => _ = ev.state.send_replace(State::Connected),
                    RdpOutputEvent::LoginComplete => _ = ev.state.send_replace(State::LoggedOn),
                    RdpOutputEvent::DesktopUpdate(u) => {
                        let r = u.region();
                        if let Some(s) = &ev.screen {
                            s.lock().unwrap().apply((u.width().get(), u.height().get()), (r.left, r.top, r.right, r.bottom), u.buffer());
                        }
                        let mut a = ev.areas.lock().unwrap();
                        if a.len() >= 512 {
                            a.drain(..256);
                        }
                        a.push(Area { at: Instant::now(), left: r.left, top: r.top, right: r.right, bottom: r.bottom });
                    }
                    RdpOutputEvent::ConnectionFailure(e) => {
                        ev.state.send_replace(State::Closed(e.report().to_string()));
                        return;
                    }
                    RdpOutputEvent::Terminated(r) => {
                        ev.state.send_replace(State::Closed(match r {
                            Ok(reason) => reason.to_string(),
                            Err(e) => e.report().to_string(),
                        }));
                        return;
                    }
                    _ => {}
                }
            }
            ev.state.send_replace(State::Closed("connection closed".into()));
        });

        let mut s = Self { tx, shared, replies, share, next_id: 1, helper_up: false, helper_error: None, size: (t.width, t.height), target: t.clone(), images, files };
        s.wait_logon().await?;
        Ok(s)
    }

    async fn wait_logon(&mut self) -> Result<(), Fail> {
        let mut rx = self.shared.state.subscribe();
        let r = timeout(Duration::from_secs(45), rx.wait_for(|s| matches!(s, State::LoggedOn | State::Closed(_)))).await.map(|r| r.map(|s| s.clone()));
        let closed = match r {
            Ok(Ok(State::Closed(why))) => Some(why),
            Ok(Ok(_)) => None,
            Ok(Err(_)) => Some("connection closed".into()),
            Err(_) => return Err(fail("timeout", "Windows did not finish signing in within 45 s")),
        };
        let Some(why) = closed else {
            self.settle(Duration::from_millis(800), Duration::from_secs(12)).await;
            return Ok(());
        };
        if let Some(c) = self.shared.refused_cert.lock().unwrap().take() {
            return Err(fail("cert_untrusted", format!("certificate not trusted. If this is the right machine, set target.cert_sha256 to its SHA-256: {c}")));
        }
        let auth = ["logon", "credssp", "password", "auth"].iter().any(|w| why.to_lowercase().contains(w));
        Err(fail(if auth { "auth_failed" } else { "not_connected" }, why))
    }

    /// Why the session ended, if it has.
    pub fn closed(&self) -> Option<String> {
        match &*self.shared.state.borrow() {
            State::Closed(why) => Some(why.clone()),
            _ => None,
        }
    }

    pub fn helper_ready(&self) -> bool {
        self.helper_up && self.shared.link.lock().unwrap().channel.is_some()
    }

    /// Waits until the screen has been quiet for a while. Caret blinks and other tiny updates do not count.
    pub async fn settle(&self, quiet: Duration, max: Duration) {
        let start = Instant::now();
        while start.elapsed() < max && self.closed().is_none() {
            let last = self.shared.areas.lock().unwrap().iter().rev().find(|a| u32::from(a.right - a.left + 1) * u32::from(a.bottom - a.top + 1) > 400).map(|a| a.at);
            let idle = last.map_or(start.elapsed(), |t| t.max(start).elapsed());
            if idle >= quiet {
                return;
            }
            sleep(Duration::from_millis(40)).await;
        }
    }

    /// The area as PNG, with the part of it that was on screen.
    pub fn png(&self, area: Option<Rect>) -> Result<(Rect, Vec<u8>), Fail> {
        let s = self.shared.screen.as_ref().ok_or_else(|| fail("disabled", "images are turned off"))?;
        s.lock().unwrap().png(area).ok_or_else(|| fail("unsupported", "that area is not on screen"))
    }

    // ---- Raw input

    fn send(&self, e: FastPathInputEvent) -> Result<(), Fail> {
        self.tx.try_send(RdpInputEvent::FastPath(smallvec::smallvec![e])).map_err(|e| fail("not_connected", format!("cannot send input: {e}")))
    }

    fn press(&self, (code, ext): keys::Key, release: bool) -> Result<(), Fail> {
        let mut f = KeyboardFlags::empty();
        f.set(KeyboardFlags::EXTENDED, ext);
        f.set(KeyboardFlags::RELEASE, release);
        self.send(FastPathInputEvent::KeyboardEvent(f, code))
    }

    pub async fn key(&self, combo: &str) -> Result<(), Fail> {
        let ks = keys::parse(combo).map_err(|e| fail("failed", e))?;
        let mut result = Ok(());
        for k in &ks {
            result = result.and(self.press(*k, false));
        }
        sleep(Duration::from_millis(20)).await;
        // Always release, so an error cannot leave a modifier held down.
        for k in ks.iter().rev() {
            result = result.and(self.press(*k, true));
        }
        result
    }

    /// Types text. Some applications garble fast Unicode key events, so ordinary characters go as
    /// real keys when the active window uses a US layout, and the rest are sent slowly.
    pub async fn type_text(&mut self, text: &str) -> Result<(), Fail> {
        let us = self.helper_ready() && self.call("layout", json!({}), Duration::from_secs(5)).await.is_ok_and(|v| v["us"] == true);
        self.type_with(text, us, Duration::from_millis(25)).await
    }

    async fn type_with(&self, text: &str, us: bool, pace: Duration) -> Result<(), Fail> {
        let mut after_space = false;
        for c in text.replace("\r\n", "\n").chars() {
            // The Windows 11 Notepad loses a key that arrives while it spell-checks the word just ended.
            if after_space {
                sleep(Duration::from_millis(45)).await;
            }
            after_space = c == ' ';
            match (c, keys::us_char(c)) {
                ('\n', _) => self.key("enter").await?,
                ('\t', _) => self.key("tab").await?,
                (_, Some((k, shift))) if us => {
                    // Applications may read the shift state late, so give it time on both sides.
                    const SHIFT: keys::Key = (0x2a, false);
                    let gap = Duration::from_millis(15);
                    if shift {
                        self.press(SHIFT, false)?;
                        sleep(gap).await;
                    }
                    let r = self.press(k, false);
                    sleep(Duration::from_millis(8)).await;
                    let r = r.and(self.press(k, true));
                    if shift {
                        sleep(gap).await;
                        self.press(SHIFT, true)?;
                        sleep(gap).await;
                    }
                    r?;
                    sleep(Duration::from_millis(5)).await;
                }
                _ => {
                    sleep(pace).await;
                    for u in c.encode_utf16(&mut [0; 2]) {
                        self.send(FastPathInputEvent::UnicodeKeyboardEvent(KeyboardFlags::empty(), *u))?;
                        sleep(Duration::from_millis(8)).await;
                        self.send(FastPathInputEvent::UnicodeKeyboardEvent(KeyboardFlags::RELEASE, *u))?;
                    }
                    sleep(pace).await;
                }
            }
        }
        Ok(())
    }

    fn pointer(&self, flags: PointerFlags, wheel: i16, (x, y): (i32, i32)) -> Result<(), Fail> {
        if x < 0 || y < 0 || x >= i32::from(self.size.0) || y >= i32::from(self.size.1) {
            return Err(fail("unsupported", format!("({x},{y}) is outside the {}x{} screen", self.size.0, self.size.1)));
        }
        self.send(FastPathInputEvent::MouseEvent(MousePdu { flags, number_of_wheel_rotation_units: wheel, x_position: x as u16, y_position: y as u16 }))
    }

    pub async fn click(&self, at: (i32, i32), right: bool, times: u8) -> Result<(), Fail> {
        let b = if right { PointerFlags::RIGHT_BUTTON } else { PointerFlags::LEFT_BUTTON };
        self.pointer(PointerFlags::MOVE, 0, at)?;
        sleep(Duration::from_millis(30)).await;
        for _ in 0..times {
            self.pointer(b | PointerFlags::DOWN, 0, at)?;
            self.pointer(b, 0, at)?;
        }
        Ok(())
    }

    pub async fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), Fail> {
        self.pointer(PointerFlags::MOVE, 0, to)?; // validates the end point before pressing
        self.pointer(PointerFlags::MOVE, 0, from)?;
        self.pointer(PointerFlags::LEFT_BUTTON | PointerFlags::DOWN, 0, from)?;
        for i in 1..=12 {
            sleep(Duration::from_millis(15)).await;
            self.pointer(PointerFlags::MOVE, 0, (from.0 + (to.0 - from.0) * i / 12, from.1 + (to.1 - from.1) * i / 12))?;
        }
        self.pointer(PointerFlags::LEFT_BUTTON, 0, to)
    }

    /// Positive notches scroll up.
    pub async fn wheel(&self, at: (i32, i32), notches: i32) -> Result<(), Fail> {
        self.pointer(PointerFlags::MOVE, 0, at)?;
        for _ in 0..notches.unsigned_abs().min(50) {
            self.pointer(PointerFlags::VERTICAL_WHEEL, if notches > 0 { 120 } else { -120 }, at)?;
            sleep(Duration::from_millis(15)).await;
        }
        Ok(())
    }

    // ---- Helper

    /// Opens the Run dialog and confirms it by a large screen change in the lower left corner,
    /// so the command is never typed into some other window.
    async fn open_run(&self) -> Result<bool, Fail> {
        let start = Instant::now();
        self.key("win+r").await?;
        let (_, h) = self.size;
        while start.elapsed() < Duration::from_secs(4) {
            sleep(Duration::from_millis(100)).await;
            let boxed = self.shared.areas.lock().unwrap().iter().filter(|a| a.at > start && a.left < 420 && a.bottom > h.saturating_sub(260)).fold(None, |m: Option<(u16, u16, u16, u16)>, a| {
                Some(m.map_or((a.left, a.top, a.right, a.bottom), |b| (b.0.min(a.left), b.1.min(a.top), b.2.max(a.right), b.3.max(a.bottom))))
            });
            if boxed.is_some_and(|b| b.2 - b.0 > 250 && b.3 - b.1 > 120) {
                self.settle(Duration::from_millis(300), Duration::from_secs(2)).await;
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub async fn ensure_helper(&mut self) -> Result<(), Fail> {
        if self.helper_ready() {
            return Ok(());
        }
        if let Some(e) = &self.helper_error {
            return Err(e.clone());
        }
        match self.start_helper().await {
            // Seen on the first sign-in after Windows restarted: the whole connection has no usable
            // channel, so starting the script again on it fails too, while a new connection works.
            Err(e) if e.msg.contains(NO_CHANNEL) => {
                self.tx.request_close();
                sleep(Duration::from_secs(1)).await;
                *self = Self::connect(&self.target.clone(), self.images, self.files.clone()).await?;
                self.start_helper().await
            }
            r => r,
        }
    }

    async fn start_helper(&mut self) -> Result<(), Fail> {
        self.helper_up = false;
        let mut why = "the Run dialog did not open".to_owned();
        for _ in 0..2 {
            if let Some(c) = self.closed() {
                return Err(fail("not_connected", c));
            }
            if !self.open_run().await? {
                self.key("esc").await?;
                continue;
            }
            let nonce = nonce();
            let _ = std::fs::remove_file(self.share.0.join("error.txt"));
            while self.replies.try_recv().is_ok() {}
            self.key("ctrl+a").await?;
            self.type_with(&format!(r"conhost powershell -NoProfile -Mta -WindowStyle Hidden -ExecutionPolicy Bypass -File \\tsclient\rdpmcp\helper.ps1 -Nonce {nonce}"), false, Duration::from_millis(5)).await?;
            sleep(Duration::from_millis(200)).await;
            self.key("enter").await?;
            let end = Instant::now() + Duration::from_secs(20);
            why = "no answer within 20 s; antivirus, policy or a locked screen may be blocking it".into();
            while Instant::now() < end {
                match timeout(Duration::from_millis(250), self.replies.recv()).await {
                    Ok(Some(v)) if v["hello"]["nonce"] == nonce.as_str() && v["hello"]["proto"] == 1 => {
                        self.helper_up = true;
                        self.settle(Duration::from_millis(250), Duration::from_secs(2)).await;
                        return Ok(());
                    }
                    Ok(Some(_)) => {}
                    Ok(None) => break,
                    // The script reports a failed start in a file, as it has no channel yet.
                    Err(_) => {
                        if let Ok(e) = std::fs::read_to_string(self.share.0.join("error.txt"))
                            && !e.is_empty()
                        {
                            why = e;
                            break;
                        }
                    }
                }
            }
            if why.contains(NO_CHANNEL) {
                break;
            }
        }
        let e = fail("script_blocked", format!("the text-reading script could not start: {why}. key, type and click by position still work; session reconnect retries"));
        self.helper_error = Some(e.clone());
        Err(e)
    }

    pub async fn call(&mut self, op: &str, args: Value, wait: Duration) -> Result<Value, Fail> {
        self.ensure_helper().await?;
        let id = self.next_id;
        self.next_id += 1;
        let Some(channel_id) = self.shared.link.lock().unwrap().channel else { return Err(fail("script_blocked", "the script stopped")) };
        let messages = encode_dvc_messages(channel_id, vec![Box::new(Raw(frame(&json!({"id": id, "op": op, "args": args}))))], ChannelFlags::empty()).map_err(|e| fail("failed", e.to_string()))?;
        self.tx.try_send(RdpInputEvent::SendDvcMessages { channel_id, messages }).map_err(|e| fail("not_connected", e.to_string()))?;
        let end = Instant::now() + wait;
        loop {
            let step = end.saturating_duration_since(Instant::now()).min(Duration::from_millis(250));
            match timeout(step, self.replies.recv()).await {
                Ok(Some(mut v)) if v["id"] == id => {
                    if let Some(e) = v.get("err") {
                        let mut f = fail(e["code"].as_str().unwrap_or("failed"), e["msg"].as_str().unwrap_or(""));
                        if f.code == "protected_screen" {
                            f.msg.push_str(if self.images { "; use screenshot without id to see it" } else { "; seeing it needs images = true in the server's configuration" });
                        }
                        return Err(f);
                    }
                    return Ok(v["ok"].take());
                }
                Ok(Some(_)) => {} // late answer to a call that timed out
                Ok(None) => return Err(fail("not_connected", "session ended")),
                Err(_) => {
                    if let Some(c) = self.closed() {
                        return Err(fail("not_connected", c));
                    }
                    if !self.helper_ready() {
                        return Err(fail("script_stopped", "the script stopped; the next call restarts it and old ids become invalid"));
                    }
                    if Instant::now() >= end {
                        return Err(fail("timeout", "no answer from Windows in time"));
                    }
                }
            }
        }
    }
}

impl Session {
    /// Copies one file between the transfer folder and Windows. Windows sees only the copy, never the folder.
    pub async fn copy(&mut self, put: bool, name: &str, path: &str, replace: bool) -> Result<String, Fail> {
        const LIMIT: Duration = Duration::from_secs(600);
        let dir = self.files.clone().ok_or_else(|| fail("disabled", "no transfer folder is configured"))?;
        let name = if name.is_empty() { path.rsplit(['\\', '/']).next().unwrap_or("") } else { name };
        if !plain_name(name) {
            return Err(fail("failed", "name must be a plain file name in the transfer folder"));
        }
        let local = dir.join(name);
        if put && !is_file(&local) {
            return Err(fail("failed", format!("no file {}", local.display())));
        }
        if !put && !replace && local.symlink_metadata().is_ok() {
            return Err(fail("failed", format!("{} exists; use replace or another name", local.display())));
        }
        self.ensure_helper().await?; // may start a new connection, with another shared folder
        let stage = self.share.0.join("file");
        let done = self.copy_through(put, name, path, replace, &local, &stage, LIMIT).await;
        let _ = std::fs::remove_file(&stage);
        done
    }

    #[allow(clippy::too_many_arguments)]
    async fn copy_through(&mut self, put: bool, name: &str, path: &str, replace: bool, local: &Path, stage: &Path, limit: Duration) -> Result<String, Fail> {
        let io = |e: std::io::Error| fail("failed", format!("transfer folder: {e}"));
        let read = |from: PathBuf, to: Option<PathBuf>| async move { tokio::task::spawn_blocking(move || hash(&from, to.as_deref())).await.map_err(|e| fail("failed", e.to_string()))?.map_err(io) };
        let sent = if put { Some(read(local.to_owned(), Some(stage.to_owned())).await?) } else { None };
        let args = json!({"put": put, "name": name, "path": path, "replace": replace, "timeout_ms": limit.as_millis() as u64});
        let v = self.call("copy", args, limit + Duration::from_secs(15)).await?;
        if let Some(there) = v["exists"].as_str() {
            return Err(fail("failed", format!("{there} exists on Windows; use replace or another path")));
        }
        let (sum, size) = match sent {
            Some(s) => s,
            None if is_file(stage) => read(stage.to_owned(), None).await?,
            None => return Err(fail("failed", "the file did not arrive")),
        };
        if v["sha256"] != sum.as_str() || v["size"] != size {
            return Err(fail("failed", "the copy differs from the original; copy it again"));
        }
        if !put {
            std::fs::rename(stage, local).map_err(io)?;
        }
        Ok(format!("{} ({size} bytes)", if put { v["path"].as_str().unwrap_or(path).to_owned() } else { local.display().to_string() }))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.tx.request_close();
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_survive_splitting() {
        let mut wire = frame(&json!({"id": 1, "ok": "é"}));
        wire.extend(frame(&json!({"id": 2})));
        let mut buf = Vec::new();
        let mut got = Vec::new();
        for b in wire {
            buf.push(b);
            got.extend(take_frames(&mut buf));
        }
        assert_eq!(got, [json!({"id": 1, "ok": "é"}), json!({"id": 2})]);
        assert!(buf.is_empty());
    }

    #[test]
    fn only_plain_names_in_the_transfer_folder() {
        assert!(plain_name("report 1.txt") && plain_name("é.zip"));
        for bad in ["", ".", "..", ".hidden", "../x", "a/b", "a\\b", "c:x", "a\nb"] {
            assert!(!plain_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn oversized_frame_is_dropped() {
        let mut buf = vec![0xff; 32];
        assert!(take_frames(&mut buf).is_empty());
        assert!(buf.is_empty());
    }
}
