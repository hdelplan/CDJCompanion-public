//! Read-only, exact-firmware USB RAM tracking. Never accepts caller addresses.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum LoopReader {
    Endpoints,
    #[default]
    CachedSpan,
}
impl LoopReader {
    pub fn name(self) -> &'static str {
        match self {
            Self::Endpoints => "mode1",
            Self::CachedSpan => "mode2",
        }
    }
    pub fn method(self) -> &'static str {
        match self {
            Self::Endpoints => "start-end-records-v1",
            Self::CachedSpan => "start-cached-span-v1",
        }
    }
}

/// Per cable session, independent of track/probe resets. Only actual RAM
/// transport/malformed replies count, never inactive loops or track changes.
pub(super) struct ReaderHealth {
    pub reader: LoopReader,
    failures: std::collections::VecDeque<Instant>,
    last_switch: Instant,
    pub switches: u64,
}
impl ReaderHealth {
    pub fn new(deck: u64, now: Instant) -> Self {
        Self {
            reader: if deck == 1 {
                LoopReader::Endpoints
            } else {
                LoopReader::CachedSpan
            },
            failures: Default::default(),
            last_switch: now,
            switches: 0,
        }
    }
    pub fn failed(&mut self, now: Instant) -> bool {
        while self
            .failures
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) > Duration::from_secs(10))
        {
            self.failures.pop_front();
        }
        // Retain only the five observations needed by the decision.
        if self.failures.len() == 5 {
            self.failures.pop_front();
        }
        self.failures.push_back(now);
        if self.failures.len() < 5
            || now.saturating_duration_since(self.last_switch) < Duration::from_secs(30)
        {
            return false;
        }
        self.reader = match self.reader {
            LoopReader::Endpoints => LoopReader::CachedSpan,
            LoopReader::CachedSpan => LoopReader::Endpoints,
        };
        self.last_switch = now;
        self.switches += 1;
        self.failures.clear();
        true
    }
}

