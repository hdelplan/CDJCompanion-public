//! Automatic direct USB RAM position and loop input. Cable identity is independent of the loaded track.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
#[path = "usb_position_diagnostics.rs"]
mod diagnostics;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[cfg_attr(target_os = "linux", path = "usb_position_direct.rs")]
#[cfg_attr(target_os = "macos", path = "usb_position_macos.rs")]
mod direct;
#[path = "usb_position_matching.rs"]
mod matching;
#[path = "usb_position_ram.rs"]
mod ram;
const TRACK_SETTLE: Duration = Duration::from_millis(350);
const POLL_HZ: u16 = 60;
static DIRECT_USB_OWNERS: OnceLock<Mutex<BTreeMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
fn direct_usb_owner(port: &str) -> Arc<Mutex<()>> {
    DIRECT_USB_OWNERS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry(port.to_owned())
        .or_default()
        .clone()
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Polling;
impl Polling {
    #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
    fn period(self) -> Duration {
        Duration::from_nanos(1_000_000_000 / u64::from(POLL_HZ))
    }
}
#[derive(Default)]
struct PositionRate {
    samples: std::collections::VecDeque<Instant>,
}
impl PositionRate {
    #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
    fn record(&mut self, at: Instant) {
        while self
            .samples
            .front()
            .is_some_and(|old| at.saturating_duration_since(*old) > Duration::from_secs(2))
        {
            self.samples.pop_front();
        }
        if self.samples.len() >= 512 {
            self.samples.pop_front();
        }
        self.samples.push_back(at);
    }
    fn hz(&self, now: Instant) -> Option<f64> {
        let last = *self.samples.back()?;
        if now.saturating_duration_since(last) > Duration::from_millis(250) {
            return None;
        }
        let first = self
            .samples
            .iter()
            .position(|at| now.saturating_duration_since(*at) <= Duration::from_secs(2))?;
        let span = last
            .saturating_duration_since(self.samples[first])
            .as_secs_f64();
        (span >= 0.25).then(|| (self.samples.len() - first - 1) as f64 / span)
    }
}
struct Session {
    token: u64,
    slot: usize,
    device: Value,
    target: Value,
    binding: Option<Value>,
    track: Option<Value>,
    track_epoch: u64,
    ready_at: Option<Instant>,
    waiting: &'static str,
    sample: Option<(f64, Instant, u64)>,
    error: Option<String>,
    running: bool,
    replies: u64,
    position_rate: PositionRate,
    round_trip_ms: Option<f64>,
    failures: u64,
    recovering: bool,
    last_error: Option<String>,
    recent_failures: std::collections::VecDeque<Instant>,
    ram_loop: Option<ram::LoopSample>,
    ram_sample: bool,
    ram_reads: u64,
    ram_rejected: u64,
    ram_state: &'static str,
    ram_error: Option<String>,
    ram_position_at: Option<Instant>,
    ram_loop_retry_until: Option<Instant>,
    ram_reader: ram::ReaderHealth,
    ram_firmware: Option<String>,
    /// A fresh network observation explicitly reported an unloaded, stopped deck.
    idle_no_track_confirmed: bool,
    usb_open_count: u64,
    usb_handle_open: bool,
}
impl Session {
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    fn owns_track_request(&self, token: u64, epoch: u64) -> bool {
        self.token == token
            && self.running
            && self.binding.is_some()
            && self.track_epoch == epoch
            && self.track.is_some()
    }
    fn clear_track(&mut self, reason: &'static str) {
        if self.track.is_some() || self.sample.is_some() {
            self.track_epoch += 1;
        }
        self.position_rate = PositionRate::default();
        self.ram_loop = None;
        self.ram_position_at = None;
        self.ram_sample = false;
        self.idle_no_track_confirmed = false;
        self.track = None;
        self.ready_at = None;
        self.sample = None;
        self.waiting = reason;
    }
    fn status(&self, now: Instant) -> &'static str {
        if self.recovering && self.binding.is_some() {
            "recovering"
        } else if self.error.is_some() {
            "error"
        } else if self.binding.is_none() {
            if self.running { "stopping" } else { "stopped" }
        } else if self.track.is_none() {
            self.waiting
        } else if self.ready_at.is_some_and(|at| now < at) {
            "settling"
        } else if self.sample.is_some_and(|(_, at, _)| {
            now.saturating_duration_since(at) < Duration::from_millis(200)
        }) {
            "receiving"
        } else {
            "waiting-position"
        }
    }
}
#[derive(Default)]
struct Registry {
    next_token: u64,
    sessions: BTreeMap<String, Session>,
    mappings: BTreeMap<String, Value>,
    storage: Option<PathBuf>,
    mapping_error: Option<String>,
    paused: bool,
    discovery: Value,
    identifying_until: Option<Instant>,
}
#[cfg(any(target_os = "linux", target_os = "macos", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct IdleFirmwareTicket {
    token: u64,
    track_epoch: u64,
    instance: String,
    binding: Value,
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn firmware_reply_text(bytes: &[u8]) -> Option<&str> {
    (bytes.len() == 6
        && bytes[0].is_ascii_digit()
        && bytes[1] == b'.'
        && bytes[2..4].iter().all(u8::is_ascii_digit)
        && &bytes[4..] == b"\r\n")
        .then(|| std::str::from_utf8(&bytes[..4]).ok())
        .flatten()
}
fn same_deck(a: &Value, b: &Value) -> bool {
    ["number", "ip", "configurationIdentity"]
        .iter()
        .all(|key| a[*key] == b[*key])
}
fn fresh(deck: &Value, extra: Duration) -> bool {
    deck["connection"] == "connected"
        && deck["statusAgeMs"]
            .as_f64()
            .is_some_and(|age| age >= 0.0 && age + extra.as_secs_f64() * 1000.0 < 500.0)
}
fn loaded_track(deck: &Value) -> Option<Value> {
    if deck["trackKey"].as_str().is_none()
        || matches!(
            deck["playState"].as_str(),
            Some("loading" | "no track" | "spun down")
        )
    {
        return None;
    }
    Some(
        json!({"trackKey":deck["trackKey"],"trackId":deck["trackId"],"sourcePlayer":deck["sourcePlayer"],"sourceSlot":deck["sourceSlot"]}),
    )
}
fn deck_identity(deck: &Value) -> Value {
    json!({"number":deck["number"],"name":deck["name"],"ip":deck["ip"],"configurationIdentity":deck["configurationIdentity"]})
}
impl Registry {
    fn insert(&mut self, device: Value, binding: Value) -> Result<u64, String> {
        let port = device["port"]
            .as_str()
            .ok_or("USB port missing")?
            .to_owned();
        if self.sessions.get(&port).is_some_and(|s| s.running) {
            return Err("This USB cable is active or still stopping".into());
        }
        if self.sessions.values().any(|s| {
            s.binding.as_ref().is_some_and(|b| {
                b["number"] == binding["number"]
                    || b["ip"] == binding["ip"]
                    || b["configurationIdentity"] == binding["configurationIdentity"]
            })
        }) {
            return Err("This CDJ already has a USB mapping".into());
        }
        let slot = (0..2)
            .find(|slot| !self.sessions.values().any(|s| s.running && s.slot == *slot))
            .ok_or("Wait for the stopped USB worker to close before enabling another cable")?;
        self.next_token += 1;
        let token = self.next_token;
        self.sessions.insert(
            port,
            Session {
                token,
                slot,
                device,
                target: deck_identity(&binding),
                binding: Some(deck_identity(&binding)),
                ram_reader: ram::ReaderHealth::new(
                    binding["number"].as_u64().unwrap_or(0),
                    Instant::now(),
                ),
                track: None,
                track_epoch: 0,
                ready_at: None,
                waiting: "waiting-track",
                sample: None,
                error: None,
                running: true,
                replies: 0,
                position_rate: PositionRate::default(),
                round_trip_ms: None,
                failures: 0,
                recovering: false,
                last_error: None,
                recent_failures: std::collections::VecDeque::new(),
                ram_loop: None,
                ram_sample: false,
                ram_reads: 0,
                ram_rejected: 0,
                ram_state: "waiting",
                ram_error: None,
                ram_position_at: None,
                ram_loop_retry_until: None,
                ram_firmware: None,
                idle_no_track_confirmed: false,
                usb_open_count: 0,
                usb_handle_open: false,
            },
        );
        Ok(token)
    }
    #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
    fn running(&self, port: &str, token: u64) -> bool {
        self.sessions
            .get(port)
            .is_some_and(|s| s.token == token && s.binding.is_some())
    }
    fn stop(&mut self, port: Option<&str>) -> Result<(), String> {
        if let Some(port) = port
            && !self.sessions.contains_key(port)
        {
            return Err("Unknown USB mapping".into());
        }
        for (key, s) in &mut self.sessions {
            if port.is_none_or(|port| port == key) {
                s.binding = None;
                s.clear_track("stopped");
                s.error = None;
                s.recovering = false;
            }
        }
        for (key, mapping) in &mut self.mappings {
            if port.is_none_or(|port| port == key) {
                mapping["enabled"] = json!(false);
            }
        }
        if port.is_none() {
            self.paused = true;
        }
        self.save()?;
        Ok(())
    }
    fn finish(&mut self, port: &str, token: u64, result: Result<(), String>) {
        if let Some(s) = self.sessions.get_mut(port)
            && s.token == token
        {
            s.running = false;
            s.binding = None;
            s.clear_track("stopped");
            if let Err(error) = result {
                s.error = Some(error);
            }
        }
    }
    #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
    fn request_epoch(&self, port: &str, token: u64, now: Instant) -> Option<u64> {
        let s = self.sessions.get(port)?;
        (s.token == token
            && s.binding.is_some()
            && s.track.is_some()
            && s.ready_at.is_some_and(|at| now >= at))
        .then_some(s.track_epoch)
    }
    /// A version read can run while an identified player is unloaded, but
    /// never while the worker has stopped.
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    fn idle_firmware_ticket(&self, port: &str, token: u64) -> Option<IdleFirmwareTicket> {
        let session = self.sessions.get(port)?;
        if session.token != token
            || !session.running
            || session.track.is_some()
            || session.waiting != "waiting-track"
            || !session.idle_no_track_confirmed
            || session.ram_firmware.is_some()
        {
            return None;
        }
        Some(IdleFirmwareTicket {
            token,
            track_epoch: session.track_epoch,
            instance: session.device["instance"].as_str()?.to_owned(),
            binding: session.binding.clone()?,
        })
    }

