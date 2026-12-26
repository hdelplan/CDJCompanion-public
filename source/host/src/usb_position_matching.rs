#![cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
//! Conservative cross-transport association. An IP is not a USB identity.
use super::*;

/// Compare a candidate six-byte value from two little-endian RAM words with
/// fresh network identities. This is not wired to USB discovery or install:
/// the candidate's address, provisioning and physical transport are unproven.
#[allow(dead_code)]
pub(super) fn direct_identity_candidate(
    words: &[u32],
    decks: &[Value],
    network_age: Duration,
) -> Option<Value> {
    let [first, second] = words else {
        return None;
    };
    let a = first.to_le_bytes();
    let b = second.to_le_bytes();
    let mac = [a[0], a[1], a[2], a[3], b[0], b[1]];
    if mac == [0; 6] || mac[0] & 1 != 0 {
        return None;
    }
    let identity = format!("mac:{}", prolink_proto::MacAddress(mac));
    let mut matches = decks.iter().filter(|deck| {
        fresh(deck, network_age)
            && deck["configurationIdentity"].as_str() == Some(identity.as_str())
    });
    let found = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(found.clone())
}

#[derive(Default)]
pub(super) struct Evidence {
    identity: String,
    track: String,
    first: Option<Instant>,
    last_observation: String,
    observations: usize,
    usb_min: f64,
    usb_max: f64,
    net_min: f64,
    net_max: f64,
}
impl Evidence {
    pub(super) fn observe(
        &mut self,
        seconds: f64,
        original_bpm: f64,
        current_bpm: Option<f64>,
        decks: &[Value],
        now: Instant,
    ) -> Option<Value> {
        let matches: Vec<_> = decks
            .iter()
            .filter(|d| {
                if !fresh(d, Duration::ZERO) || loaded_track(d).is_none() {
                    return false;
                }
                let Some(bpm) = d["originalBpm"].as_f64() else {
                    return false;
                };
                let Some(position) = d["position"].as_f64() else {
                    return false;
                };
                let age = d["positionAgeMs"]
                    .as_f64()
                    .unwrap_or(d["statusAgeMs"].as_f64().unwrap_or(1000.0));
                let tolerance = if d["positionQuality"] == "coarse" {
                    60.0 / bpm + 0.15
                } else {
                    0.15
                };
                original_bpm > 0.0
                    && bpm > 0.0
                    && (bpm - original_bpm).abs() <= 0.021
                    && current_bpm.is_none_or(|usb| {
                        d["bpm"]
                            .as_f64()
                            .is_some_and(|net| (usb - net).abs() <= 0.065)
                    })
                    && age < 250.0
                    && (position - seconds).abs() <= tolerance
            })
            .collect();
        if matches.len() != 1 {
            *self = Self::default();
            return None;
        }
        let deck = matches[0];
        let identity = deck["configurationIdentity"].as_str()?;
        let track = deck["trackKey"].as_str()?;
        let position = deck["position"].as_f64()?;
        if self.identity != identity || self.track != track || self.first.is_none() {
            *self = Self {
                identity: identity.into(),
                track: track.into(),
                first: Some(now),
                usb_min: seconds,
                usb_max: seconds,
                net_min: position,
                net_max: position,
                ..Self::default()
            };
        }
        self.usb_min = self.usb_min.min(seconds);
        self.usb_max = self.usb_max.max(seconds);
        self.net_min = self.net_min.min(position);
        self.net_max = self.net_max.max(position);
        let observation = deck["observationId"].as_str().unwrap_or("");
        if !observation.is_empty() && self.last_observation != observation {
            self.observations += 1;
            self.last_observation = observation.into();
        }
        (now.saturating_duration_since(self.first?) >= Duration::from_secs(2)
            && self.observations >= 8
            && ((self.usb_max - self.usb_min >= 0.5 && self.net_max - self.net_min >= 0.5)
                || decks
                    .iter()
                    .filter_map(|d| d["originalBpm"].as_f64())
                    .filter(|b| (*b - original_bpm).abs() <= 0.021)
                    .count()
                    == 1
                || current_bpm.is_some_and(|usb| {
                    decks
                        .iter()
                        .filter(|d| {
                            d["originalBpm"]
                                .as_f64()
                                .is_some_and(|b| (b - original_bpm).abs() <= 0.021)
                                && d["bpm"].as_f64().is_some_and(|b| (b - usb).abs() <= 0.065)
                        })
                        .count()
                        == 1
                })))
        .then(|| deck.clone())
    }
}
pub(super) fn original_bpm(reply: &str) -> Option<f64> {
    parse(reply)?;
    let value = reply
        .split(',')
        .find_map(|v| v.strip_prefix("OrgBpm="))?
        .parse::<f64>()
        .ok()?
        / 100.0;
    value.is_finite().then_some(value)
}
pub(super) fn verified_mapping(mapping: &Value, device: &Value, boot: &str) -> bool {
    !boot.is_empty()
        && mapping["device"]["bootId"] == boot
        && mapping["device"]["instance"].is_string()
        && mapping["device"]["instance"] == device["instance"]
}
fn current_bpm(reply: &str) -> Option<f64> {
    parse(reply)?;
    let value = reply
        .split(',')
        .find_map(|v| v.strip_prefix("Bpm="))?
        .parse::<f64>()
        .ok()?;
    (value.is_finite() && value > 0.0).then_some(value)
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn discovery(status: &str, message: &str, error: Option<&str>) {
    let value = json!({"state":status,"message":message,"error":error});
    let changed = {
        let mut r = state().lock().unwrap();
        let changed = r.discovery != value;
        r.discovery = value.clone();
        changed
    };
    if changed {
        diagnostics::event(json!({"event":"usb-discovery-state","discovery":value}));
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
struct Probe {
    device: Value,
    file: direct::Transport,
    evidence: Evidence,
    latest: Option<Value>,
    signature: Value,
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Probe {
    fn open(device: Value) -> Result<Self, String> {
        let mut file = direct::Transport::open(&device)?;
        drain_until_quiet(&mut file)?;
        open_monitor(&mut file)?;
        Ok(Self {
            device,
            file,
            evidence: Evidence::default(),
            latest: None,
            signature: Value::Null,
        })
    }
    fn observe(&mut self, decks: &[Value]) -> Result<(), String> {
        if !devices_still_present(&self.device) {
            return Err("USB disconnected".into());
        }
        let reply = exchange(&mut self.file, Query::Position).map_err(|e| e.to_string())?;
        let text = std::str::from_utf8(&reply).map_err(|e| e.to_string())?;
        let seconds = parse(text).ok_or("Malformed USB identification reply")?;
        let bpm = original_bpm(text).ok_or("Missing USB tempo")?;
        let tempo = current_bpm(text).ok_or("Missing USB playback tempo")?;
        self.signature = json!({"position":seconds,"originalBpm":bpm,"bpm":tempo});
        self.latest = self
            .evidence
            .observe(seconds, bpm, Some(tempo), decks, Instant::now());
        Ok(())
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn start(live: &crate::live::Shared, body: Value) {
    if let Err(error) = command(live, body) {
        discovery(
            "retrying",
            "USB tracking could not start; retrying automatically. ProDJ Link remains active.",
            Some(&error),
        );
    }
}
/// Runs independently of network discovery; no source identity or playback commands.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn supervise(live: crate::live::Shared) {
    let boot = boot_id();
    let mut probes: BTreeMap<String, Probe> = BTreeMap::new();
    let mut retries: BTreeMap<String, (Instant, u32)> = BTreeMap::new();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let devices = devices();
        let decks = {
            let l = live.lock().unwrap();
            l.decks
                .iter()
                .filter(|d| {
                    fresh(d, l.last_update.elapsed())
                        && d["name"].as_str().is_some_and(|n| {
                            n.to_ascii_uppercase().contains("2000")
                                && n.to_ascii_uppercase().contains("NEXUS")
                        })
                })
                .cloned()
                .collect::<Vec<_>>()
        };
        let (paused, identifying, mappings, busy) = {
            let r = state().lock().unwrap();
            (
                r.paused || r.mapping_error.is_some(),
                r.identifying_until.is_some_and(|at| Instant::now() < at),
                r.mappings.clone(),
                r.sessions
                    .iter()
                    .filter(|(_, s)| s.running)
                    .map(|(p, _)| p.clone())
                    .collect::<Vec<_>>(),
            )
        };
        if paused || identifying {
            probes.clear();
            discovery(
                if paused {
                    "paused"
                } else {
                    "manual-identification"
                },
                if paused {
                    "USB tracking is paused or its saved settings need attention."
                } else {
                    "USB cable identification is in progress."
                },
                None,
            );
            continue;
        }
        let mut assigned = Vec::new();
        for device in &devices {
            let port = device["port"].as_str().unwrap();
            if let Some(mapping) = mappings.get(port) {
                if mapping["enabled"] == false {
                    continue;
                }
                if verified_mapping(mapping, device, &boot)
                    && let Some(deck) = decks.iter().find(|d| {
                        d["configurationIdentity"] == mapping["deck"]["configurationIdentity"]
                    })
                {
                    assigned.push(deck["configurationIdentity"].clone());
                    probes.remove(port);
                    if !busy.iter().any(|p| p == port) {
                        start(
                            &live,
                            json!({"automatic":true,"instance":device["instance"],"path":device["path"],"port":port,"number":deck["number"],"ip":deck["ip"],"configurationIdentity":deck["configurationIdentity"]}),
                        );
                    }
                }
            }
        }
        let unknown: Vec<_> = devices
            .iter()
            .filter(|d| {
                let p = d["port"].as_str().unwrap();
                !busy.iter().any(|v| v == p)
                    && mappings
                        .get(p)
                        .is_none_or(|m| m["enabled"] != false && !verified_mapping(m, d, &boot))
            })
            .cloned()
            .collect();
        let remaining: Vec<_> = decks
            .iter()
            .filter(|d| !assigned.contains(&d["configurationIdentity"]))
            .cloned()
            .collect();
        probes.retain(|p, probe| {
            unknown
                .iter()
                .any(|d| d["port"] == *p && d["instance"] == probe.device["instance"])
        });
        retries.retain(|p, _| unknown.iter().any(|d| d["port"] == *p));
        if unknown.is_empty() {
            discovery(
                "assigned",
                "USB cables verified. Tracking starts automatically when a track is loaded.",
                None,
            );
            continue;
        }
        // Cardinality must describe the complete rig. One visible IP among two
        // USB devices is not enough to decide which cable it owns.
        if devices.len() != decks.len() || devices.is_empty() || devices.len() > 2 {
            probes.clear();
            discovery(
                "waiting-network",
                "Waiting for all USB-connected CDJs to appear on ProDJ Link; retrying automatically.",
                None,
            );
            continue;
        }
        if unknown.len() == 1 && remaining.len() == 1 {
            let d = &unknown[0];
            let deck = &remaining[0];
            probes.clear();
            start(
                &live,
                json!({"automatic":true,"instance":d["instance"],"path":d["path"],"port":d["port"],"number":deck["number"],"ip":deck["ip"],"configurationIdentity":deck["configurationIdentity"]}),
            );
            continue;
        }
        if unknown.len() != 2
            || remaining.len() != 2
            || !remaining.iter().any(|d| loaded_track(d).is_some())
        {
            probes.clear();
            discovery(
                "waiting-track",
                "USB identification needs loaded tracks to compare with ProDJ Link; retrying automatically.",
                None,
            );
            continue;
        }
        let mut last_error = None;
        for device in &unknown {
            let port = device["port"].as_str().unwrap().to_owned();
            if retries
                .get(&port)
                .is_some_and(|(at, _)| Instant::now() < *at)
            {
                continue;
            }
            let result = (|| -> Result<(), String> {
                if !probes.contains_key(&port) {
                    probes.insert(port.clone(), Probe::open(device.clone())?);
                }
                probes.get_mut(&port).unwrap().observe(&remaining)
            })();
            match result {
                Ok(()) => {
                    retries.remove(&port);
                }
                Err(error) => {
                    probes.remove(&port);
                    let failures = retries.get(&port).map_or(1, |(_, n)| n.saturating_add(1));
                    let delay = retry_delay(failures);
                    retries.insert(port, (Instant::now() + delay, failures));
                    diagnostics::event(
                        json!({"event":"usb-identification-error","result":"transport-error","device":device,"error":error,"failures":failures,"retryMs":delay.as_millis()}),
                    );
                    last_error = Some(error);
                }
            }
        }
        if let Some(error) = last_error {
            discovery(
                "retrying",
                "USB identification encountered an error and is retrying automatically. ProDJ Link remains active.",
                Some(&error),
            );
        } else if retries.is_empty() {
            discovery(
                "identifying",
                "Comparing USB and ProDJ Link readings. Identical stopped tracks may need a different tempo or position before the cables can be distinguished.",
                None,
            );
        }
        // Require independent evidence on BOTH cables; never infer the second
        // solely from one cable's apparent position.
        let matched: Vec<_> = probes
            .values()
            .filter_map(|p| p.latest.as_ref().map(|d| (p.device.clone(), d.clone())))
            .collect();
        if matched.len() == 2
            && matched[0].1["configurationIdentity"] != matched[1].1["configurationIdentity"]
        {
            for (device, deck) in &matched {
                diagnostics::event(
                    json!({"event":"usb-identification-match","device":device,"deck":deck_identity(deck),"signature":probes.get(device["port"].as_str().unwrap()).map(|p| &p.signature)}),
                );
            }
            probes.clear();
            for (device, deck) in matched {
                start(
                    &live,
                    json!({"automatic":true,"instance":device["instance"],"path":device["path"],"port":device["port"],"number":deck["number"],"ip":deck["ip"],"configurationIdentity":deck["configurationIdentity"]}),
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn deck(n: u8, pos: f64, bpm: f64, id: usize) -> Value {
        json!({"number":n,"configurationIdentity":format!("mac:{n}"),"trackKey":format!("track{n}"),"trackId":n,"sourcePlayer":4,"sourceSlot":"usb","connection":"connected","playState":"playing","statusAgeMs":10,"positionAgeMs":10,"positionQuality":"fine","position":pos,"originalBpm":bpm,"observationId":format!("obs:{n}:{id}")})
    }
    #[test]
    fn direct_identity_candidate_requires_unique_fresh_unicast_match() {
        // Words represent the synthetic address used by the isolated emulator.
        let words = [0x5634_1202, 0x0000_9a78];
        let mut one = deck(1, 0.0, 120.0, 1);
        one["configurationIdentity"] = json!("mac:02:12:34:56:78:9a");
        one["trackKey"] = Value::Null;
        one["playState"] = json!("no track");
        let mut two = deck(2, 0.0, 120.0, 1);
        two["configurationIdentity"] = json!("mac:02:12:34:56:78:9b");
        assert_eq!(
            direct_identity_candidate(&words, &[two.clone(), one.clone()], Duration::ZERO).unwrap()
                ["number"],
            1
        );
        assert!(direct_identity_candidate(&words[..1], &[one.clone()], Duration::ZERO).is_none());
        assert!(direct_identity_candidate(&[0, 0], &[one.clone()], Duration::ZERO).is_none());
        assert!(
            direct_identity_candidate(&[0x5634_1203, 0x9a78], &[one.clone()], Duration::ZERO)
                .is_none()
        );
        assert!(direct_identity_candidate(&words, &[two], Duration::ZERO).is_none());
        assert!(
            direct_identity_candidate(&words, &[one.clone(), one.clone()], Duration::ZERO)
                .is_none()
        );
        assert!(direct_identity_candidate(&words, &[one], Duration::from_millis(500)).is_none());
    }
    #[test]
    fn moving_unique_signatures_require_repeated_independent_network_observations() {
        let start = Instant::now();
        let mut a = Evidence::default();
        let mut b = Evidence::default();
        for i in 0..=25 {
            let p = 10.0 + i as f64 * 0.1;
            let q = 50.0 + i as f64 * 0.1;
            let decks = [deck(1, p, 126.0, i), deck(2, q, 128.0, i)];
            let ma = a.observe(
                p,
                126.0,
                None,
                &decks,
                start + Duration::from_millis(i as u64 * 100),
            );
            let mb = b.observe(
                q,
                128.0,
                None,
                &decks,
                start + Duration::from_millis(i as u64 * 100),
            );
            if i < 20 {
                assert!(ma.is_none() && mb.is_none());
            } else {
                assert_eq!(ma.unwrap()["number"], 1);
                assert_eq!(mb.unwrap()["number"], 2);
            }
        }
    }
    #[test]
    fn ambiguous_stationary_stale_and_replayed_network_never_identify() {
        for mode in 0..5 {
            let mut e = Evidence::default();
            let now = Instant::now();
            for i in 0..40 {
                let p = if mode == 1 {
                    10.0
                } else {
                    10.0 + i as f64 * 0.1
                };
                let mut decks = [
                    deck(1, p, 126.0, if mode == 3 { 0 } else { i }),
                    deck(2, if mode == 0 { p } else { 60.0 }, 126.0, i),
                ];
                if mode == 2 {
                    decks[0]["statusAgeMs"] = json!(1000);
                }
                if mode == 4 {
                    decks[0]["positionAgeMs"] = json!(1000);
                }
                assert!(
                    e.observe(
                        p,
                        126.0,
                        None,
                        &decks,
                        now + Duration::from_millis(i as u64 * 100)
                    )
                    .is_none()
                );
            }
        }
    }
    #[test]
    fn track_transition_or_tempo_mismatch_resets_identity_evidence() {
        let mut e = Evidence::default();
        let now = Instant::now();
        for i in 0..40 {
            let p = 10.0 + i as f64 * 0.1;
            let mut d = deck(1, p, 126.0, i);
            d["trackKey"] = json!(format!("track{}", i / 15));
            assert!(
                e.observe(
                    p,
                    126.0,
                    None,
                    &[d],
                    now + Duration::from_millis(i as u64 * 100)
                )
                .is_none()
            );
        }
        assert!(
            e.observe(10.0, 130.0, None, &[deck(1, 10.0, 126.0, 1)], now)
                .is_none()
        );
        assert_eq!(
            original_bpm("Tr=1,Bpm=125.5,MasBpm=125521200,OrgBpm=12600,Tim=00:07s35.5\r\n"),
            Some(126.0)
        );
    }
    #[test]
    fn distinct_original_tempos_can_identify_stationary_loaded_decks() {
        let start = Instant::now();
        let mut a = Evidence::default();
        let mut b = Evidence::default();
        for i in 0..=25 {
            let decks = [deck(1, 0.0, 126.0, i), deck(2, 0.0, 128.0, i)];
            let one = a.observe(
                0.0,
                126.0,
                None,
                &decks,
                start + Duration::from_millis(i as u64 * 100),
            );
            let two = b.observe(
                0.0,
                128.0,
                None,
                &decks,
                start + Duration::from_millis(i as u64 * 100),
            );
            if i >= 20 {
                assert_eq!(one.unwrap()["number"], 1);
                assert_eq!(two.unwrap()["number"], 2);
            }
        }
    }
    #[test]
    fn stopped_same_original_bpm_can_reidentify_from_distinct_playback_tempos() {
        let start = Instant::now();
        let mut a = Evidence::default();
        let mut b = Evidence::default();
        for i in 0..=25 {
            let mut decks = [deck(1, 0.483, 126.0, i), deck(2, 0.0, 126.0, i)];
            decks[0]["positionQuality"] = json!("coarse");
            decks[0]["bpm"] = json!(127.2348);
            decks[1]["bpm"] = json!(126.4787);
            let at = start + Duration::from_millis(i as u64 * 100);
            let one = a.observe(0.9533, 126.0, Some(127.2), &decks, at);
            let two = b.observe(0.0, 126.0, Some(126.5), &decks, at);
            if i >= 20 {
                assert_eq!(one.unwrap()["number"], 1);
                assert_eq!(two.unwrap()["number"], 2);
            }
        }
        assert_eq!(
            current_bpm("Tr=1,Bpm=127.2,MasBpm=127234800,OrgBpm=12600,Tim=00:00s71.5\r\n"),
            Some(127.2)
        );
    }
    #[test]
    fn identical_stopped_signatures_and_mismatched_tempo_never_bind() {
        let start = Instant::now();
        for tempo in [126.0, 130.0] {
            let mut evidence = Evidence::default();
            for i in 0..40 {
                let mut decks = [deck(1, 0.0, 126.0, i), deck(2, 0.0, 126.0, i)];
                for d in &mut decks {
                    d["bpm"] = json!(126.0);
                }
                assert!(
                    evidence
                        .observe(
                            0.0,
                            126.0,
                            Some(tempo),
                            &decks,
                            start + Duration::from_millis(i as u64 * 100)
                        )
                        .is_none()
                );
            }
        }
    }
    #[test]
    fn saved_ports_do_not_prove_identity_after_cable_swap_or_host_reboot() {
        let d = json!({"instance":"usb.0006"});
        let m = json!({"device":{"instance":"usb.0006","bootId":"boot-a"}});
        assert!(verified_mapping(&m, &d, "boot-a"));
        assert!(!verified_mapping(&m, &d, "boot-b"));
        assert!(!verified_mapping(
            &m,
            &json!({"instance":"usb.0007"}),
            "boot-a"
        ));
        assert!(!verified_mapping(&m, &d, ""));
        assert!(!verified_mapping(&json!({}), &d, "boot-a"));
    }
}