pub(super) fn report() -> Value {
    json!({"enabled":true,"position":"apply","loops":"apply","supportedFirmwares":["1.30","1.44"],"ramMapVersion":"nxs-130-144-v1"})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Read {
    pub address: u32,
    pub words: usize,
}
impl Read {
    pub fn command(self) -> String {
        format!("{:x},{:x}LR\r", self.address, self.words - 1)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RamMap {
    position: u32,
    context: u32,
    coordinate: u32,
    alternate: u32,
    start: u32,
    end: u32,
    alternate_end: u32,
    span: u32,
    alternate_span: u32,
}
// Verified separately against each stock image's pointer loads, producer
// stores and span writers. Never infer one version's map from another.
const MAP_130: RamMap = RamMap {
    position: 0x0491b268,
    context: 0x04e2d1a8,
    coordinate: 0x04e2d334,
    alternate: 0x04e2d35c,
    start: 0x0491b3b0,
    end: 0x0491b550,
    alternate_end: 0x0491b718,
    span: 0x0491b6b8,
    alternate_span: 0x0491b7f4,
};
const MAP_144: RamMap = RamMap {
    position: 0x0491b280,
    context: 0x04e34ef8,
    coordinate: 0x04e35084,
    alternate: 0x04e350ac,
    start: 0x0491b3c8,
    end: 0x0491b568,
    alternate_end: 0x0491b730,
    span: 0x0491b6d0,
    alternate_span: 0x0491b80c,
};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Firmware {
    #[default]
    V130,
    V144,
}
impl Firmware {
    fn parse(bytes: &[u8]) -> Option<Self> {
        match bytes {
            b"1.30\r\n" => Some(Self::V130),
            b"1.44\r\n" => Some(Self::V144),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::V130 => "1.30",
            Self::V144 => "1.44",
        }
    }
    fn map(self) -> RamMap {
        match self {
            Self::V130 => MAP_130,
            Self::V144 => MAP_144,
        }
    }
    fn position(self) -> Read {
        Read {
            address: self.map().position,
            words: 1,
        }
    }
    fn context(self) -> Read {
        Read {
            address: self.map().context,
            words: 1,
        }
    }
    fn coordinate(self) -> Read {
        Read {
            address: self.map().coordinate,
            words: 1,
        }
    }
    fn alternate(self) -> Read {
        Read {
            address: self.map().alternate,
            words: 1,
        }
    }
    fn start_word(self, slot: u32, coordinate: u32, fraction: bool) -> Read {
        assert!(slot < 4);
        Read {
            address: self.map().start
                + slot * 0x68
                + if coordinate == 0 { 4 } else { 0 }
                + if fraction { 8 } else { 0 },
            words: 1,
        }
    }
    fn cached_span(self, slot: u32, alternate: bool) -> Read {
        assert!(slot < 4);
        Read {
            address: (if alternate {
                self.map().alternate_span
            } else {
                self.map().span
            }) + slot * 12,
            words: 1,
        }
    }
    fn endpoint(self, slot: u32, end: bool, alternate: bool) -> Read {
        assert!(slot < 4);
        Read {
            address: if !end {
                self.map().start + slot * 0x68
            } else if alternate {
                self.map().alternate_end + slot * 0x40
            } else {
                self.map().end + slot * 0x68
            },
            words: 4,
        }
    }
}
/// One LR value per shell output item, plus a separate CRLF item. No suffix salvage.
pub(super) fn parse_words(bytes: &[u8], count: usize) -> Option<Vec<u32>> {
    let body = bytes.strip_suffix(b"\r\n")?;
    if body.len() != count.checked_mul(9)? {
        return None;
    }
    body.as_chunks::<9>()
        .0
        .iter()
        .map(|v| {
            if v[8] != b' ' || !v[..8].iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            u32::from_str_radix(std::str::from_utf8(&v[..8]).ok()?, 16).ok()
        })
        .collect()
}
fn start_seconds(coarse: u32, fraction: u32) -> Option<f64> {
    (coarse < 150 * 60 * 60 * 16 && fraction < 294)
        .then_some((f64::from(coarse) * 294.0 + f64::from(fraction)) / 44100.0)
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Selectors {
    slot: u32,
    coordinate: u32,
    alternate: u32,
}
#[derive(Clone, Debug)]
pub(super) struct LoopSample {
    pub start: f64,
    pub end: f64,
    pub at: Instant,
    pub epoch: u64,
}
impl LoopSample {
    pub fn overlay(&self, deck: &Value, epoch: u64, now: Instant) -> Option<Value> {
        if epoch != self.epoch
            || now.saturating_duration_since(self.at) > Duration::from_millis(500)
            || deck["playState"] != "looping"
            || deck["reverse"] != false
            || deck["manualMotion"] != false
        {
            return None;
        }
        let position = deck["position"].as_f64()?;
        if !(self.start - 0.02..=self.end + 0.02).contains(&position) {
            return None;
        }
        let bpm = deck["bpm"].as_f64()?;
        if !(20.0..=400.0).contains(&bpm) {
            return None;
        }
        Some(
            json!({"start":self.start,"end":self.end,"beats":(self.end-self.start)*bpm/60.0,"estimated":false,"source":"usb-ram-candidate"}),
        )
    }
}
#[derive(Default)]
struct LoopScan {
    firmware: Firmware,
    reader: LoopReader,
    step: usize,
    began: Option<Instant>,
    selectors: [u32; 3],
    after: [u32; 3],
    start: [u32; 2],
    span: u32,
    endpoints: [[u32; 4]; 2],
    previous: Option<(Selectors, f64, f64, Instant)>,
}
impl LoopScan {
    fn read(&self) -> Read {
        if self.reader == LoopReader::Endpoints {
            return match self.step {
                0 | 5 => self.firmware.context(),
                1 | 6 => self.firmware.coordinate(),
                2 | 7 => self.firmware.alternate(),
                3 | 4 => self.firmware.endpoint(
                    self.selectors[0],
                    self.step == 4,
                    self.selectors[2] != 0,
                ),
                _ => unreachable!(),
            };
        }
        match self.step {
            0 | 6 => self.firmware.context(),
            1 | 7 => self.firmware.coordinate(),
            2 | 8 => self.firmware.alternate(),
            3 | 4 => self
                .firmware
                .start_word(self.selectors[0], self.selectors[1], self.step == 4),
            5 => self
                .firmware
                .cached_span(self.selectors[0], self.selectors[2] != 0),
            _ => unreachable!(),
        }
    }
    fn push(
        &mut self,
        words: Vec<u32>,
        epoch: u64,
        now: Instant,
    ) -> Result<Option<LoopSample>, &'static str> {
        // Never salvage a prefix or mix a partial reply with a later request.
        if words.len() != self.read().words {
            *self = Self {
                reader: self.reader,
                firmware: self.firmware,
                ..Self::default()
            };
            return Err("invalid-loop-scalar");
        }
        if self.step == 0 {
            self.began = Some(now);
        }
        let endpoint_mode = self.reader == LoopReader::Endpoints;
        match self.step {
            0..=2 => {
                self.selectors[self.step] = words[0];
                if self.step == 0 && words[0] >= 4 {
                    *self = Self {
                        reader: self.reader,
                        firmware: self.firmware,
                        ..Self::default()
                    };
                    return Err("inactive-or-unknown-loop-context");
                }
            }
            3 | 4 if endpoint_mode => self.endpoints[self.step - 3].copy_from_slice(&words),
            5..=7 if endpoint_mode => self.after[self.step - 5] = words[0],
            3 | 4 => self.start[self.step - 3] = words[0],
            5 => self.span = words[0],
            6..=8 => self.after[self.step - 6] = words[0],
            _ => unreachable!(),
        }
        self.step += 1;
        if self.step < if endpoint_mode { 8 } else { 9 } {
            return Ok(None);
        }
        self.step = 0;
        let reject = if self.selectors != self.after {
            Some("loop-selectors-changed")
        } else if now.saturating_duration_since(self.began.unwrap()) > Duration::from_millis(400) {
            Some("loop-scan-too-slow")
        } else {
            None
        };
        if let Some(reason) = reject {
            self.previous = None;
            return Err(reason);
        }
        let selectors = Selectors {
            slot: self.selectors[0],
            coordinate: self.selectors[1],
            alternate: self.selectors[2],
        };
        let index = usize::from(self.selectors[1] == 0);
        let start_words = if endpoint_mode {
            [self.endpoints[0][index], self.endpoints[0][index + 2]]
        } else {
            self.start
        };
        let Some(start) = start_seconds(start_words[0], start_words[1]) else {
            self.previous = None;
            return Err("invalid-loop-coordinates");
        };
        // The firmware's lower length is in 44.1kHz units. In coarse-only
        // mode it may underestimate the end by one 150Hz tick (6.667ms).
        // Zero and overflow/sentinel lengths cannot describe a valid loop.
        let end = if endpoint_mode {
            let Some(end) = start_seconds(self.endpoints[1][index], self.endpoints[1][index + 2])
            else {
                self.previous = None;
                return Err("invalid-loop-coordinates");
            };
            end
        } else {
            start + f64::from(self.span) / 44100.0
        };
        let span = end - start;
        if !(0.005..=600.0).contains(&span) {
            self.previous = None;
            return Err("invalid-loop-span");
        }
        let stable = self.previous.is_some_and(|(s, a, b, t)| {
            s == selectors
                && a == start
                && b == end
                && now.saturating_duration_since(t) < Duration::from_millis(500)
        });
        self.previous = Some((selectors, start, end, now));
        Ok(stable.then_some(LoopSample {
            start,
            end,
            at: self.began.unwrap(),
            epoch,
        }))
    }
}

pub(super) struct Probe {
    pub epoch: u64,
    pub firmware: Option<bool>,
    map: Option<Firmware>,
    scan: LoopScan,
    pub reads: u64,
    pub rejected: u64,
    last_position_ok: Option<Instant>,
    looping: Option<bool>,
    pub seed: Option<(f64, Instant)>,
    previous_position: Option<(f64, Instant)>,
    pending_position: Option<(f64, Instant)>,
    retry_at: Option<Instant>,
    transport_failures: u32,
    last_command: Option<(Instant, Instant)>,
    loop_retry_at: Option<Instant>,
}
impl Probe {
    pub fn set_loop_reader(&mut self, reader: LoopReader) {
        if self.scan.reader != reader {
            self.scan = LoopScan {
                reader,
                firmware: self.scan.firmware,
                ..LoopScan::default()
            };
        }
    }
    fn reset_scan(&mut self) {
        self.scan = LoopScan {
            reader: self.scan.reader,
            firmware: self.scan.firmware,
            ..LoopScan::default()
        };
    }
    pub fn new(_generation: u64, epoch: u64) -> Self {
        Self {
            epoch,
            firmware: None,
            map: None,
            scan: LoopScan::default(),
            reads: 0,
            rejected: 0,
            last_position_ok: None,
            looping: None,
            seed: None,
            previous_position: None,
            pending_position: None,
            retry_at: None,
            transport_failures: 0,
            last_command: None,
            loop_retry_at: None,
        }
    }
    pub fn version(&mut self, bytes: &[u8]) -> bool {
        let map = Firmware::parse(bytes);
        if self.map != map {
            self.reset_scan();
            self.seed = None;
            self.previous_position = None;
            self.pending_position = None;
            self.last_position_ok = None;
        }
        self.map = map;
        if let Some(firmware) = map {
            self.scan.firmware = firmware;
        }
        self.firmware = Some(map.is_some());
        map.is_some()
    }
    pub fn firmware_name(&self) -> Option<&'static str> {
        self.map.map(Firmware::name)
    }
    /// Space commands across the configured position cycle instead of issuing
    /// the loop request immediately after the position response.
    pub fn command_delay(&self, now: Instant, position_period: Duration) -> Duration {
        self.last_command
            .map_or(Duration::ZERO, |(sent, received)| {
                (sent + position_period / 2)
                    .max(received + Duration::from_millis(2))
                    .saturating_duration_since(now)
            })
    }
    pub fn command_finished(&mut self, sent: Instant, received: Instant) {
        self.last_command = Some((sent, received));
    }
    pub fn loop_ready(&self, now: Instant) -> bool {
        self.loop_retry_at.is_none_or(|at| now >= at)
    }
    pub fn loop_failed(&mut self, now: Instant) {
        self.loop_retry_at = Some(now + Duration::from_millis(500));
        // The owner drains the stream before returning. Once clear, position
        // need not also wait for a failed loop request's global retry delay.
        self.retry_at = None;
    }
    pub fn ready(&self, now: Instant) -> bool {
        self.retry_at.is_none_or(|at| now >= at)
    }
    pub fn transport_failed(&mut self, now: Instant) -> Duration {
        self.transport_failures = self.transport_failures.saturating_add(1);
        let delay = Duration::from_millis(
            (100u64 << self.transport_failures.saturating_sub(1).min(4)).min(1000),
        );
        self.retry_at = Some(now + delay);
        self.reset_scan();
        self.pending_position = None;
        delay
    }
    pub fn transport_ok(&mut self) {
        self.retry_at = None;
        self.transport_failures = 0;
    }
    pub fn primary_read(&self, position: bool) -> Option<Read> {
        let map = self.map?;
        Some(if position {
            map.position()
        } else {
            self.scan.read()
        })
    }
    /// A missing or stale network motion observation breaks a pending pair.
    pub fn motion_unavailable(&mut self) {
        self.pending_position = None;
    }

    /// Seed once from BP; thereafter validate RAM against RAM and measured motion.
    /// Discontinuities require a second consistent RAM sample, rather than BP recovery.
    pub fn primary_position(
        &mut self,
        ms: u32,
        at: Instant,
        rtt: Duration,
        before: &Value,
        after: &Value,
    ) -> Result<f64, &'static str> {
        if before != after {
            self.pending_position = None;
            return Err("motion-changed");
        }
        if rtt > Duration::from_millis(40) || ms > 16 * 3600 * 1000 {
            self.pending_position = None;
            return Err("invalid-or-slow-ram-position");
        }
        let seconds = f64::from(ms) / 1000.0;
        let playing = match after["playing"].as_bool() {
            Some(playing) => playing,
            None => {
                self.pending_position = None;
                return Err("unknown-motion");
            }
        };
        let mut rate = if playing {
            let Some(pitch) = after["pitch"].as_f64() else {
                self.pending_position = None;
                return Err("unknown-pitch");
            };
            1.0 + pitch / 100.0
        } else {
            0.0
        };
        if after["reverse"] == true {
            rate = -rate;
        }
        if !rate.is_finite() || rate.abs() > 2.0 {
            self.pending_position = None;
            return Err("invalid-rate");
        }
        let manual = after["manualMotion"] == true;
        let consistent = |position: f64, t: Instant| {
            let dt = at.saturating_duration_since(t).as_secs_f64();
            let expected = position + dt * rate;
            let residual = (seconds - expected).abs();
            let wrapped = self.scan.previous.is_some_and(|(_, start, end, _)| {
                after["playState"] == "looping"
                    && end > start
                    && (start - 0.02..=end + 0.02).contains(&seconds)
                    && (seconds - (start + (expected - start).rem_euclid(end - start))).abs()
                        < 0.035
            });
            dt <= 1.5 && (residual <= 0.025 || wrapped)
        };
        let continuous = self
            .previous_position
            .is_some_and(|(p, t)| consistent(p, t));
        if !continuous {
            if self.previous_position.is_none() {
                let Some((bp, bp_at)) = self.seed else {
                    return Err("bp-initial-anchor-required");
                };
                if at.saturating_duration_since(bp_at) > Duration::from_millis(200)
                    || !consistent(bp, bp_at)
                {
                    self.seed = None;
                    self.pending_position = None;
                    return Err("bp-initial-anchor-disagrees");
                }
            }
            let confirmed = self.pending_position.is_some_and(|(p, t)| {
                at.saturating_duration_since(t) <= Duration::from_millis(100)
                    && (consistent(p, t) || (manual && (seconds - p).abs() <= 0.5))
            });
            self.pending_position = Some((seconds, at));
            if !confirmed {
                return Err("ram-discontinuity-confirming");
            }
        }
        self.previous_position = Some((seconds, at));
        self.pending_position = None;
        self.last_position_ok = Some(at);
        Ok(seconds)
    }
    pub fn position_read(read: Read) -> bool {
        [Firmware::V130.position(), Firmware::V144.position()].contains(&read)
    }
    pub fn loop_state(&mut self, active: bool) -> bool {
        let changed = self.looping != Some(active);
        if changed {
            self.reset_scan();
        }
        self.looping = Some(active);
        changed
    }
    pub fn calibrated(&self, now: Instant) -> bool {
        self.last_position_ok
            .is_some_and(|at| now.saturating_duration_since(at) <= Duration::from_millis(200))
    }
    pub fn accept_loop(
        &mut self,
        words: Vec<u32>,
        now: Instant,
    ) -> Result<Option<LoopSample>, &'static str> {
        self.scan.push(words, self.epoch, now)
    }
}
pub(super) fn motion(deck: &Value) -> Value {
    json!({"trackKey":deck["trackKey"],"playState":deck["playState"],"playing":deck["playing"],"reverse":deck["reverse"],"manualMotion":deck["manualMotion"],"pitch":deck["pitch"]})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_supported_firmware_replies_can_enable_ram_requests() {
        let mut p = Probe::new(1, 1);
        assert!(p.primary_read(true).is_none());
        assert!(p.primary_read(false).is_none());
        for bad in [
            b"1.43\r\n".as_slice(),
            b"1.45\r\n",
            b"1.44",
            b"1.44\n",
            b"1.44\r\nlate",
            b"1.44 \r\n",
        ] {
            // An unsupported reply must also invalidate a previously valid map.
            assert!(p.version(b"1.30\r\n"));
            assert!(!p.version(bad));
            assert_eq!(p.firmware, Some(false));
            assert!(p.firmware_name().is_none());
            assert!(p.primary_read(true).is_none());
            assert!(p.primary_read(false).is_none());
        }
        assert!(p.version(b"1.44\r\n"));
        assert_eq!(p.firmware_name(), Some("1.44"));
        assert_eq!(p.primary_read(true).unwrap().command(), "491b280,0LR\r");
    }
    #[test]
    fn mixed_firmware_decks_keep_independent_maps_for_both_loop_modes_and_retries() {
        let now = Instant::now();
        let mut one = Probe::new(1, 1);
        let mut two = Probe::new(1, 1);
        assert!(one.version(b"1.30\r\n"));
        assert!(two.version(b"1.44\r\n"));
        for reader in [LoopReader::Endpoints, LoopReader::CachedSpan] {
            for (p, position, context, coord, alt, start, end, span) in [
                (
                    &mut one, 0x0491b268, 0x04e2d1a8, 0x04e2d334, 0x04e2d35c, 0x0491b3b0,
                    0x0491b718, 0x0491b7f4,
                ),
                (
                    &mut two, 0x0491b280, 0x04e34ef8, 0x04e35084, 0x04e350ac, 0x0491b3c8,
                    0x0491b730, 0x0491b80c,
                ),
            ] {
                p.set_loop_reader(reader);
                p.transport_failed(now);
                p.transport_ok();
                p.loop_state(true);
                assert_eq!(
                    p.primary_read(true).unwrap(),
                    Read {
                        address: position,
                        words: 1
                    }
                );
                // Slot2, coordinate0 (second coarse/fraction), alternate end.
                let words = if reader == LoopReader::Endpoints {
                    vec![
                        vec![2],
                        vec![0],
                        vec![1],
                        vec![u32::MAX, 1500, u32::MAX, 147],
                        vec![u32::MAX, 1800, u32::MAX, 147],
                        vec![2],
                        vec![0],
                        vec![1],
                    ]
                } else {
                    vec![
                        vec![2],
                        vec![0],
                        vec![1],
                        vec![1500],
                        vec![147],
                        vec![88200],
                        vec![2],
                        vec![0],
                        vec![1],
                    ]
                };
                let expected = if reader == LoopReader::Endpoints {
                    vec![
                        (context, 1),
                        (coord, 1),
                        (alt, 1),
                        (start + 2 * 0x68, 4),
                        (end + 2 * 0x40, 4),
                        (context, 1),
                        (coord, 1),
                        (alt, 1),
                    ]
                } else {
                    vec![
                        (context, 1),
                        (coord, 1),
                        (alt, 1),
                        (start + 2 * 0x68 + 4, 1),
                        (start + 2 * 0x68 + 12, 1),
                        (span + 24, 1),
                        (context, 1),
                        (coord, 1),
                        (alt, 1),
                    ]
                };
                for pass in 0..2 {
                    for (i, (values, (address, count))) in words.iter().zip(&expected).enumerate() {
                        assert_eq!(
                            p.primary_read(false).unwrap(),
                            Read {
                                address: *address,
                                words: *count
                            }
                        );
                        let sample = p
                            .accept_loop(
                                values.clone(),
                                now + Duration::from_millis((pass * words.len() + i) as u64 * 20),
                            )
                            .unwrap();
                        if pass == 1 && i == words.len() - 1 {
                            let sample = sample.unwrap();
                            assert!((sample.start - 10.003333333333334).abs() < 1e-9);
                            assert!((sample.end - sample.start - 2.0).abs() < 1e-9);
                        } else {
                            assert!(sample.is_none());
                        }
                    }
                }
            }
        }
        assert_eq!(one.firmware_name(), Some("1.30"));
        assert_eq!(two.firmware_name(), Some("1.44"));
    }
    #[test]
    fn new_firmware_map_invalidates_old_calibration_and_loop_samples() {
        let now = Instant::now();
        let mut p = Probe::new(1, 1);
        assert!(p.version(b"1.30\r\n"));
        p.seed = Some((10.0, now));
        p.previous_position = Some((10.0, now));
        p.pending_position = Some((10.0, now));
        p.last_position_ok = Some(now);
        scan(&mut p.scan, now, false).unwrap();
        assert!(p.scan.previous.is_some());
        assert!(p.version(b"1.44\r\n"));
        assert!(p.seed.is_none());
        assert!(p.previous_position.is_none());
        assert!(p.pending_position.is_none());
        assert!(!p.calibrated(now));
        assert!(p.scan.previous.is_none());
        assert_eq!(p.primary_read(false).unwrap().address, 0x04e34ef8);
        let fresh = Probe::new(1, 2);
        assert!(fresh.primary_read(true).is_none());
        assert_eq!(p.primary_read(true).unwrap().address, 0x0491b280);
    }
    #[test]
    fn delayed_or_disagreeing_initial_anchor_cannot_calibrate_ram_position() {
        let now = Instant::now();
        let motion = json!({"playing":true,"pitch":0.0,"reverse":false,"manualMotion":false,"playState":"playing"});
        for (elapsed_ms, actual_ms) in [(201, 10_201), (20, 12_000)] {
            let mut probe = Probe::new(1, 1);
            assert!(probe.version(b"1.44\r\n"));
            probe.seed = Some((10.0, now));
            let at = now + Duration::from_millis(elapsed_ms);
            assert_eq!(
                probe.primary_position(actual_ms, at, Duration::from_millis(4), &motion, &motion),
                Err("bp-initial-anchor-disagrees")
            );
            assert!(probe.seed.is_none());
            assert!(!probe.calibrated(at));
            assert!(probe.previous_position.is_none());
        }
    }
    #[test]
    fn firmware144_primary_position_has_the_same_millisecond_units_and_confirmation() {
        let now = Instant::now();
        let mut p = Probe::new(1, 1);
        assert!(p.version(b"1.44\r\n"));
        p.seed = Some((10.0, now));
        let motion = json!({"playing":true,"pitch":0.0,"reverse":false,"manualMotion":false,"playState":"playing"});
        assert!(
            p.primary_position(
                10010,
                now + Duration::from_millis(10),
                Duration::from_millis(4),
                &motion,
                &motion
            )
            .is_err()
        );
        assert_eq!(
            p.primary_position(
                10030,
                now + Duration::from_millis(30),
                Duration::from_millis(4),
                &motion,
                &motion
            ),
            Ok(10.03)
        );
        assert!(
            p.primary_position(
                60000,
                now + Duration::from_millis(50),
                Duration::from_millis(4),
                &motion,
                &motion
            )
            .is_err()
        );
        assert_eq!(
            p.primary_position(
                60020,
                now + Duration::from_millis(70),
                Duration::from_millis(4),
                &motion,
                &motion
            ),
            Ok(60.02)
        );
    }
    fn endpoint_scan(
        s: &mut LoopScan,
        now: Instant,
        selectors: [u32; 3],
        start: [u32; 4],
        end: [u32; 4],
        changed: bool,
    ) -> Result<Option<LoopSample>, &'static str> {
        let mut after = selectors;
        if changed {
            after[0] ^= 1;
        }
        let mut result = Ok(None);
        for (i, words) in [
            vec![selectors[0]],
            vec![selectors[1]],
            vec![selectors[2]],
            start.to_vec(),
            end.to_vec(),
            vec![after[0]],
            vec![after[1]],
            vec![after[2]],
        ]
        .into_iter()
        .enumerate()
        {
            let expected = match i {
                0 | 5 => s.firmware.context(),
                1 | 6 => s.firmware.coordinate(),
                2 | 7 => s.firmware.alternate(),
                _ => s.firmware.endpoint(selectors[0], i == 4, selectors[2] != 0),
            };
            assert_eq!(s.read(), expected);
            result = s.push(words, 7, now + Duration::from_millis(i as u64 * 20));
            if result.is_err() {
                break;
            }
        }
        result
    }
    #[test]
    fn mode1_reads_original_records_and_requires_coherent_confirmation_in_each_bank() {
        let now = Instant::now();
        for firmware in [Firmware::V130, Firmware::V144] {
            for slot in 0..4 {
                for coordinate in [0, 1] {
                    for alternate in [0, 1] {
                        let mut s = LoopScan {
                            reader: LoopReader::Endpoints,
                            firmware,
                            ..Default::default()
                        };
                        let selectors = [slot, coordinate, alternate];
                        // Make the unused coordinate invalid: only the selected
                        // coarse/fraction pair is authoritative.
                        let index = usize::from(coordinate == 0);
                        let mut start = [u32::MAX; 4];
                        let mut end = [u32::MAX; 4];
                        start[index] = 1500;
                        start[index + 2] = 147;
                        end[index] = 1800;
                        end[index + 2] = 147;
                        assert!(
                            endpoint_scan(&mut s, now, selectors, start, end, false)
                                .unwrap()
                                .is_none()
                        );
                        let sample = endpoint_scan(
                            &mut s,
                            now + Duration::from_millis(160),
                            selectors,
                            start,
                            end,
                            false,
                        )
                        .unwrap()
                        .unwrap();
                        assert_eq!(sample.epoch, 7);
                        assert!((sample.start - 10.003333333333334).abs() < 1e-9);
                        assert!((sample.end - sample.start - 2.0).abs() < 1e-9);
                        assert_eq!(
                            endpoint_scan(
                                &mut s,
                                now + Duration::from_millis(320),
                                selectors,
                                start,
                                end,
                                true
                            )
                            .unwrap_err(),
                            "loop-selectors-changed"
                        );
                        assert!(s.previous.is_none());
                    }
                }
            }
        }
        assert_eq!(
            Firmware::V130.endpoint(0, false, false).command(),
            "491b3b0,3LR\r"
        );
        assert_eq!(
            Firmware::V130.endpoint(3, true, false).command(),
            "491b688,3LR\r"
        );
        assert_eq!(
            Firmware::V130.endpoint(3, true, true).command(),
            "491b7d8,3LR\r"
        );
    }
    #[test]
    fn mode1_rejects_partial_endpoints_invalid_coordinates_and_bad_spans() {
        let now = Instant::now();
        let mut s = LoopScan {
            reader: LoopReader::Endpoints,
            ..Default::default()
        };
        for value in [0, 1, 0] {
            s.push(vec![value], 7, now).unwrap();
        }
        assert!(s.push(vec![1500, 1500], 7, now).is_err());
        assert_eq!(s.reader, LoopReader::Endpoints);
        assert_eq!(s.read(), Firmware::V130.context());
        for (start, end) in [
            ([1500, 0, 294, 0], [1800, 0, 0, 0]),
            ([1500, 0, 0, 0], [u32::MAX, 0, 0, 0]),
            ([1500, 0, 0, 0], [1499, 0, 0, 0]),
            ([1500, 0, 0, 0], [1500, 0, 0, 0]),
        ] {
            let mut s = LoopScan {
                reader: LoopReader::Endpoints,
                ..Default::default()
            };
            assert!(endpoint_scan(&mut s, now, [0, 1, 0], start, end, false).is_err());
            assert!(s.previous.is_none());
        }
    }
    #[test]
    fn adaptive_readers_have_independent_failure_windows_and_a_minimum_dwell() {
        let now = Instant::now();
        let mut one = ReaderHealth::new(1, now);
        let two = ReaderHealth::new(2, now);
        assert_eq!(one.reader, LoopReader::Endpoints);
        assert_eq!(two.reader, LoopReader::CachedSpan);
        // Bursts during the initial dwell cannot immediately change the mode.
        for i in 0..5 {
            assert!(!one.failed(now + Duration::from_secs(i)));
        }
        // Old failures do not accumulate across quiet windows.
        for i in 30..34 {
            assert!(!one.failed(now + Duration::from_secs(i)));
        }
        assert!(one.failed(now + Duration::from_secs(34)));
        assert_eq!(one.reader, LoopReader::CachedSpan);
        assert_eq!(one.switches, 1);
        assert_eq!(two.switches, 0);
        for i in 35..64 {
            assert!(!one.failed(now + Duration::from_secs(i)));
        }
        assert!(one.failed(now + Duration::from_secs(64)));
        assert_eq!(one.reader, LoopReader::Endpoints);
        assert_eq!(one.switches, 2);
        assert!(!one.failed(now + Duration::from_secs(100)));
    }
    #[test]
    fn switching_readers_discards_loop_fragments_but_preserves_position_calibration() {
        let now = Instant::now();
        let mut p = Probe::new(2, 7);
        assert!(p.version(b"1.30\r\n"));
        p.seed = Some((10.0, now));
        p.previous_position = Some((10.0, now));
        p.last_position_ok = Some(now);
        scan(&mut p.scan, now, false).unwrap();
        assert!(p.scan.previous.is_some());
        p.set_loop_reader(LoopReader::Endpoints);
        assert!(p.scan.previous.is_none());
        assert_eq!(p.scan.step, 0);
        assert_eq!(p.seed, Some((10.0, now)));
        assert_eq!(p.previous_position, Some((10.0, now)));
        assert!(p.calibrated(now));
        p.accept_loop(vec![2], now).unwrap();
        p.transport_failed(now);
        assert_eq!(p.scan.reader, LoopReader::Endpoints);
        p.loop_state(true);
        assert_eq!(p.scan.reader, LoopReader::Endpoints);
        p.set_loop_reader(LoopReader::CachedSpan);
        assert_eq!(p.scan.step, 0);
        assert_eq!(p.firmware, Some(true));
    }
    #[test]
    fn strict_read_protocol_and_map() {
        assert_eq!(Firmware::V130.position().command(), "491b268,0LR\r");
        assert_eq!(
            Firmware::V130.start_word(3, 1, false).command(),
            "491b4e8,0LR\r"
        );
        assert_eq!(
            Firmware::V130.start_word(3, 0, true).command(),
            "491b4f4,0LR\r"
        );
        assert_eq!(
            Firmware::V130.cached_span(3, false).command(),
            "491b6dc,0LR\r"
        );
        assert_eq!(
            Firmware::V130.cached_span(3, true).command(),
            "491b818,0LR\r"
        );
        assert_eq!(
            parse_words(b"00000001 ffffffff \r\n", 2),
            Some(vec![1, u32::MAX])
        );
        for bad in [
            b"00000001\r\n".as_slice(),
            b"00000001 \r\nlate",
            b"Tim=0001 \r\n",
            b"0000000x \r\n",
        ] {
            assert!(parse_words(bad, 1).is_none());
        }
    }
    fn scan(
        s: &mut LoopScan,
        now: Instant,
        changed: bool,
    ) -> Result<Option<LoopSample>, &'static str> {
        let mut out = Ok(None);
        for (i, w) in [
            vec![0],
            vec![1],
            vec![0],
            vec![1500],
            vec![0],
            vec![88200],
            vec![u32::from(changed)],
            vec![1],
            vec![0],
        ]
        .into_iter()
        .enumerate()
        {
            out = s.push(w, 3, now + Duration::from_millis(i as u64 * 20));
            if out.is_err() {
                break;
            }
        }
        out
    }
    #[test]
    fn loops_require_two_coherent_snapshots_and_expire() {
        let now = Instant::now();
        let mut s = LoopScan::default();
        assert!(scan(&mut s, now, false).unwrap().is_none());
        let sample = scan(&mut s, now + Duration::from_millis(180), false)
            .unwrap()
            .unwrap();
        assert_eq!((sample.start, sample.end), (10.0, 12.0));
        let d = json!({"playState":"looping","reverse":false,"manualMotion":false,"position":11.0,"bpm":120.0});
        assert!(
            sample
                .overlay(&d, 3, now + Duration::from_millis(320))
                .is_some()
        );
        assert!(
            sample
                .overlay(&d, 4, now + Duration::from_millis(320))
                .is_none()
        );
        assert!(
            sample
                .overlay(&d, 3, now + Duration::from_secs(2))
                .is_none()
        );
        assert_eq!(
            scan(&mut s, now + Duration::from_millis(360), true).unwrap_err(),
            "loop-selectors-changed"
        );
    }
    #[test]
    fn fractional_units_and_bad_coordinates() {
        assert_eq!(start_seconds(150, 147), Some(1.0 + 147.0 / 44100.0));
        assert_eq!(start_seconds(300, 0), Some(2.0));
        assert_eq!(start_seconds(150, 294), None);
        assert_eq!(start_seconds(u32::MAX, 0), None);
    }
    #[test]
    fn cached_span_scan_uses_only_scalars_and_selects_coordinate_and_alternate_bank() {
        let now = Instant::now();
        let mut scan = LoopScan::default();
        let expected = [
            Firmware::V130.context(),
            Firmware::V130.coordinate(),
            Firmware::V130.alternate(),
            Firmware::V130.start_word(2, 0, false),
            Firmware::V130.start_word(2, 0, true),
            Firmware::V130.cached_span(2, true),
            Firmware::V130.context(),
            Firmware::V130.coordinate(),
            Firmware::V130.alternate(),
        ];
        for (i, value) in [2, 0, 1, 1500, 147, 88200, 2, 0, 1].into_iter().enumerate() {
            assert_eq!(scan.read(), expected[i]);
            assert_eq!(scan.read().words, 1);
            assert!(
                scan.push(vec![value], 1, now + Duration::from_millis(i as u64 * 20))
                    .unwrap()
                    .is_none()
            );
        }
        assert_eq!(scan.read(), Firmware::V130.context());
        let (_, start, end, _) = scan.previous.unwrap();
        assert!((start - (10.0 + 147.0 / 44100.0)).abs() < 1e-9);
        assert!((end - start - 2.0).abs() < 1e-9);
    }
    #[test]
    fn cached_span_scan_rejects_invalid_lengths_and_partial_scalar_data() {
        let now = Instant::now();
        for span in [0, u32::MAX, 44100 * 601] {
            let mut scan = LoopScan::default();
            let mut result = Ok(None);
            for (i, value) in [0, 1, 0, 1500, 0, span, 0, 1, 0].into_iter().enumerate() {
                result = scan.push(vec![value], 1, now + Duration::from_millis(i as u64 * 20));
            }
            assert_eq!(result.unwrap_err(), "invalid-loop-span");
            assert!(scan.previous.is_none());
        }
        let mut scan = LoopScan::default();
        scan.push(vec![0], 1, now).unwrap();
        assert_eq!(
            scan.push(vec![], 1, now).unwrap_err(),
            "invalid-loop-scalar"
        );
        assert_eq!(scan.read(), Firmware::V130.context());
        assert_eq!(
            scan.push(vec![1, 2], 1, now).unwrap_err(),
            "invalid-loop-scalar"
        );
    }
    #[test]
    fn cached_span_resize_needs_a_new_matching_scan() {
        let now = Instant::now();
        let mut scan = LoopScan::default();
        super::tests::scan(&mut scan, now, false).unwrap();
        assert!(
            super::tests::scan(&mut scan, now + Duration::from_millis(180), false)
                .unwrap()
                .is_some()
        );
        let mut result = Ok(None);
        for (i, value) in [0, 1, 0, 1500, 0, 44100, 0, 1, 0].into_iter().enumerate() {
            result = scan.push(
                vec![value],
                3,
                now + Duration::from_millis(360 + i as u64 * 20),
            );
        }
        assert!(result.unwrap().is_none());
    }
    #[test]
    fn loop_transitions_invalidate_previous_boundary_snapshots() {
        let mut p = Probe::new(1, 8);
        assert!(p.version(b"1.30\r\n"));
        assert!(Probe::position_read(p.primary_read(true).unwrap()));
        assert!(p.loop_state(true));
        assert!(!p.loop_state(true));
        assert!(p.loop_state(false));
        assert!(p.scan.previous.is_none());
        assert!(!p.calibrated(Instant::now()));
    }
    #[test]
    fn retries_remain_bounded_and_never_disable_ram() {
        let now = Instant::now();
        let mut p = Probe::new(1, 1);
        for n in 0..20 {
            let t = now + Duration::from_secs(n * 2);
            let delay = p.transport_failed(t);
            assert!(delay <= Duration::from_secs(1));
            assert!(!p.ready(t));
            assert!(p.ready(t + delay));
        }
        p.transport_ok();
        assert!(p.ready(now));
    }
    #[test]
    fn primary_ram_continues_without_bp_and_confirms_seek_and_loop_return() {
        let now = Instant::now();
        let mut p = Probe::new(1, 1);
        p.seed = Some((10.0, now));
        let d = json!({"playing":true,"pitch":0.0,"reverse":false,"manualMotion":false,"playState":"playing","trackKey":"A"});
        assert!(
            p.primary_position(
                10010,
                now + Duration::from_millis(10),
                Duration::from_millis(4),
                &d,
                &d
            )
            .is_err()
        );
        assert_eq!(
            p.primary_position(
                10030,
                now + Duration::from_millis(30),
                Duration::from_millis(4),
                &d,
                &d
            ),
            Ok(10.03)
        );
        // The original BP anchor is ten seconds old: continued RAM needs no new BP.
        for n in 2..=500 {
            let ms = 10 + n * 20;
            assert!(
                p.primary_position(
                    10000 + ms,
                    now + Duration::from_millis(ms.into()),
                    Duration::from_millis(4),
                    &d,
                    &d
                )
                .is_ok()
            );
        }
        let seek = now + Duration::from_millis(10030);
        assert!(
            p.primary_position(60000, seek, Duration::from_millis(4), &d, &d)
                .is_err()
        );
        assert_eq!(
            p.primary_position(
                60020,
                seek + Duration::from_millis(20),
                Duration::from_millis(4),
                &d,
                &d
            ),
            Ok(60.02)
        );
        p.transport_failed(seek + Duration::from_millis(30));
        assert_eq!(
            p.primary_position(
                60320,
                seek + Duration::from_millis(320),
                Duration::from_millis(4),
                &d,
                &d
            ),
            Ok(60.32)
        );
        assert!(
            p.primary_position(
                0,
                seek + Duration::from_millis(340),
                Duration::from_millis(4),
                &d,
                &d
            )
            .is_err()
        );
    }
    #[test]
    fn configured_command_spacing_keeps_completion_guard_at_every_rate() {
        let now = Instant::now();
        let mut p = Probe::new(1, 1);
        p.command_finished(now, now + Duration::from_millis(6));
        for hz in [25, 50, 75, 100, 125, 150] {
            let period = Duration::from_nanos(1_000_000_000 / hz);
            let next = now
                + Duration::from_millis(6)
                + p.command_delay(now + Duration::from_millis(6), period);
            assert!(next >= now + period / 2);
            assert!(next >= now + Duration::from_millis(8));
        }
        assert_eq!(
            p.command_delay(
                now + Duration::from_millis(6),
                Duration::from_nanos(1_000_000_000 / 150)
            ),
            Duration::from_millis(2)
        );
    }
    #[test]
    fn command_pacing_avoids_bursts_without_a_catchup_queue() {
        let now = Instant::now();
        let mut p = Probe::new(1, 1);
        assert_eq!(
            p.command_delay(now, Duration::from_millis(20)),
            Duration::ZERO
        );
        p.command_finished(now, now + Duration::from_millis(4));
        assert_eq!(
            p.command_delay(now + Duration::from_millis(4), Duration::from_millis(20)),
            Duration::from_millis(6)
        );
        assert_eq!(
            p.command_delay(now + Duration::from_millis(10), Duration::from_millis(20)),
            Duration::ZERO
        );
        p.command_finished(now, now + Duration::from_millis(20));
        assert_eq!(
            p.command_delay(now + Duration::from_millis(20), Duration::from_millis(20)),
            Duration::from_millis(2)
        );
        assert_eq!(
            p.command_delay(now + Duration::from_secs(1), Duration::from_millis(20)),
            Duration::ZERO
        );
    }
    #[test]
    fn loop_retry_does_not_suspend_position_or_disable_modes() {
        let now = Instant::now();
        let mut p = Probe::new(1, 1);
        assert!(p.version(b"1.30\r\n"));
        p.transport_failed(now);
        p.loop_failed(now);
        assert!(p.ready(now));
        assert!(!p.loop_ready(now));
        assert!(p.loop_ready(now + Duration::from_millis(500)));
        assert!(Probe::position_read(p.primary_read(true).unwrap()));
    }
    #[test]
    fn tracks_alternating_whole_and_fractional_jumps_without_a_new_anchor() {
        let start = Instant::now();
        for playing in [false, true] {
            let mut p = Probe::new(1, 1);
            p.seed = Some((10.0, start));
            let d = json!({"playing":playing,"pitch":0.0,"reverse":false,
                "manualMotion":false,"playState":if playing {"playing"} else {"paused"},"trackKey":"A"});
            let motion = u32::from(playing) * 20;
            // Establish a validated source position using the original anchor.
            assert!(
                p.primary_position(10_000, start, Duration::from_millis(4), &d, &d)
                    .is_err()
            );
            assert_eq!(
                p.primary_position(
                    10_000 + motion,
                    start + Duration::from_millis(20),
                    Duration::from_millis(4),
                    &d,
                    &d
                ),
                Ok(10.0 + f64::from(motion) / 1000.0)
            );
            // Each pair is one position after a jump and its confirmation 20 ms
            // later. Alternate ±2 beats and ±1/8 beat at approximately 120 BPM.
            let mut position_ms = 10_000 + motion;
            let mut elapsed_ms = 20;
            for delta_ms in [2_000i32, -2_000, 63, -63] {
                position_ms = (position_ms as i32 + delta_ms + motion as i32) as u32;
                elapsed_ms += 20;
                assert_eq!(
                    p.primary_position(
                        position_ms,
                        start + Duration::from_millis(elapsed_ms),
                        Duration::from_millis(4),
                        &d,
                        &d
                    ),
                    Err("ram-discontinuity-confirming")
                );
                position_ms += motion;
                elapsed_ms += 20;
                assert_eq!(
                    p.primary_position(
                        position_ms,
                        start + Duration::from_millis(elapsed_ms),
                        Duration::from_millis(4),
                        &d,
                        &d
                    ),
                    Ok(f64::from(position_ms) / 1000.0)
                );
            }
        }
    }

    #[test]
    fn tracking_reacquires_after_unconfirmed_rapid_successive_jumps() {
        let start = Instant::now();
        for playing in [false, true] {
            let mut probe = Probe::new(1, 1);
            probe.seed = Some((10.0, start));
            let deck = json!({"playing":playing,"pitch":0.0,"reverse":false,
                "manualMotion":false,"playState":if playing {"playing"} else {"paused"}});
            let motion = u32::from(playing) * 20;
            assert!(
                probe
                    .primary_position(10_000, start, Duration::from_millis(4), &deck, &deck)
                    .is_err()
            );
            assert!(
                probe
                    .primary_position(
                        10_000 + motion,
                        start + Duration::from_millis(20),
                        Duration::from_millis(4),
                        &deck,
                        &deck
                    )
                    .is_ok()
            );
            let mut position = 10_000 + motion;
            // Each new jump arrives before the previous sample can be confirmed.
            for index in 1..=3 {
                position += 2_000 + motion;
                assert_eq!(
                    probe.primary_position(
                        position,
                        start + Duration::from_millis(20 + index * 20),
                        Duration::from_millis(4),
                        &deck,
                        &deck
                    ),
                    Err("ram-discontinuity-confirming")
                );
            }
            position += motion;
            assert_eq!(
                probe.primary_position(
                    position,
                    start + Duration::from_millis(100),
                    Duration::from_millis(4),
                    &deck,
                    &deck
                ),
                Ok(f64::from(position) / 1000.0)
            );
        }
    }

    #[test]
    fn missing_motion_breaks_pending_jump_confirmation() {
        let start = Instant::now();
        let deck = json!({"playing":true,"pitch":0.0,"reverse":false,"manualMotion":false,"playState":"playing"});
        let mut probe = Probe::new(1, 1);
        probe.seed = Some((10.0, start));
        assert!(
            probe
                .primary_position(10_000, start, Duration::from_millis(4), &deck, &deck)
                .is_err()
        );
        assert!(
            probe
                .primary_position(
                    10_020,
                    start + Duration::from_millis(20),
                    Duration::from_millis(4),
                    &deck,
                    &deck
                )
                .is_ok()
        );
        assert_eq!(
            probe.primary_position(
                12_040,
                start + Duration::from_millis(40),
                Duration::from_millis(4),
                &deck,
                &deck
            ),
            Err("ram-discontinuity-confirming")
        );
        probe.motion_unavailable();
        assert_eq!(
            probe.primary_position(
                12_080,
                start + Duration::from_millis(80),
                Duration::from_millis(4),
                &deck,
                &deck
            ),
            Err("ram-discontinuity-confirming")
        );
        assert_eq!(
            probe.primary_position(
                12_100,
                start + Duration::from_millis(100),
                Duration::from_millis(4),
                &deck,
                &deck
            ),
            Ok(12.1)
        );
    }

    #[test]
    fn invalid_sample_breaks_pending_jump_confirmation() {
        let start = Instant::now();
        let good = json!({"playing":true,"pitch":0.0,"reverse":false,"manualMotion":false,"playState":"playing"});
        for mode in 0..5 {
            let mut probe = Probe::new(1, 1);
            probe.seed = Some((10.0, start));
            assert!(
                probe
                    .primary_position(10_000, start, Duration::from_millis(4), &good, &good)
                    .is_err()
            );
            assert!(
                probe
                    .primary_position(
                        10_020,
                        start + Duration::from_millis(20),
                        Duration::from_millis(4),
                        &good,
                        &good
                    )
                    .is_ok()
            );
            assert_eq!(
                probe.primary_position(
                    12_040,
                    start + Duration::from_millis(40),
                    Duration::from_millis(4),
                    &good,
                    &good
                ),
                Err("ram-discontinuity-confirming")
            );
            let bad = match mode {
                2 => json!({"pitch":0.0}),
                3 => json!({"playing":true}),
                4 => json!({"playing":true,"pitch":300.0}),
                _ => good.clone(),
            };
            let bad_ms = if mode == 1 {
                16 * 3600 * 1000 + 1
            } else {
                20_000
            };
            let rtt = Duration::from_millis(if mode == 0 { 41 } else { 4 });
            assert!(
                probe
                    .primary_position(bad_ms, start + Duration::from_millis(60), rtt, &bad, &bad)
                    .is_err()
            );
            assert_eq!(
                probe.primary_position(
                    12_080,
                    start + Duration::from_millis(80),
                    Duration::from_millis(4),
                    &good,
                    &good
                ),
                Err("ram-discontinuity-confirming"),
                "mode {mode}"
            );
            assert_eq!(
                probe.primary_position(
                    12_100,
                    start + Duration::from_millis(100),
                    Duration::from_millis(4),
                    &good,
                    &good
                ),
                Ok(12.1)
            );
        }
    }

    #[test]
    fn stale_position_after_resynchronization_is_rejected_before_publication() {
        let now = Instant::now();
        let mut p = Probe::new(1, 1);
        p.seed = Some((10.0, now));
        let d = json!({"playing":true,"pitch":0.0,"reverse":false,"manualMotion":false,"playState":"playing","trackKey":"A"});
        let _ = p.primary_position(
            10010,
            now + Duration::from_millis(10),
            Duration::from_millis(4),
            &d,
            &d,
        );
        assert!(
            p.primary_position(
                10030,
                now + Duration::from_millis(30),
                Duration::from_millis(4),
                &d,
                &d
            )
            .is_ok()
        );
        p.transport_failed(now + Duration::from_millis(60));
        assert!(
            p.primary_position(
                10040,
                now + Duration::from_millis(170),
                Duration::from_millis(4),
                &d,
                &d
            )
            .is_err()
        );
        assert_eq!(
            p.primary_position(
                10190,
                now + Duration::from_millis(190),
                Duration::from_millis(4),
                &d,
                &d
            ),
            Ok(10.19)
        );
    }
}