    /// Compare the full ticket again after the read; a reconnect, remapping,
    /// track change must not consume an old reply.
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    fn record_idle_firmware_reply(
        &mut self,
        port: &str,
        ticket: &IdleFirmwareTicket,
        bytes: &[u8],
    ) -> bool {
        let Some(firmware) = firmware_reply_text(bytes) else {
            return false;
        };
        if self.idle_firmware_ticket(port, ticket.token).as_ref() != Some(ticket) {
            return false;
        }
        let session = self.sessions.get_mut(port).unwrap();
        let mut probe = ram::Probe::new(1, ticket.track_epoch);
        let supported = probe.version(bytes);
        session.ram_firmware = Some(firmware.to_owned());
        session.ram_state = if supported { "waiting" } else { "unsupported" };
        true
    }
    /// Commit a version reply only to the still-running worker and track epoch
    /// that issued it. A delayed reply must not identify a replacement device.
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    fn record_firmware_reply(
        &mut self,
        port: &str,
        token: u64,
        epoch: u64,
        now: Instant,
        probe: &mut ram::Probe,
        bytes: &[u8],
    ) -> Option<bool> {
        if self.request_epoch(port, token, now) != Some(epoch) {
            return None;
        }
        let session = self.sessions.get_mut(port).filter(|s| s.running)?;
        let firmware = std::str::from_utf8(bytes.get(..4)?).ok()?;
        let supported = probe.version(bytes);
        session.ram_firmware = Some(firmware.to_owned());
        session.ram_state = if supported {
            "initializing"
        } else {
            "unsupported"
        };
        Some(supported)
    }
    #[cfg(test)]
    fn record(&mut self, port: &str, token: u64, epoch: u64, seconds: f64, sent: Instant, id: u64) {
        let Some(s) = self
            .sessions
            .get_mut(port)
            .filter(|s| s.token == token && s.binding.is_some())
        else {
            return;
        };
        s.replies += 1;
        s.round_trip_ms = Some(sent.elapsed().as_secs_f64() * 1000.0);
        if s.track.is_some() && s.track_epoch == epoch && s.ready_at.is_some_and(|at| sent >= at) {
            s.recovering = false;
            s.error = None;
            s.sample = Some((seconds, sent, id));
            s.ram_sample = true;
        }
    }
    fn remember(&mut self, device: &Value, deck: &Value) -> Result<(), String> {
        if self.mapping_error.is_some() {
            return Err("Saved cable mappings could not be read; preserve and repair the mapping file before saving".into());
        }
        let port = device["port"]
            .as_str()
            .ok_or("USB port missing")?
            .to_owned();
        let target = deck_identity(deck);
        if self.sessions.iter().any(|(p, s)| {
            s.running
                && (p == &port
                    || s.target["configurationIdentity"] == target["configurationIdentity"])
                && !(p == &port && same_deck(&s.target, &target))
        }) {
            return Err(
                "Stop the previous USB mapping before identifying a different cable".into(),
            );
        }
        let previous = self.mappings.clone();
        self.mappings.retain(|p, m| {
            p == &port || m["deck"]["configurationIdentity"] != target["configurationIdentity"]
        });
        self.mappings.insert(
            port.clone(),
            json!({"device":{"port":port,"label":device["label"],"instance":device["instance"],"bootId":boot_id()},"deck":target,"enabled":true}),
        );
        if let Some(path) = &self.storage
            && let Err(error) = write_mappings(path, &self.mappings, self.paused)
        {
            self.mappings = previous;
            return Err(error);
        }
        self.sessions.retain(|p, s| {
            p == &port || s.target["configurationIdentity"] != target["configurationIdentity"]
        });
        Ok(())
    }
    fn save(&self) -> Result<(), String> {
        if let Some(path) = &self.storage {
            write_mappings(path, &self.mappings, self.paused)?;
        }
        Ok(())
    }
    #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
    fn recover(&mut self, port: &str, token: u64, error: String) {
        if let Some(s) = self
            .sessions
            .get_mut(port)
            .filter(|s| s.token == token && s.binding.is_some())
        {
            // Transport recovery is not a track change. Invalidate the query
            // generation but retain an already-stable network track identity.
            s.track_epoch += 1;
            s.sample = None;
            s.position_rate = PositionRate::default();
            s.ram_loop = None;
            s.ram_sample = false;
            s.recovering = true;
            s.error = Some(error.clone());
            s.last_error = Some(error.clone());
            s.failures += 1;
            let now = Instant::now();
            s.recent_failures.push_back(now);
            while s
                .recent_failures
                .front()
                .is_some_and(|at| now.saturating_duration_since(*at) > Duration::from_secs(30))
            {
                s.recent_failures.pop_front();
            }
            diagnostics::event(
                json!({"event":"recovery","deck":s.target["number"],"port":s.device["label"],"error":error,"failures":s.failures,"recentFailures":s.recent_failures.len(),"replies":s.replies,"pollHz":POLL_HZ,"roundTripMs":s.round_trip_ms}),
            );
        }
    }
    fn observe(&mut self, decks: &mut [Value], network_age: Duration, now: Instant) {
        for s in self.sessions.values_mut() {
            if let Some(binding) = &s.binding {
                let same = decks.iter_mut().find(|d| {
                    d["configurationIdentity"].is_string()
                        && d["configurationIdentity"] == binding["configurationIdentity"]
                });
                if let Some(deck) = same.as_deref()
                    && !same_deck(deck, binding)
                {
                    s.clear_track("waiting-network");
                    s.target = deck_identity(deck);
                    s.binding = Some(s.target.clone());
                }
                match same {
                    Some(deck) if fresh(deck, network_age) => {
                        if let Some(track) = loaded_track(deck) {
                            if s.track.as_ref() != Some(&track) {
                                s.track_epoch += 1;
                                s.track = Some(track);
                                s.position_rate = PositionRate::default();
                                s.sample = None;
                                s.ram_loop = None;
                                s.ram_sample = false;
                                s.ready_at = Some(now + TRACK_SETTLE);
                            }
                            {
                                let mut loop_deck = deck.clone();
                                if let Some((seconds, _, _)) = s.sample.filter(|(_, at, _)| {
                                    now.saturating_duration_since(*at) < Duration::from_millis(200)
                                }) {
                                    loop_deck["position"] = json!(seconds);
                                }
                                if let Some(region) = s
                                    .ram_loop
                                    .as_ref()
                                    .and_then(|r| r.overlay(&loop_deck, s.track_epoch, now))
                                {
                                    deck["loop"] = region;
                                }
                            }
                            if now >= s.ready_at.unwrap()
                                && let Some((seconds, at, id)) = s.sample.filter(|(_, at, _)| {
                                    now.saturating_duration_since(*at) < Duration::from_millis(200)
                                })
                            {
                                deck["position"] = json!(seconds);
                                // Keep the established USB source family for existing UI clocks.
                                deck["positionSource"] = json!("usb-bp");
                                deck["usbPositionMethod"] =
                                    json!(if s.ram_sample { "ram-ms" } else { "bp" });
                                deck["positionQuality"] = json!("fine");
                                deck["positionAgeMs"] =
                                    json!(now.saturating_duration_since(at).as_secs_f64() * 1000.0);
                                deck["observationId"] =
                                    json!(format!("usb:{}:{}:{id}", s.token, s.track_epoch));
                                deck["manualMotion"] = json!(
                                    deck["manualMotion"] != false
                                        || deck["playing"] != true
                                        || !matches!(
                                            deck["playState"].as_str(),
                                            Some("playing" | "looping")
                                        )
                                        || deck["reverse"] != false
                                );
                            }
                        } else {
                            s.clear_track("waiting-track");
                            // `loaded_track` also returns None during loading.
                            // Only an explicit no-track state is eligible for
                            // the idle firmware request.
                            s.idle_no_track_confirmed = matches!(
                                deck["playState"].as_str(),
                                Some("no track" | "spun down")
                            ) && deck["trackKey"].is_null()
                                && deck["playing"] == false;
                        }
                    }
                    Some(_) => s.clear_track("waiting-network"),
                    None => {
                        if decks
                            .iter()
                            .any(|d| d["number"] == s.target["number"] || d["ip"] == s.target["ip"])
                        {
                            s.binding = None;
                            s.clear_track("stopped");
                            s.error = Some(
                                "Network CDJ identity changed; check the cable mapping".into(),
                            );
                        } else {
                            s.clear_track("waiting-network");
                        }
                    }
                }
            }
            if let Some(deck) = decks.iter_mut().find(|d| same_deck(d, &s.target)) {
                let ram_active = s.binding.is_some();
                deck["usbRam"] = json!({"enabled":ram_active,"positionMode":"apply","loopsMode":"apply","ramFirmware":s.ram_firmware,"loopReaderMode":s.ram_reader.reader.name(),"loopReadMethod":s.ram_reader.reader.method(),"loopReaderSwitches":s.ram_reader.switches,"state":if s.track.is_none() {"waiting-track"} else {s.ram_state},"error":s.ram_error,"positionActive":ram_active && s.ram_position_at.is_some_and(|t|now.saturating_duration_since(t)<Duration::from_millis(200)),"loopActive":deck["loop"]["source"]=="usb-ram-candidate","loopState":if s.ram_loop_retry_until.is_some_and(|t|now<t) {"retrying"} else {"scanning"}});
                deck["usbTracking"] = json!({"transport":"direct-usb","handleOpen":s.usb_handle_open,"enabled":s.binding.is_some(),"state":s.status(now),"error":s.error,"completeReplies":s.replies,"failures":s.failures,"ageMs":s.sample.map(|(_,at,_)|now.saturating_duration_since(at).as_secs_f64()*1000.0)});
            }
        }
        for mapping in self.mappings.values() {
            if let Some(deck) = decks.iter_mut().find(|d| same_deck(d, &mapping["deck"]))
                && deck["usbTracking"].is_null()
            {
                deck["usbTracking"] = json!({"enabled":false,"state":"disabled","error":null});
            }
        }
    }
    fn overlay(&mut self, decks: &mut [Value], network_age: Duration) {
        self.observe(decks, network_age, Instant::now());
    }
}
fn write_mappings(
    path: &Path,
    mappings: &BTreeMap<String, Value>,
    paused: bool,
) -> Result<(), String> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let pending = path.with_extension("pending");
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&pending).map_err(|e| e.to_string())?;
    file.write_all(
        json!({"version":1,"paused":paused,"mappings":mappings.values().collect::<Vec<_>>()} )
            .to_string()
            .as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(pending, path).map_err(|e| e.to_string())
}
fn state() -> &'static Mutex<Registry> {
    static STATE: OnceLock<Mutex<Registry>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(Registry::default()))
}
fn parse_mappings(bytes: &[u8]) -> Result<BTreeMap<String, Value>, String> {
    let parse = (|| -> Option<BTreeMap<String, Value>> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        if value["version"] != 1 {
            return None;
        }
        let mut mappings = BTreeMap::new();
        for mapping in value["mappings"].as_array()? {
            let port = mapping["device"]["port"].as_str()?;
            let identity = mapping["deck"]["configurationIdentity"].as_str()?;
            mapping["deck"]["number"].as_u64()?;
            mapping["deck"]["ip"].as_str()?;
            if mappings.contains_key(port)
                || mappings
                    .values()
                    .any(|m: &Value| m["deck"]["configurationIdentity"] == identity)
            {
                return None;
            }
            mappings.insert(port.into(), mapping.clone());
        }
        Some(mappings)
    })();
    parse.ok_or("Saved USB cable mappings are unreadable".into())
}
pub fn init(data_dir: &Path) {
    diagnostics::init(data_dir);
    let mut r = state().lock().unwrap();
    if r.storage.is_some() {
        return;
    }
    let path = data_dir.join("usb-position-mappings.json");
    match std::fs::read(&path) {
        Ok(bytes) => match parse_mappings(&bytes) {
            Ok(mappings) => {
                r.paused = serde_json::from_slice::<Value>(&bytes)
                    .ok()
                    .is_some_and(|v| v["paused"] == true);
                r.mappings = mappings;
            }
            Err(error) => r.mapping_error = Some(error),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => r.mapping_error = Some(e.to_string()),
    }

    r.storage = Some(path);
}
fn devices() -> Vec<Value> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        direct::discover()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        vec![]
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn devices_still_present(device: &Value) -> bool {
    direct::present(device)
}
fn raspberry_pi() -> bool {
    static DETECTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DETECTED.get_or_init(|| {
        cfg!(target_os = "linux")
            && [
                "/proc/device-tree/model",
                "/sys/firmware/devicetree/base/model",
            ]
            .iter()
            .any(|path| {
                std::fs::read_to_string(path)
                    .is_ok_and(|model| model.trim_end_matches('\0').starts_with("Raspberry Pi"))
            })
    })
}
pub fn report() -> Value {
    let devices = devices();
    let r = state().lock().unwrap();
    let now = Instant::now();
    let sessions:Vec<_>=r.sessions.values().map(|s|json!({"transport":"direct-usb","device":s.device,"target":s.target,"sessionToken":s.token,"usbOpenCount":s.usb_open_count,"handleOpen":s.usb_handle_open,"basePollingSlot":s.slot,"pollingSlot":s.slot,"pollingPhaseMs":s.slot*10,"binding":s.binding,"active":s.binding.is_some(),"stopping":s.running && s.binding.is_none(),"state":s.status(now),"error":s.error,"ageMs":s.sample.map(|(_,at,_)|at.elapsed().as_secs_f64()*1000.0),"completeReplies":s.replies,"roundTripMs":s.round_trip_ms,"failures":s.failures,"lastError":s.last_error,"pollHz":POLL_HZ,"achievedHz":s.position_rate.hz(now),"ramReads":s.ram_reads,"ramRejected":s.ram_rejected,"ramFirmware":s.ram_firmware,"loopReaderMode":s.ram_reader.reader.name(),"loopReadMethod":s.ram_reader.reader.method(),"loopReaderSwitches":s.ram_reader.switches,"ramState":s.ram_state,"ramError":s.ram_error,"positionMethod":if s.ram_sample {json!("ram-ms")} else {Value::Null}})).collect();
    let boot = boot_id();
    let mappings: Vec<_> =
        r.mappings
            .values()
            .map(|m| {
                let mut m = m.clone();
                m["verified"] = json!(devices.iter().any(|d| d["port"] == m["device"]["port"]
                    && matching::verified_mapping(&m, d, &boot)));
                m
            })
            .collect();
    json!({"transport":"direct-usb","pollHz":POLL_HZ,"ram":ram::report(),"raspberryPi":raspberry_pi(),"supported":cfg!(any(target_os="linux", target_os="macos")),"devices":devices,"sessions":sessions,"mappings":mappings,"mappingError":r.mapping_error,"diagnostics":diagnostics::report(),"automatic":!r.paused,"discovery":r.discovery,"matching":r.identifying_until.is_some_and(|at|now<at),"active":r.sessions.values().any(|s|s.binding.is_some())})
}
pub fn command(live: &crate::live::Shared, body: Value) -> Result<Value, String> {
    if let Some(action) = body["action"].as_str()
        && !matches!(
            action,
            "automatic" | "remember" | "enable" | "identify" | "identify-end"
        )
    {
        return Err("Unsupported USB tracking action".into());
    }
    if body["action"] == "identify" || body["action"] == "identify-end" {
        state().lock().unwrap().identifying_until =
            (body["action"] == "identify").then(|| Instant::now() + Duration::from_secs(180));
        return Ok(report());
    }
    if body["action"] == "automatic" {
        let mut r = state().lock().unwrap();
        r.paused = false;
        for mapping in r.mappings.values_mut() {
            mapping["enabled"] = json!(true);
        }
        r.save()?;
        drop(r);
        return Ok(report());
    }
    if body["stop"] == true {
        if !body["port"].is_null() && body["port"].as_str().is_none() {
            return Err("USB port must be a string".into());
        }
        state().lock().unwrap().stop(body["port"].as_str())?;
        crate::live::publish(&live.lock().unwrap());
        return Ok(report());
    }
    if !body["action"].is_null() && body["action"] != "remember" && body["action"] != "enable" {
        return Err("Unknown USB tracking action".into());
    }
    let binding = {
        let live = live.lock().unwrap();
        live.decks
            .iter()
            .find(|d| {
                d["number"] == body["number"]
                    && d["ip"] == body["ip"]
                    && fresh(d, live.last_update.elapsed())
            })
            .cloned()
            .ok_or("Select a freshly connected network CDJ")?
    };
    if (body["action"] == "remember" && body["configurationIdentity"].is_null())
        || (!body["configurationIdentity"].is_null()
            && body["configurationIdentity"] != binding["configurationIdentity"])
    {
        return Err(
            "The selected network CDJ changed during setup; identify its cable again".into(),
        );
    }
    if binding["configurationIdentity"].as_str().is_none() {
        return Err("Network CDJ identity is not ready".into());
    }
    let device = devices()
        .into_iter()
        .find(|d| d["path"] == body["path"] && d["port"] == body["port"])
        .ok_or("Reconnect the identified USB cable first")?;
    if !body["instance"].is_null() && body["instance"] != device["instance"] {
        return Err("USB changed during identification; retry with the current connection".into());
    }
    if body["action"] == "remember" {
        let mut r = state().lock().unwrap();
        r.paused = false;
        r.remember(&device, &binding)?;
        r.identifying_until = None;
        drop(r);
        crate::live::publish(&live.lock().unwrap());
        return Ok(report());
    }
    let port = device["port"].as_str().unwrap().to_owned();
    let token = {
        let mut r = state().lock().unwrap();
        if body["automatic"] == true
            && (r.paused
                || r.mapping_error.is_some()
                || r.identifying_until.is_some_and(|at| Instant::now() < at)
                || r.mappings
                    .get(device["port"].as_str().unwrap())
                    .is_some_and(|m| m["enabled"] == false))
        {
            return Err("Automatic USB tracking was paused".into());
        }
        r.paused = false;
        let token = r.insert(device.clone(), binding.clone())?;
        if let Err(error) = r.remember(&device, &binding) {
            r.finish(&port, token, Err(error.clone()));
            return Err(error);
        }
        token
    };
    let live = live.clone();
    if let Err(error) = std::thread::Builder::new()
        .name(format!("usb-position-{token}"))
        .spawn(move || {
            let result = run(&live, &device, token);
            state().lock().unwrap().finish(&port, token, result);
            crate::live::publish(&live.lock().unwrap());
        })
    {
        state().lock().unwrap().finish(
            body["port"].as_str().unwrap(),
            token,
            Err(error.to_string()),
        );
        return Err(error.to_string());
    }
    Ok(report())
}
pub fn overlay(decks: &mut [Value], network_age: Duration) {
    state().lock().unwrap().overlay(decks, network_age);
}
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
fn parse(text: &str) -> Option<f64> {
    let (header, _) = text.split_once(",Tim=")?;
    let mut fields = header.split(',');
    for prefix in ["Tr=", "Bpm=", "MasBpm=", "OrgBpm="] {
        let value = fields.next()?.strip_prefix(prefix)?;
        if value.is_empty()
            || !value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            || !value.parse::<f64>().ok()?.is_finite()
        {
            return None;
        }
    }
    if fields.next().is_some() {
        return None;
    }
    let time = text.strip_suffix("\r\n")?.rsplit_once(",Tim=")?.1;
    parse_time(time)
}
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
fn parse_time(time: &str) -> Option<f64> {
    let (minutes, rest) = time.split_once(':')?;
    let (seconds, frames) = rest.split_once('s')?;
    if minutes.is_empty()
        || !minutes.bytes().all(|b| b.is_ascii_digit())
        || seconds.len() != 2
        || !seconds.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let (whole, fraction) = frames.split_once('.')?;
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() != 1
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let sec: f64 = seconds.parse().ok()?;
    let frame: f64 = frames.parse().ok()?;
    let min: f64 = minutes.parse().ok()?;
    (sec < 60.0 && frame < 75.0 && min < 10000.0).then_some(min * 60.0 + sec + frame / 75.0)
}
#[cfg(any(target_os = "linux", target_os = "macos", test))]
#[derive(Clone, Copy)]
enum Query {
    OpenMonitor,
    Position,
    StartupPosition,
    Version,
    Ram(ram::Read),
}
#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl Query {
    fn report(self) -> [u8; 65] {
        let mut report = [0; 65];
        let ram_command;
        let command: &[u8] = match self {
            Self::OpenMonitor => b"$CDJ\r",
            Self::Position | Self::StartupPosition => b"BP\r",
            Self::Version => b"?V\r",
            Self::Ram(read) => {
                ram_command = read.command();
                ram_command.as_bytes()
            }
        };
        report[1..1 + command.len()].copy_from_slice(command);
        report
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
#[derive(Default)]
struct Reply {
    bytes: Vec<u8>,
}
#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl Reply {
    fn push(&mut self, report: &[u8]) -> Result<bool, String> {
        if report.len() != 20 {
            return Err("Unexpected USB report size".into());
        }
        let used = report.iter().position(|b| *b == 0).unwrap_or(report.len());
        if report[used..].iter().any(|b| *b != 0) {
            return Err("Invalid USB report padding".into());
        }
        self.bytes.extend_from_slice(&report[..used]);
        if self.bytes.len() > 512 || !self.bytes.is_ascii() {
            return Err("Oversized or non-ASCII USB reply".into());
        }
        let complete = self.bytes.ends_with(b"\r\n");
        let body = if complete {
            &self.bytes[..self.bytes.len() - 2]
        } else {
            &self.bytes[..]
        };
        if body.contains(&b'\n')
            || body
                .iter()
                .enumerate()
                .any(|(i, b)| *b == b'\r' && i + 1 != body.len())
        {
            return Err("Unexpected multi-line USB reply".into());
        }
        Ok(complete)
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug)]
enum TransportError {
    Timeout(usize),
    Other(String),
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl From<String> for TransportError {
    fn from(value: String) -> Self {
        Self::Other(value)
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl From<&str> for TransportError {
    fn from(value: &str) -> Self {
        Self::Other(value.into())
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout(bytes) => write!(
                f,
                "USB reply timed out after {bytes} bytes; network fallback active"
            ),
            Self::Other(message) => f.write_str(message),
        }
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn exchange(file: &mut direct::Transport, query: Query) -> Result<Vec<u8>, TransportError> {
    let request = query.report();
    let timeout = match query {
        Query::OpenMonitor | Query::StartupPosition => Duration::from_millis(500),
        Query::Position => Duration::from_millis(150),
        Query::Version => Duration::from_millis(100),
        Query::Ram(_) => Duration::from_millis(50),
    };
    file.write_report(&request)?;
    let sent = Instant::now();
    let mut response = Reply::default();
    loop {
        if sent.elapsed() >= timeout {
            return Err(if response.bytes.is_empty() {
                TransportError::Timeout(0)
            } else {
                TransportError::Other(format!(
                    "USB reply timed out with partial data: {:?}",
                    String::from_utf8_lossy(&response.bytes)
                ))
            });
        }
        let Some(buffer) = file.read_report(
            timeout
                .saturating_sub(sent.elapsed())
                .min(Duration::from_millis(10)),
        )?
        else {
            continue;
        };
        let n = buffer.len();
        if response
            .push(&buffer[..n])
            .map_err(|e| format!("{e}; report={:02x?}", &buffer[..n.min(64)]))?
        {
            return Ok(response.bytes);
        }
    }
}
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn phase_delay(elapsed: Duration, slot: usize) -> Duration {
    let period = 20_000_000u128;
    let phase = (slot as u128) * 10_000_000;
    Duration::from_nanos(((phase + period - elapsed.as_nanos() % period) % period) as u64)
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn wait_for_slot(slot: usize) {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    std::thread::sleep(phase_delay(EPOCH.get_or_init(Instant::now).elapsed(), slot));
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn open_monitor(file: &mut direct::Transport) -> Result<(), String> {
    if file.read_report(Duration::from_millis(200))?.is_some() {
        return Err(
            "Pending USB data during initialization; stop other monitor tools and retry".into(),
        );
    }
    match exchange(file, Query::StartupPosition) {
        Ok(reply) => {
            if std::str::from_utf8(&reply).ok().and_then(parse).is_none() {
                return Err("Malformed initial USB BP reply".into());
            }
        }
        Err(TransportError::Timeout(0)) => {
            // The unopened monitor was silent on the measured NXS. Only a
            // completely silent startup probe permits the fixed handshake.
            // Partial/error replies and normal polling timeouts always stop.
            let hello = exchange(file, Query::OpenMonitor).map_err(|e| e.to_string())?;
            if hello != b"Welcome\r\n" && hello != b"E04\r\n" {
                return Err("Unexpected USB monitor handshake reply".into());
            }
        }
        Err(error) => return Err(error.to_string()),
    }
    std::thread::sleep(Duration::from_millis(50));
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run(live: &crate::live::Shared, device: &Value, token: u64) -> Result<(), String> {
    let port = device["port"].as_str().unwrap();
    let mut failures = 0;
    loop {
        synchronize(live);
        if !state().lock().unwrap().running(port, token) {
            return Ok(());
        }
        if !may_open(port, token) {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let started = Instant::now();
        let result = run_once(live, device, token);
        if started.elapsed() > Duration::from_secs(5) {
            failures = 0;
        }
        if !state().lock().unwrap().running(port, token) {
            return Ok(());
        }
        if result.is_ok() {
            continue;
        }
        state()
            .lock()
            .unwrap()
            .recover(port, token, result.unwrap_err());
        crate::live::publish(&live.lock().unwrap());
        if !devices_still_present(device) {
            return Err(
                "USB disconnected; automatic identification will resume on reconnect".into(),
            );
        }
        failures += 1;
        // Retry indefinitely but cap the retry rate; never keep an old position.
        let delay = retry_delay(failures);
        let until = Instant::now() + delay;
        while Instant::now() < until {
            if !state().lock().unwrap().running(port, token) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
fn may_open(port: &str, token: u64) -> bool {
    let r = state().lock().unwrap();
    r.may_open(port, token)
}
impl Registry {
    fn may_open(&self, port: &str, token: u64) -> bool {
        self.sessions
            .get(port)
            .is_some_and(|s| s.token == token && s.binding.is_some())
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
struct HandleLease {
    port: String,
    token: u64,
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Drop for HandleLease {
    fn drop(&mut self) {
        if let Some(s) = state()
            .lock()
            .unwrap()
            .sessions
            .get_mut(&self.port)
            .filter(|s| s.token == self.token)
        {
            s.usb_handle_open = false;
            diagnostics::event(
                json!({"event":"usb-handle-close","deck":s.target["number"],"sessionToken":self.token}),
            );
        }
    }
}
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", test)),
    allow(dead_code)
)]
fn retry_delay(failures: u32) -> Duration {
    Duration::from_millis(250u64.saturating_mul(1u64 << failures.saturating_sub(1).min(4)))
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run_once(live: &crate::live::Shared, device: &Value, token: u64) -> Result<(), String> {
    let port = device["port"].as_str().ok_or("USB port missing")?;
    let owner = direct_usb_owner(port);
    let _usb_owner = owner.lock().map_err(|_| "USB ownership lock is poisoned")?;
    // Transport drops before the lease announces closure.
    let lease = HandleLease {
        port: device["port"].as_str().unwrap().into(),
        token,
    };
    {
        let mut r = state().lock().unwrap();
        if !r.may_open(&lease.port, token) {
            return Ok(());
        }
        let s = r.sessions.get_mut(&lease.port).unwrap();
        s.usb_handle_open = true;
    }
    let slot = state()
        .lock()
        .unwrap()
        .sessions
        .get(device["port"].as_str().unwrap())
        .filter(|s| s.token == token)
        .map(|s| s.slot)
        .ok_or("USB mapping stopped")?;
    if !devices_still_present(device) {
        return Err("USB enumeration changed; select the port again".into());
    }
    let mut file = direct::Transport::open(device)?;
    {
        let mut r = state().lock().unwrap();
        let s = r
            .sessions
            .get_mut(device["port"].as_str().unwrap())
            .filter(|s| s.token == token)
            .ok_or("USB worker stopped before initialization")?;
        s.usb_open_count += 1;
        diagnostics::event(
            json!({"event":"usb-handle-open","transport":"direct-usb","deck":s.target["number"],"sessionToken":token,"usbOpenCount":s.usb_open_count,"basePollingSlot":s.slot}),
        );
    }
    drain_until_quiet(&mut file)?;
    wait_for_slot(slot);
    open_monitor(&mut file)?;
    let mut ram_probe = None;
    let mut idle_firmware_retry_at: Option<Instant> = None;
    let mut cadence = PollCadence {
        next: Instant::now(),
    };
    static REQUEST_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        synchronize(live);
        {
            let s = state().lock().unwrap();
            if !s.running(device["port"].as_str().unwrap(), token) {
                return Ok(());
            }
        }
        let polling = Polling;
        std::thread::sleep(cadence.delay(Instant::now(), polling.period()));
        if !devices_still_present(device) {
            return Err("USB device removed; waiting for automatic rediscovery".into());
        }
        let Some(track_epoch) = state().lock().unwrap().request_epoch(
            device["port"].as_str().unwrap(),
            token,
            Instant::now(),
        ) else {
            let now = Instant::now();
            let ticket = state().lock().unwrap().idle_firmware_ticket(port, token);
            if let Some(ticket) = ticket
                && idle_firmware_retry_at.is_none_or(|retry| now >= retry)
            {
                // An idle-only version read shares the existing worker handle.
                // A failed or stale read is retried no sooner than five seconds.
                let pending = file.read_report(Duration::from_millis(1))?.is_some();
                // Network observations can change while waiting for the USB
                // input check. Recheck the same ticket before sending anything;
                // the later commit check also protects against changes in flight.
                synchronize(live);
                let still_idle = state()
                    .lock()
                    .unwrap()
                    .idle_firmware_ticket(port, token)
                    .as_ref()
                    == Some(&ticket);
                if !still_idle && !pending {
                    continue;
                }
                let response = if pending {
                    Err(TransportError::Other(
                        "Pending bytes before idle firmware request".into(),
                    ))
                } else {
                    exchange(&mut file, Query::Version)
                };
                match response {
                    Ok(bytes) if firmware_reply_text(&bytes).is_some() => {
                        synchronize(live);
                        if !devices_still_present(device) {
                            return Err("USB connection changed during firmware discovery".into());
                        }
                        let accepted = state()
                            .lock()
                            .unwrap()
                            .record_idle_firmware_reply(port, &ticket, &bytes);
                        diagnostics::event(json!({
                            "event":"idle-firmware-read", "deck":ticket.binding["number"],
                            "sessionToken":token, "result":if accepted {"accepted"} else {"stale"},
                            "firmware":firmware_reply_text(&bytes)
                        }));
                        if accepted {
                            crate::live::publish(&live.lock().unwrap());
                        }
                    }
                    Ok(_) | Err(_) => {
                        // A partial or unexpected reply must not be consumed by
                        // a subsequent position or version request.
                        drain_until_quiet_for(&mut file, Duration::from_millis(50))?;
                        diagnostics::event(json!({
                            "event":"idle-firmware-read", "deck":ticket.binding["number"],
                            "sessionToken":token, "result":"retrying", "retryInMs":5000
                        }));
                    }
                }
                idle_firmware_retry_at = Some(Instant::now() + Duration::from_secs(5));
            }
            continue;
        };
        for position_turn in [true, false] {
            ram_step(
                live,
                device,
                token,
                track_epoch,
                &mut file,
                &mut ram_probe,
                &REQUEST_ID,
                position_turn,
            )?;
        }
        crate::live::publish(&live.lock().unwrap());
    }
}
/// Firmware identification, one-time BP alignment, then RAM-only polling.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn ram_request(p: &ram::Probe, position_turn: bool) -> (bool, Option<ram::Read>, Query) {
    let bootstrap = p.firmware == Some(true) && p.seed.is_none();
    let read = if bootstrap {
        None
    } else {
        p.firmware.and_then(|_| p.primary_read(position_turn))
    };
    (
        bootstrap,
        read,
        if bootstrap {
            Query::Position
        } else {
            read.map_or(Query::Version, Query::Ram)
        },
    )
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[allow(clippy::too_many_arguments)]
fn ram_step(
    live: &crate::live::Shared,
    device: &Value,
    token: u64,
    epoch: u64,
    file: &mut direct::Transport,
    probe: &mut Option<ram::Probe>,
    request_id: &std::sync::atomic::AtomicU64,
    position_turn: bool,
) -> Result<(), String> {
    let port = device["port"].as_str().unwrap();
    let (reader, polling_slot, usb_open_count) = {
        let r = state().lock().unwrap();
        let Some(s) = r
            .sessions
            .get(port)
            .filter(|s| s.token == token && s.binding.is_some() && s.track_epoch == epoch)
        else {
            return Ok(());
        };
        (s.ram_reader.reader, s.slot, s.usb_open_count)
    };
    if probe.as_ref().is_none_or(|p| p.epoch != epoch) {
        *probe = Some(ram::Probe::new(1, epoch));
    }
    let p = probe.as_mut().unwrap();
    let polling = Polling;
    p.set_loop_reader(reader);
    if !p.ready(Instant::now())
        || (!position_turn && !p.loop_ready(Instant::now()))
        || p.firmware == Some(false)
    {
        return Ok(());
    }
    let identity = device_identity(port, token);
    let deck = || {
        let l = live.lock().unwrap();
        l.decks
            .iter()
            .find(|d| d["configurationIdentity"] == identity)
            .filter(|d| fresh(d, l.last_update.elapsed()))
            .cloned()
    };
    let Some(before) = deck() else {
        p.motion_unavailable();
        return Ok(());
    };
    if p.loop_state(before["playState"] == "looping")
        && let Some(s) = state()
            .lock()
            .unwrap()
            .sessions
            .get_mut(port)
            .filter(|s| s.token == token)
    {
        s.ram_loop = None;
    }
    let (bootstrap, read, query) = ram_request(p, position_turn);
    std::thread::sleep(p.command_delay(Instant::now(), polling.period()));
    let sent = Instant::now();
    let response = if file.read_report(Duration::from_millis(1))?.is_some() {
        Err(TransportError::Other(
            "Pending bytes before RAM request".into(),
        ))
    } else {
        exchange(file, query)
    };
    let rtt = sent.elapsed();
    p.command_finished(sent, Instant::now());
    let at = sent + rtt / 2;
    let mut event = json!({"event":"ram-read","deck":before["number"],"epoch":epoch,"address":read.map(|r|format!("{:08x}",r.address)),"wordsRequested":read.map(|r|r.words),"requestMonoUs":diagnostics::elapsed_us(sent),"receivedMonoUs":diagnostics::elapsed_us(Instant::now()),"roundTripMs":rtt.as_secs_f64()*1000.0,"bpm":before["bpm"],"motion":ram::motion(&before)});
    event["loopReaderMode"] = json!(reader.name());
    event["firmware"] = json!(p.firmware_name());
    event["pollHz"] = json!(POLL_HZ);
    event["pollingSlot"] = json!(polling_slot);
    event["sessionToken"] = json!(token);
    event["usbOpenCount"] = json!(usb_open_count);
    if read.is_some_and(|r| !ram::Probe::position_read(r)) {
        event["loopReadMethod"] = json!(reader.method());
    }
    let bytes = match response {
        Ok(bytes) => bytes,
        Err(error) => {
            let retry = p.transport_failed(Instant::now());
            let loop_failure = read.is_some_and(|r| !ram::Probe::position_read(r));
            if loop_failure {
                p.loop_failed(Instant::now());
            }
            let mut r = state().lock().unwrap();
            if let Some(s) = r
                .sessions
                .get_mut(port)
                .filter(|s| s.owns_track_request(token, epoch))
            {
                s.ram_state = "retrying";
                if loop_failure {
                    s.ram_loop_retry_until = Some(Instant::now() + Duration::from_millis(500));
                }
                s.ram_error = Some(error.to_string());
                s.ram_loop = None;
            }
            drop(r);
            event["result"] = json!("transport-error-ram-retrying");
            event["retryInMs"] = json!(retry.as_millis());
            event["error"] = json!(error.to_string());
            if read.is_some() {
                ram_reader_failure(port, token, epoch, &mut event);
            }
            diagnostics::event(event);
            // Drain delayed replies before issuing another request.
            drain_until_quiet_for(file, Duration::from_millis(50))?;
            return Ok(());
        }
    };
    p.transport_ok();
    event["raw"] = json!(String::from_utf8_lossy(&bytes));
    if bootstrap {
        if let Some(seconds) = std::str::from_utf8(&bytes).ok().and_then(parse) {
            p.seed = Some((seconds, at));
            event["result"] = json!("bp-initial-anchor");
        } else {
            p.transport_failed(Instant::now());
            event["result"] = json!("bp-initial-anchor-retrying");
            diagnostics::event(event);
            // The malformed reply may belong to an earlier command while the
            // BP reply is still in flight. Drain before another request, as on
            // malformed firmware and transport failures.
            drain_until_quiet_for(file, Duration::from_millis(50))?;
            return Ok(());
        }
        diagnostics::event(event);
        return Ok(());
    }
    if read.is_none() {
        if firmware_reply_text(&bytes).is_none() {
            p.transport_failed(Instant::now());
            event["result"] = json!("malformed-firmware-reply-retrying");
            diagnostics::event(event);
            drain_until_quiet_for(file, Duration::from_millis(50))?;
            return Ok(());
        }
        // Apply network/track changes that arrived while the USB request was
        // in flight before deciding which session may consume its reply.
        synchronize(live);
        let supported = state().lock().unwrap().record_firmware_reply(
            port,
            token,
            epoch,
            Instant::now(),
            p,
            &bytes,
        );
        event["result"] = json!(match supported {
            Some(true) => "firmware-accepted",
            Some(false) => "unsupported-firmware",
            None => "firmware-reply-stale",
        });
        event["firmware"] = json!(String::from_utf8_lossy(&bytes[..4]));
        diagnostics::event(event);
        return Ok(());
    }
    let read = read.unwrap();
    p.reads += 1;
    synchronize(live);
    let after = deck();
    let valid = {
        let r = state().lock().unwrap();
        r.request_epoch(port, token, Instant::now()) == Some(epoch)
    };
    let mut position = None;
    let mut region = None;
    let mut malformed_reply = false;
    let result = if let Some(current) = after.as_ref().filter(|_| valid) {
        if let Some(words) = ram::parse_words(&bytes, read.words) {
            event["values"] = json!(words);
            if ram::Probe::position_read(read) {
                let accepted = p.primary_position(
                    words[0],
                    at,
                    rtt,
                    &ram::motion(&before),
                    &ram::motion(current),
                );
                match accepted {
                    Ok(seconds) => {
                        position = Some(seconds);
                        Ok("position-accepted")
                    }
                    Err(reason) => Err(reason),
                }
            } else {
                match p.accept_loop(words, at) {
                    Ok(sample) => {
                        if let Some(candidate) = &sample {
                            event["candidateLoop"] =
                                json!({"start":candidate.start,"end":candidate.end});
                        }
                        region = sample.filter(|_| {
                            p.calibrated(at) && ram::motion(&before) == ram::motion(current)
                        });
                        Ok(if region.is_some() {
                            "loop-snapshot-stable"
                        } else {
                            "loop-scan-pending"
                        })
                    }
                    Err(reason) => Err(reason),
                }
            }
        } else {
            malformed_reply = true;
            p.transport_failed(Instant::now());
            if !ram::Probe::position_read(read) {
                p.loop_failed(Instant::now());
                if let Some(s) = state()
                    .lock()
                    .unwrap()
                    .sessions
                    .get_mut(port)
                    .filter(|s| s.owns_track_request(token, epoch))
                {
                    s.ram_loop_retry_until = Some(Instant::now() + Duration::from_millis(500));
                }
            }
            if valid {
                ram_reader_failure(port, token, epoch, &mut event);
            }
            Err("malformed-ram-reply-retrying")
        }
    } else {
        p.motion_unavailable();
        Err("track-changed")
    };
    if result.is_err() {
        p.rejected += 1;
    }
    event["result"] = json!(result.unwrap_or_else(|reason| reason));
    event["position"] = json!(position);
    if let Some(r) = &region {
        event["loop"] = json!({"start":r.start,"end":r.end,"snapshotAgeMs":r.at.elapsed().as_secs_f64()*1000.0});
    }
    {
        let mut r = state().lock().unwrap();
        // Recheck under the same lock as the write: stop/epoch changes win.
        if valid
            && let Some(s) = r
                .sessions
                .get_mut(port)
                .filter(|s| s.owns_track_request(token, epoch))
        {
            s.ram_reads += 1;
            if result.is_err() {
                s.ram_rejected += 1;
            }

            if let Some(seconds) = position {
                let id = request_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                s.position_rate.record(at);
                s.replies += 1;
                s.round_trip_ms = Some(rtt.as_secs_f64() * 1000.0);
                s.sample = Some((seconds, at, id));
                s.ram_sample = true;
                s.ram_position_at = Some(at);
                s.ram_state = "active";
                s.ram_error = None;
                s.recovering = false;
                s.error = None;
            }
            if let Some(sample) = region {
                s.ram_loop = Some(sample);
            }
        }
    }
    diagnostics::event(event);
    if malformed_reply {
        // A complete but unexpected frame may be a late response to an
        // earlier query; the current query's response may still be in flight.
        drain_until_quiet_for(file, Duration::from_millis(50))?;
    }
    Ok(())
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn ram_reader_failure(port: &str, token: u64, epoch: u64, event: &mut Value) {
    let now = Instant::now();
    let mut r = state().lock().unwrap();
    let Some(s) = r
        .sessions
        .get_mut(port)
        .filter(|s| s.owns_track_request(token, epoch))
    else {
        return;
    };
    let from = s.ram_reader.reader;
    if s.ram_reader.failed(now) {
        s.ram_loop = None;
        event["loopReaderSwitchedTo"] = json!(s.ram_reader.reader.name());
        diagnostics::event(
            json!({"event":"ram-loop-mode-switch","firmware":s.ram_firmware,"deck":s.target["number"],"configurationIdentity":s.target["configurationIdentity"],"epoch":epoch,"from":from.name(),"to":s.ram_reader.reader.name(),"switches":s.ram_reader.switches,"reason":"five-ram-transport-failures-in-ten-seconds","minimumDwellSeconds":30}),
        );
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn device_identity(port: &str, token: u64) -> Value {
    state()
        .lock()
        .unwrap()
        .sessions
        .get(port)
        .filter(|s| s.token == token)
        .map_or(Value::Null, |s| s.target["configurationIdentity"].clone())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn run(_: &crate::live::Shared, _: &Value, _: u64) -> Result<(), String> {
    Err("USB position tracking requires a Linux direct USB host".into())
}
#[cfg(target_os = "linux")]
fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .unwrap_or_default()
        .trim()
        .to_owned()
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn boot_id() -> String {
    String::new()
}
#[cfg(target_os = "macos")]
fn boot_id() -> String {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        format!(
            "process-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        )
    })
    .clone()
}
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", test)),
    allow(dead_code)
)]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn drain_until_quiet(file: &mut direct::Transport) -> Result<(), String> {
    drain_until_quiet_for(file, Duration::from_millis(150))
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn drain_until_quiet_for(file: &mut direct::Transport, quiet: Duration) -> Result<(), String> {
    let started = Instant::now();
    loop {
        if file.read_report(quiet)?.is_none() {
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(1) {
            return Err("USB did not become quiet; waiting to retry".into());
        }
    }
}

pub fn start(live: &crate::live::Shared) {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let live = live.clone();
        let _ = std::thread::Builder::new()
            .name("usb-discovery".into())
            .spawn(move || matching::supervise(live));
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = live;
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn synchronize(live: &crate::live::Shared) {
    let l = live.lock().unwrap();
    let mut decks = l.decks.clone();
    state()
        .lock()
        .unwrap()
        .overlay(&mut decks, l.last_update.elapsed());
}
/// Keep the requested period, but never skip a whole slot after a slightly late
/// reply. A late cycle starts once now; it cannot create catch-up bursts.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
struct PollCadence {
    next: Instant,
}
#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl PollCadence {
    fn delay(&mut self, now: Instant, period: Duration) -> Duration {
        let start = self.next.max(now);
        self.next = start + period;
        start.saturating_duration_since(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_ownership_is_exclusive_per_cable_but_independent_between_cdjs() {
        let first = direct_usb_owner("test-cable-a");
        let second = direct_usb_owner("test-cable-b");
        let _first_guard = first.try_lock().unwrap();
        assert!(second.try_lock().is_ok());
        assert!(first.try_lock().is_err());
    }
    #[test]
    fn fixed_sixty_hz_cadence_has_no_catchup_bursts() {
        let mut cadence = PollCadence {
            next: Instant::now(),
        };
        let now = cadence.next;
        let period = Polling.period();
        assert_eq!(POLL_HZ, 60);
        assert_eq!(period, Duration::from_nanos(16_666_666));
        assert_eq!(cadence.delay(now, period), Duration::ZERO);
        assert_eq!(
            cadence.delay(now + Duration::from_millis(1), period),
            period - Duration::from_millis(1)
        );
        assert_eq!(
            cadence.delay(now + Duration::from_secs(1), period),
            Duration::ZERO
        );
        assert_eq!(cadence.delay(now + Duration::from_secs(1), period), period);
    }
    #[test]
    fn achieved_frequency_uses_fresh_accepted_positions_only() {
        let now = Instant::now();
        let mut rate = PositionRate::default();
        assert!(rate.hz(now).is_none());
        rate.record(now);
        assert!(rate.hz(now).is_none());
        for i in 1..=50 {
            rate.record(now + Duration::from_millis(i * 20));
        }
        assert!((rate.hz(now + Duration::from_secs(1)).unwrap() - 50.0).abs() < 1e-9);
        assert!(rate.hz(now + Duration::from_millis(1251)).is_none());
        for i in 1..=350 {
            rate.record(now + Duration::from_secs(3) + Duration::from_nanos(i * 6_666_666));
        }
        assert!(rate.samples.len() <= 301);
        assert!((rate.hz(*rate.samples.back().unwrap()).unwrap() - 150.0).abs() < 0.001);
    }
    #[test]
    fn late_ram_cycles_do_not_wait_another_slot_or_create_catchup_bursts() {
        let origin = Instant::now();
        let mut cadence = PollCadence { next: origin };
        assert_eq!(
            cadence.delay(origin, Duration::from_millis(20)),
            Duration::ZERO
        );
        assert_eq!(
            cadence.delay(
                origin + Duration::from_millis(17),
                Duration::from_millis(20)
            ),
            Duration::from_millis(3)
        );
        // The second cycle took 21ms: start at 41ms, rather than waiting to 60.
        assert_eq!(
            cadence.delay(
                origin + Duration::from_millis(41),
                Duration::from_millis(20)
            ),
            Duration::ZERO
        );
        assert_eq!(
            cadence.delay(
                origin + Duration::from_millis(42),
                Duration::from_millis(20)
            ),
            Duration::from_millis(19)
        );
        // Long recovery never queues up missed cycles.
        assert_eq!(
            cadence.delay(origin + Duration::from_secs(1), Duration::from_millis(20)),
            Duration::ZERO
        );
        assert_eq!(
            cadence.delay(
                origin + Duration::from_millis(1001),
                Duration::from_millis(20)
            ),
            Duration::from_millis(19)
        );
    }
    #[test]
    fn measured_frame_format() {
        assert!(
            (parse("Tr=1,Bpm=125.5,MasBpm=125521200,OrgBpm=12600,Tim=00:07s35.5\r\n").unwrap()
                - 7.473333333)
                .abs()
                < 1e-8
        );
        for bad in [
            "Tim=00:07s35.5",
            "Tr=1,Bpm=125.5,MasBpm=125521200,OrgBpm=12600,Tim=00:60s00.0\r\n",
            "Tr=1,Bpm=125.5,MasBpm=125521200,OrgBpm=12600,Tim=00:00s75.0\r\n",
            "x,Tim=00:00sNaN\r\n",
            "E04\r\n",
        ] {
            assert_eq!(parse(bad), None);
        }
    }
    #[test]
    fn usb_ram_is_standard_without_experiment_configuration() {
        assert!(!Registry::default().paused);
        assert_eq!(ram::report()["position"], "apply");
        assert_eq!(ram::report()["loops"], "apply");
        let live = std::sync::Arc::new(Mutex::new(crate::live::LiveState::default()));
        for action in ["hybrid", "ram-research", "timing-test"] {
            assert_eq!(command(&live,json!({"action":action,"enabled":true,"position":"off","loops":"off","seconds":10})).unwrap_err(), "Unsupported USB tracking action");
        }
    }
    #[test]
    fn supported_ram_reads_do_not_return_to_bp_after_alignment() {
        let mut probe = ram::Probe::new(1, 1);
        assert!(matches!(ram_request(&probe, true).2, Query::Version));
        assert!(probe.version(b"1.30\r\n"));
        assert!(ram_request(&probe, true).0);
        probe.seed = Some((10.0, Instant::now()));
        for position in [true, false] {
            assert!(matches!(ram_request(&probe, position).2, Query::Ram(_)));
        }
    }
    fn network(number: u8) -> Value {
        json!({"number":number,"ip":format!("192.0.2.{number}"),"configurationIdentity":format!("mac:{number}"),"trackKey":format!("session:{number}:track"),"trackId":42,"sourcePlayer":4,"sourceSlot":"usb","connection":"connected","statusAgeMs":10,"position":9.0,"positionSource":"bar-phase","manualMotion":true,"playing":false,"playState":"paused"})
    }
    fn device(port: &str) -> Value {
        json!({"port":port,"path":format!("/dev/{port}"),"instance":format!("{port}:instance")})
    }
    #[test]
    fn stale_track_worker_cannot_own_retry_or_sample_updates() {
        let now = Instant::now();
        for mutation in ["token", "epoch", "stopped", "unbound", "unloaded"] {
            let mut registry = Registry::default();
            let deck = network(1);
            let token = registry.insert(device("a"), deck.clone()).unwrap();
            registry.observe(&mut [deck], Duration::ZERO, now);
            let session = registry.sessions.get_mut("a").unwrap();
            let epoch = session.track_epoch;
            assert!(session.owns_track_request(token, epoch));
            match mutation {
                "token" => session.token += 1,
                "epoch" => session.track_epoch += 1,
                "stopped" => session.running = false,
                "unbound" => session.binding = None,
                "unloaded" => session.track = None,
                _ => unreachable!(),
            }
            assert!(!session.owns_track_request(token, epoch), "{mutation}");
        }
    }
    #[test]
    fn unloaded_firmware_read_is_session_bound_and_rejects_stale_replies() {
        let now = Instant::now();
        let mut empty = network(1);
        empty["trackKey"] = Value::Null;
        empty["playState"] = json!("no track");
        for mutation in [
            "track", "loading", "binding", "instance", "stopped", "network",
        ] {
            let mut registry = Registry::default();
            let token = registry.insert(device("a"), empty.clone()).unwrap();
            registry.observe(&mut [empty.clone()], Duration::ZERO, now);
            let ticket = registry
                .idle_firmware_ticket("a", token)
                .expect("idle player eligible");
            match mutation {
                "track" => registry.observe(&mut [network(1)], Duration::ZERO, now),
                "loading" => {
                    let mut loading = empty.clone();
                    loading["playState"] = json!("loading");
                    registry.observe(&mut [loading], Duration::ZERO, now);
                }
                "binding" => {
                    registry.sessions.get_mut("a").unwrap().binding =
                        Some(json!({"number":2,"ip":"192.0.2.2","configurationIdentity":"mac:2"}))
                }
                "instance" => {
                    registry.sessions.get_mut("a").unwrap().device["instance"] =
                        json!("replacement")
                }
                "stopped" => registry.sessions.get_mut("a").unwrap().running = false,
                "network" => registry.sessions.get_mut("a").unwrap().waiting = "waiting-network",
                _ => unreachable!(),
            }
            assert!(
                !registry.record_idle_firmware_reply("a", &ticket, b"1.44\r\n"),
                "{mutation}"
            );
            assert_eq!(registry.sessions["a"].ram_firmware, None, "{mutation}");
        }
        let mut registry = Registry::default();
        let old = registry.insert(device("a"), empty.clone()).unwrap();
        registry.observe(&mut [empty.clone()], Duration::ZERO, now);
        let ticket = registry.idle_firmware_ticket("a", old).unwrap();
        assert!(!registry.record_idle_firmware_reply("a", &ticket, b"1.44"));
        assert_eq!(registry.sessions["a"].ram_firmware, None);
        registry.finish("a", old, Ok(()));
        let new = registry.insert(device("a"), empty.clone()).unwrap();
        registry.observe(&mut [empty], Duration::ZERO, now);
        assert!(!registry.record_idle_firmware_reply("a", &ticket, b"1.44\r\n"));
        assert_eq!(registry.sessions["a"].ram_firmware, None);
        let current = registry.idle_firmware_ticket("a", new).unwrap();
        assert!(registry.record_idle_firmware_reply("a", &current, b"1.44\r\n"));
        assert_eq!(registry.sessions["a"].ram_firmware.as_deref(), Some("1.44"));
        assert!(
            registry.idle_firmware_ticket("a", new).is_none(),
            "do not poll repeatedly after success"
        );
        let mut other = Registry::default();
        let token = other.insert(device("b"), network(2)).unwrap();
        let mut unloaded = network(2);
        unloaded["trackKey"] = Value::Null;
        unloaded["playState"] = json!("no track");
        other.observe(&mut [unloaded], Duration::ZERO, now);
        let ticket = other.idle_firmware_ticket("b", token).unwrap();
        assert!(other.record_idle_firmware_reply("b", &ticket, b"1.33\r\n"));
        assert_eq!(other.sessions["b"].ram_firmware.as_deref(), Some("1.33"));
        assert_eq!(other.sessions["b"].ram_state, "unsupported");
    }
    #[test]
    fn idle_firmware_read_requires_an_explicit_unloaded_stopped_state() {
        let now = Instant::now();
        for state in ["loading", "paused", "cued", "unknown"] {
            let mut deck = network(1);
            deck["trackKey"] = Value::Null;
            deck["playState"] = json!(state);
            let mut registry = Registry::default();
            let token = registry.insert(device("a"), deck.clone()).unwrap();
            registry.observe(&mut [deck], Duration::ZERO, now);
            assert!(
                registry.idle_firmware_ticket("a", token).is_none(),
                "{state}"
            );
        }
        for (state, playing, track) in [
            ("no track", true, false),
            ("no track", false, true),
            ("spun down", true, false),
        ] {
            let mut deck = network(1);
            deck["playState"] = json!(state);
            deck["playing"] = json!(playing);
            if !track {
                deck["trackKey"] = Value::Null;
            }
            let mut registry = Registry::default();
            let token = registry.insert(device("a"), deck.clone()).unwrap();
            registry.observe(&mut [deck], Duration::ZERO, now);
            assert!(
                registry.idle_firmware_ticket("a", token).is_none(),
                "{state}"
            );
        }
        let mut deck = network(1);
        deck["trackKey"] = Value::Null;
        deck["playState"] = json!("spun down");
        let mut registry = Registry::default();
        let token = registry.insert(device("a"), deck.clone()).unwrap();
        registry.observe(&mut [deck], Duration::ZERO, now);
        assert!(registry.idle_firmware_ticket("a", token).is_some());
    }
    #[test]
    fn stale_firmware_reply_cannot_identify_a_replacement_or_new_track_epoch() {
        let now = Instant::now();
        let mut registry = Registry::default();
        let mut deck = network(1);
        let old_token = registry.insert(device("a"), deck.clone()).unwrap();
        registry.observe(&mut [deck.clone()], Duration::ZERO, now - TRACK_SETTLE);
        let old_epoch = registry.request_epoch("a", old_token, now).unwrap();
        let mut first_probe = ram::Probe::new(1, old_epoch);
        assert_eq!(
            registry.record_firmware_reply(
                "a",
                old_token,
                old_epoch,
                now,
                &mut first_probe,
                b"1.44\r\n"
            ),
            Some(true)
        );
        assert_eq!(registry.sessions["a"].ram_firmware.as_deref(), Some("1.44"));

        deck["trackKey"] = json!("a-different-track");
        registry.observe(&mut [deck.clone()], Duration::ZERO, now - TRACK_SETTLE);
        let new_epoch = registry.request_epoch("a", old_token, now).unwrap();
        assert_ne!(new_epoch, old_epoch);
        let mut stale_probe = ram::Probe::new(1, old_epoch);
        assert_eq!(
            registry.record_firmware_reply(
                "a",
                old_token,
                old_epoch,
                now,
                &mut stale_probe,
                b"1.30\r\n"
            ),
            None
        );
        assert_eq!(stale_probe.firmware, None);
        assert_eq!(registry.sessions["a"].ram_firmware.as_deref(), Some("1.44"));

        registry.finish("a", old_token, Ok(()));
        let replacement = network(2);
        let new_token = registry.insert(device("a"), replacement.clone()).unwrap();
        registry.observe(&mut [replacement], Duration::ZERO, now - TRACK_SETTLE);
        let replacement_epoch = registry.request_epoch("a", new_token, now).unwrap();
        assert_eq!(
            registry.record_firmware_reply(
                "a",
                old_token,
                old_epoch,
                now,
                &mut stale_probe,
                b"1.44\r\n"
            ),
            None
        );
        assert_eq!(registry.sessions["a"].ram_firmware, None);
        let mut replacement_probe = ram::Probe::new(1, replacement_epoch);
        assert_eq!(
            registry.record_firmware_reply(
                "a",
                new_token,
                replacement_epoch,
                now,
                &mut replacement_probe,
                b"1.33\r\n"
            ),
            Some(false)
        );
        assert_eq!(registry.sessions["a"].ram_firmware.as_deref(), Some("1.33"));
        assert_eq!(registry.sessions["a"].ram_state, "unsupported");
        let mut late_probe = ram::Probe::new(1, replacement_epoch);
        let session = registry.sessions.get_mut("a").unwrap();
        session.running = false;
        assert_eq!(
            registry.record_firmware_reply(
                "a",
                new_token,
                replacement_epoch,
                now,
                &mut late_probe,
                b"1.44\r\n"
            ),
            None
        );
        assert_eq!(registry.sessions["a"].ram_firmware.as_deref(), Some("1.33"));
    }
    #[test]
    fn ram_loop_overlay_preserves_network_guards_and_falls_back_on_exit() {
        let now = Instant::now();
        let mut d = network(1);
        d["playState"] = json!("looping");
        d["playing"] = json!(true);
        d["manualMotion"] = json!(false);
        d["reverse"] = json!(false);
        d["bpm"] = json!(120.0);
        let mut r = Registry::default();
        let token = r.insert(device("a"), d.clone()).unwrap();
        r.observe(&mut [d.clone()], Duration::ZERO, now - TRACK_SETTLE);
        let epoch = r.sessions["a"].track_epoch;
        r.record("a", token, epoch, 11.0, now, 1);
        r.sessions.get_mut("a").unwrap().ram_loop = Some(ram::LoopSample {
            start: 10.0,
            end: 12.0,
            at: now,
            epoch,
        });
        let mut decks = vec![d.clone()];
        r.observe(&mut decks, Duration::ZERO, now);
        assert_eq!(decks[0]["loop"]["source"], "usb-ram-candidate");
        d["playState"] = json!("playing");
        let mut decks = vec![d.clone()];
        r.observe(&mut decks, Duration::ZERO, now);
        assert!(decks[0]["loop"].is_null());
        d["playState"] = json!("looping");
        d["trackKey"] = json!("different-track");
        let mut decks = vec![d];
        r.observe(&mut decks, Duration::ZERO, now);
        assert!(decks[0]["loop"].is_null());
        assert!(r.sessions["a"].ram_loop.is_none());
    }
    #[test]
    fn delayed_firmware_reply_is_not_a_position_or_ram_sample() {
        for reply in [b"1.44\r\n".as_slice(), b"1.33\r\n".as_slice()] {
            assert!(firmware_reply_text(reply).is_some());
            assert!(parse(std::str::from_utf8(reply).unwrap()).is_none());
            assert!(ram::parse_words(reply, 1).is_none());
            assert!(ram::parse_words(reply, 2).is_none());
        }
    }
    #[test]
    fn fixed_commands_and_four_report_hardware_reply() {
        assert_eq!(&Query::Position.report()[..5], b"\0BP\r\0");
        assert_eq!(Query::StartupPosition.report(), Query::Position.report());
        assert_eq!(&Query::OpenMonitor.report()[..7], b"\0$CDJ\r\0");
        assert_eq!(&Query::Version.report()[..5], b"\0?V\r\0");
        let read = ram::Read {
            address: 0x0491b268,
            words: 1,
        };
        assert_eq!(&Query::Ram(read).report()[..14], b"\x00491b268,0LR\r\0");
        let mut scalar = Reply::default();
        let mut value = [0; 20];
        value[..9].copy_from_slice(b"00002710 ");
        assert!(!scalar.push(&value).unwrap());
        let mut end = [0; 20];
        end[..2].copy_from_slice(b"\r\n");
        assert!(scalar.push(&end).unwrap());
        assert_eq!(ram::parse_words(&scalar.bytes, 1), Some(vec![10000]));
        let text = b"Tr=1,Bpm=124.7,MasBpm=124677000,OrgBpm=12600,Tim=00:07s35.5\r\n";
        let mut reply = Reply::default();
        for (index, chunk) in text.chunks(20).enumerate() {
            let mut report = [0; 20];
            report[..chunk.len()].copy_from_slice(chunk);
            assert_eq!(reply.push(&report).unwrap(), index == 3);
        }
        assert_eq!(reply.bytes, text);
        assert!(parse(std::str::from_utf8(&reply.bytes).unwrap()).is_some());
        assert!(Reply::default().push(&[0; 19]).is_err());
        let mut invalid_padding = [0; 20];
        invalid_padding[1] = b'x';
        assert!(Reply::default().push(&invalid_padding).is_err());
        assert!(Reply::default().push(&[255; 20]).is_err());
    }
    /// Real fixed-address reads, both loop layouts, using the production transport.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    #[ignore = "requires two CDJs, stopped CDJCompanion USB sessions, explicit opt-in"]
    fn hardware_direct_usb_ram() {
        assert_eq!(
            std::env::var("OLC_USB_POSITION_HARDWARE_TEST").as_deref(),
            Ok("1")
        );
        let devices = devices();
        assert_eq!(devices.len(), 2);
        let workers: Vec<_>=devices.into_iter().enumerate().map(|(slot, device)| std::thread::spawn(move || {
            let mut file=direct::Transport::open(&device).unwrap();
            drain_until_quiet(&mut file).unwrap();
            open_monitor(&mut file).unwrap();
            let version=exchange(&mut file, Query::Version).unwrap();
            let mut probe=ram::Probe::new(1,1);
            assert!(probe.version(&version), "Unsupported firmware");
            let mut positions=0; let mut boundaries=0; let mut snapshots=0;
            for reader in [ram::LoopReader::Endpoints, ram::LoopReader::CachedSpan] {
                probe.set_loop_reader(reader);
                for i in 0..250 {
                    wait_for_slot(slot);
                    let read=probe.primary_read(i%2==0).unwrap();
                    let bytes=exchange(&mut file,Query::Ram(read)).unwrap();
                    let words=ram::parse_words(&bytes,read.words).unwrap();
                    if ram::Probe::position_read(read) { positions+=1; }
                    else {
                        boundaries+=1;
                        if matches!(probe.accept_loop(words,Instant::now()),Ok(Some(_))) { snapshots+=1; }
                    }
                }
            }
            println!("DIRECT_USB_RAM_RESULT {}",json!({"device":device,"firmware":probe.firmware_name(),"positionReplies":positions,"boundaryReplies":boundaries,"coherentSnapshots":snapshots}));
            assert_eq!(positions,250); assert_eq!(boundaries,250);
        })).collect();
        for worker in workers {
            worker.join().unwrap();
        }
    }
    /// Run explicitly on a Linux host; never changes network identity or loads tracks.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    #[ignore = "requires two connected CDJ-2000NXS USB interfaces and explicit hardware opt-in"]
    fn hardware_dual_usb_transport() {
        assert_eq!(
            std::env::var("OLC_USB_POSITION_HARDWARE_TEST").as_deref(),
            Ok("1")
        );
        let seconds: u64 = std::env::var("OLC_USB_POSITION_TEST_SECONDS")
            .unwrap_or("5".into())
            .parse()
            .unwrap();
        assert!((1..=30).contains(&seconds));
        let devices = devices();
        assert_eq!(
            devices.len(),
            2,
            "exactly two verified interfaces are required"
        );
        let threads: Vec<_> = devices.into_iter().enumerate().map(|(slot,device)| std::thread::spawn(move || {
            let mut file = direct::Transport::open(&device).unwrap();
            drain_until_quiet(&mut file).unwrap();
            wait_for_slot(slot);
            open_monitor(&mut file).unwrap_or_else(|e|panic!("{} handshake: {e}",device["label"]));
            let started = Instant::now();
            let mut times = Vec::new();
            for id in 0..seconds*50 {
                wait_for_slot(slot);
                assert!(devices_still_present(&device));
                let sent = Instant::now();
                let reply = exchange(&mut file,Query::Position).unwrap_or_else(|e|panic!("{} query {id}: {e}",device["label"]));
                let position = parse(std::str::from_utf8(&reply).unwrap()).unwrap_or_else(||panic!("{} query {id} invalid reply: {:?}",device["label"],String::from_utf8_lossy(&reply)));
                times.push(sent.elapsed().as_secs_f64()*1000.0);
                assert!(position.is_finite());

            }
            times.sort_by(f64::total_cmp);
            println!("USB_TRANSPORT_RESULT {}",json!({"device":device,"replies":times.len(),"medianRoundTripMs":times[times.len()/2],"p95RoundTripMs":times[times.len()*95/100],"maxRoundTripMs":times.last(),"elapsedSeconds":started.elapsed().as_secs_f64()}));
        })).collect();
        let outcomes: Vec<_> = threads.into_iter().map(|thread| thread.join()).collect();
        assert!(
            outcomes.iter().all(Result::is_ok),
            "At least one USB transport failed; all workers have closed"
        );
    }
    /// Isolated transport test: synthetic network identity stays in this test
    /// process only; no network discovery/source/playback messages are sent.
    #[test]
    fn dual_usb_queries_are_staggered_on_one_monotonic_cadence() {
        assert_eq!(phase_delay(Duration::ZERO, 0), Duration::ZERO);
        assert_eq!(phase_delay(Duration::ZERO, 1), Duration::from_millis(10));
        assert_eq!(
            phase_delay(Duration::from_millis(6), 0),
            Duration::from_millis(14)
        );
        assert_eq!(
            phase_delay(Duration::from_millis(6), 1),
            Duration::from_millis(4)
        );
        assert_eq!(
            phase_delay(Duration::from_millis(51), 1),
            Duration::from_millis(19)
        );
    }
    fn ready_pair(now: Instant) -> (Registry, u64, u64) {
        let mut r = Registry::default();
        let a = r.insert(device("a"), network(1)).unwrap();
        let b = r.insert(device("b"), network(2)).unwrap();
        r.observe(
            &mut [network(1), network(2)],
            Duration::ZERO,
            now - Duration::from_secs(1),
        );
        let ea = r.request_epoch("a", a, now).unwrap();
        let eb = r.request_epoch("b", b, now).unwrap();
        r.record("a", a, ea, 7.5, now - Duration::from_millis(10), 1);
        r.record("b", b, eb, 18.25, now - Duration::from_millis(10), 1);
        (r, a, b)
    }
    #[test]
    fn forward_usb_loops_use_the_same_continuous_clock_as_normal_playback() {
        let now = Instant::now();
        for play_state in ["playing", "looping"] {
            for manual in [false, true] {
                let mut d = network(1);
                d["playState"] = json!(play_state);
                d["playing"] = json!(true);
                d["manualMotion"] = json!(manual);
                d["reverse"] = json!(false);
                let mut r = Registry::default();
                let token = r.insert(device("a"), d.clone()).unwrap();
                r.observe(
                    std::slice::from_mut(&mut d),
                    Duration::ZERO,
                    now - TRACK_SETTLE,
                );
                let epoch = r.sessions["a"].track_epoch;
                r.record("a", token, epoch, 10.0, now, 1);
                r.observe(std::slice::from_mut(&mut d), Duration::ZERO, now);
                assert_eq!(d["manualMotion"], manual, "{play_state}");
                assert_eq!(d["usbPositionMethod"], "ram-ms");
            }
        }
    }
    #[test]
    fn both_decks_use_usb_for_either_master_role() {
        for master in [1, 2] {
            let now = Instant::now();
            let (mut r, _, _) = ready_pair(now);
            let mut decks = [network(1), network(2)];
            for d in &mut decks {
                d["master"] = json!(d["number"] == master);
            }
            r.observe(&mut decks, Duration::ZERO, now);
            assert_eq!(decks[0]["position"], 7.5);
            assert_eq!(decks[1]["position"], 18.25);
            for d in &decks {
                assert_eq!(d["positionSource"], "usb-bp");
                assert_eq!(d["usbTracking"]["state"], "receiving");
            }
            assert_ne!(decks[0]["observationId"], decks[1]["observationId"]);
        }
    }
    #[test]
    fn enable_without_track_waits_and_loaded_track_starts_automatically() {
        let now = Instant::now();
        let mut r = Registry::default();
        let mut empty = network(1);
        empty["trackKey"] = Value::Null;
        empty["playState"] = json!("no track");
        let token = r.insert(device("a"), empty.clone()).unwrap();
        r.observe(&mut [empty], Duration::ZERO, now);
        assert!(r.running("a", token));
        assert!(r.request_epoch("a", token, now).is_none());
        assert_eq!(r.sessions["a"].status(now), "waiting-track");
        r.observe(&mut [network(1)], Duration::ZERO, now);
        assert!(r.request_epoch("a", token, now).is_none());
        let later = now + TRACK_SETTLE;
        let epoch = r.request_epoch("a", token, later).unwrap();
        r.record("a", token, epoch, 12.25, later, 1);
        let mut decks = [network(1)];
        r.observe(&mut decks, Duration::ZERO, later);
        assert_eq!(decks[0]["position"], 12.25);
        assert_eq!(decks[0]["positionSource"], "usb-bp");
    }
    #[test]
    fn track_changes_invalidate_inflight_samples_without_disabling_the_deck() {
        let now = Instant::now();
        let (mut r, a, b) = ready_pair(now);
        let old = r.request_epoch("a", a, now).unwrap();
        let mut changed = network(1);
        changed["trackKey"] = json!("different track");
        changed["trackId"] = json!(99);
        let mut decks = [changed.clone(), network(2)];
        r.observe(&mut decks, Duration::ZERO, now);
        assert!(r.running("a", a) && r.running("b", b));
        assert_eq!(decks[0]["positionSource"], "bar-phase");
        assert_eq!(decks[1]["positionSource"], "usb-bp");
        r.record("a", a, old, 999.0, now, 2);
        assert!(r.sessions["a"].sample.is_none());
        let later = now + TRACK_SETTLE;
        let next = r.request_epoch("a", a, later).unwrap();
        assert_ne!(old, next);
        r.record("a", a, next, 1.5, later, 3);
        let mut decks = [changed.clone(), network(2)];
        r.observe(&mut decks, Duration::ZERO, later);
        assert_eq!(decks[0]["position"], 1.5);
        // Reloading the same track through a loading state also invalidates it.
        changed["playState"] = json!("loading");
        r.observe(&mut [changed], Duration::ZERO, later);
        assert!(r.sessions["a"].sample.is_none());
        assert!(r.request_epoch("a", a, later).is_none());
    }
    #[test]
    fn failed_usb_retains_deck_identity_and_explains_network_fallback() {
        let now = Instant::now();
        let (mut r, a, b) = ready_pair(now);
        r.finish("a", a, Err("Malformed USB BP reply".into()));
        let mut decks = [network(1), network(2)];
        r.observe(&mut decks, Duration::ZERO, now);
        assert_eq!(decks[0]["positionSource"], "bar-phase");
        assert_eq!(decks[0]["usbTracking"]["state"], "error");
        assert_eq!(decks[0]["usbTracking"]["error"], "Malformed USB BP reply");
        assert_eq!(r.sessions["a"].target["number"], 1);
        assert!(r.running("b", b));
        assert_eq!(decks[1]["positionSource"], "usb-bp");
    }
    #[test]
    fn network_staleness_suspends_samples_and_identity_changes_stop_only_that_deck() {
        let now = Instant::now();
        let (mut r, a, _) = ready_pair(now);
        let mut stale = network(1);
        stale["statusAgeMs"] = json!(1000);
        r.observe(&mut [stale, network(2)], Duration::ZERO, now);
        assert!(r.running("a", a));
        assert!(r.request_epoch("a", a, now).is_none());
        assert_eq!(r.sessions["a"].status(now), "waiting-network");
        let (mut r, a, b) = ready_pair(now);
        let mut changed = network(1);
        changed["configurationIdentity"] = json!("changed");
        r.observe(&mut [changed, network(2)], Duration::ZERO, now);
        assert!(!r.running("a", a));
        assert!(r.running("b", b));
    }
    #[test]
    fn duplicate_mapping_stop_and_late_worker_protection() {
        let now = Instant::now();
        let (mut r, a, b) = ready_pair(now);
        assert!(r.insert(device("a"), network(3)).is_err());
        assert!(r.insert(device("c"), network(1)).is_err());
        assert!(r.insert(device("c"), network(3)).is_err());
        assert!(r.stop(Some("unknown")).is_err());
        r.stop(Some("a")).unwrap();
        assert!(!r.running("a", a));
        assert!(r.running("b", b));
        assert!(r.insert(device("a"), network(1)).is_err());
        r.finish("a", a, Ok(()));
        let next = r.insert(device("a"), network(1)).unwrap();
        r.finish("a", a, Err("old worker error".into()));
        assert!(r.running("a", next));
        r.stop(None).unwrap();
        assert!(!r.running("a", next) && !r.running("b", b));
    }
    #[test]
    fn errors_recover_and_never_publish_a_previous_track_or_failed_sample() {
        let now = Instant::now();
        let (mut r, a, b) = ready_pair(now);
        let epoch = r.request_epoch("a", a, now).unwrap();
        r.recover("a", a, "truncated response".into());
        assert!(r.running("a", a) && r.running("b", b));
        assert_eq!(r.sessions["a"].status(now), "recovering");
        r.record("a", a, epoch, 999.0, now, 100);
        assert!(r.sessions["a"].sample.is_none());
        let mut decks = [network(1), network(2)];
        r.observe(&mut decks, Duration::ZERO, now);
        assert_eq!(decks[0]["positionSource"], "bar-phase");
        assert_eq!(decks[1]["positionSource"], "usb-bp");
        let later = now + TRACK_SETTLE;
        let epoch = r.request_epoch("a", a, later).unwrap();
        r.record("a", a, epoch, 1.0, later, 101);
        let mut decks = [network(1), network(2)];
        r.observe(&mut decks, Duration::ZERO, later);
        assert_eq!(decks[0]["position"], 1.0);
        assert!(r.sessions["a"].error.is_none());
        assert_eq!(r.sessions["a"].failures, 1);
        for failure in [1, 2, 3, 8, u32::MAX] {
            assert!(retry_delay(failure) <= Duration::from_secs(4));
        }
    }
    #[test]
    fn network_renumbering_and_ip_change_follow_the_same_physical_mac() {
        let now = Instant::now();
        let (mut r, a, _) = ready_pair(now);
        let mut deck = network(1);
        deck["number"] = json!(3);
        deck["ip"] = json!("192.0.2.99");
        r.observe(&mut [deck.clone(), network(2)], Duration::ZERO, now);
        assert!(r.running("a", a));
        assert!(r.sessions["a"].sample.is_none());
        assert_eq!(r.sessions["a"].target["number"], 3);
        let later = now + TRACK_SETTLE;
        let epoch = r.request_epoch("a", a, later).unwrap();
        r.record("a", a, epoch, 3.0, later, 20);
        let mut decks = [deck];
        r.observe(&mut decks, Duration::ZERO, later);
        assert_eq!(decks[0]["positionSource"], "usb-bp");
    }
    #[test]
    fn every_track_gets_a_fresh_generation_and_explicit_stop_blocks_recovery() {
        let now = Instant::now();
        let mut r = Registry::default();
        let token = r.insert(device("a"), network(1)).unwrap();
        let mut previous = None;
        for i in 0..100 {
            let at = now + Duration::from_secs(i);
            let mut deck = network(1);
            deck["trackKey"] = json!(format!("track-{i}"));
            r.observe(&mut [deck.clone()], Duration::ZERO, at);
            if let Some(epoch) = previous {
                r.record("a", token, epoch, 999.0, at, 999);
                assert!(r.sessions["a"].sample.is_none());
            }
            let ready = at + TRACK_SETTLE;
            let epoch = r.request_epoch("a", token, ready).unwrap();
            r.record("a", token, epoch, i as f64, ready, i);
            let mut decks = [deck];
            r.observe(&mut decks, Duration::ZERO, ready);
            assert_eq!(decks[0]["position"], json!(i as f64));
            previous = Some(epoch);
        }
        r.remember(&device("a"), &network(1)).unwrap();
        r.stop(Some("a")).unwrap();
        r.recover("a", token, "late failure".into());
        assert!(!r.running("a", token));
        assert_eq!(r.mappings["a"]["enabled"], false);
        assert!(!r.paused);
        r.stop(None).unwrap();
        assert!(r.paused);
    }
    #[test]
    fn remembered_cables_roundtrip_without_auto_enabling() {
        let path = std::env::temp_dir().join(format!(
            "olc-usb-mapping-test-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut r = Registry {
            storage: Some(path.clone()),
            ..Registry::default()
        };
        r.remember(&device("a"), &network(1)).unwrap();
        r.remember(&device("b"), &network(2)).unwrap();
        let mappings = parse_mappings(&std::fs::read(&path).unwrap()).unwrap();
        let restored = Registry {
            mappings,
            ..Registry::default()
        };
        assert_eq!(restored.mappings.len(), 2);
        assert!(restored.sessions.is_empty());
        assert!(parse_mappings(b"not json").is_err());
        let mut decks = [network(1), network(2)];
        r.observe(&mut decks, Duration::ZERO, Instant::now());
        assert_eq!(decks[0]["usbTracking"]["state"], "disabled");
        std::fs::remove_file(path).unwrap();
    }
}
