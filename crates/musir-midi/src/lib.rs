use std::collections::{BTreeMap, VecDeque};

use musir_core::rational::{gcd_u128, lcm_u128};
use musir_core::{EventNote, Instrument, MusicalSet, Rational};

type ActiveNotes = BTreeMap<(u8, u8), VecDeque<(i64, u8, u8)>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiError {
    pub message: String,
}

impl std::fmt::Display for MidiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MIDI error: {}", self.message)
    }
}

impl std::error::Error for MidiError {}

impl MidiError {
    fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_u8(&mut self) -> Result<u8, MidiError> {
        if self.pos >= self.data.len() {
            return Err(MidiError::new("unexpected EOF while reading u8"));
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Ok(b)
    }

    fn peek_u8(&self) -> Result<u8, MidiError> {
        if self.pos >= self.data.len() {
            return Err(MidiError::new("unexpected EOF while peeking u8"));
        }
        Ok(self.data[self.pos])
    }

    fn read_u16_be(&mut self) -> Result<u16, MidiError> {
        let b0 = self.read_u8()?;
        let b1 = self.read_u8()?;
        Ok(u16::from_be_bytes([b0, b1]))
    }

    fn read_u32_be(&mut self) -> Result<u32, MidiError> {
        let b0 = self.read_u8()?;
        let b1 = self.read_u8()?;
        let b2 = self.read_u8()?;
        let b3 = self.read_u8()?;
        Ok(u32::from_be_bytes([b0, b1, b2, b3]))
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], MidiError> {
        if self.pos.checked_add(len).is_none_or(|end| end > self.data.len()) {
            return Err(MidiError::new("unexpected EOF while reading slice"));
        }
        let slice = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(slice)
    }

    fn read_vlq(&mut self) -> Result<u32, MidiError> {
        let mut value: u32 = 0;
        for _ in 0..4 {
            let b = self.read_u8()?;
            value = (value << 7) | u32::from(b & 0x7F);
            if (b & 0x80) == 0 {
                return Ok(value);
            }
        }
        Err(MidiError::new("VLQ exceeds 4 bytes"))
    }
}

fn write_vlq(out: &mut Vec<u8>, mut value: u32) {
    let mut buf = [0u8; 5];
    let mut len = 0usize;
    buf[len] = (value & 0x7F) as u8;
    len += 1;
    value >>= 7;
    while value > 0 {
        buf[len] = ((value & 0x7F) as u8) | 0x80;
        len += 1;
        value >>= 7;
    }
    for i in (0..len).rev() {
        out.push(buf[i]);
    }
}

fn instrument_from_program(name: Option<&str>, program: u8) -> Instrument {
    let default_inst = match program {
        0 => Instrument::piano(),
        19 => Instrument::organ_rock(),
        20 => Instrument::organ_church(),
        25 => Instrument::guitar(),
        47 => Instrument::harp(),
        _ => Instrument::generic_midi(format!("Program_{program}"), program),
    };
    if let Some(custom) = name {
        let clean: String = custom
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ' ')
            .collect();
        let trimmed = clean.trim();
        if !trimmed.is_empty() {
            let mut inst = default_inst;
            inst.name = trimmed.to_string();
            return inst;
        }
    }
    default_inst
}

/// Decode Standard MIDI File bytes (SMF Type 0 or 1) into the universal MusIR `MusicalSet`.
/// Whole note = 1.0 rational unit (quarter note = 1/4).
pub fn decode_midi(bytes: &[u8]) -> Result<MusicalSet, MidiError> {
    let mut cur = Cursor::new(bytes);
    let magic = cur.read_bytes(4)?;
    if magic != b"MThd" {
        return Err(MidiError::new("missing MThd header chunk"));
    }
    let header_len = cur.read_u32_be()? as usize;
    if header_len < 6 {
        return Err(MidiError::new("MThd chunk shorter than 6 bytes"));
    }
    let _format = cur.read_u16_be()?;
    let ntrks = cur.read_u16_be()? as usize;
    let division = cur.read_u16_be()?;
    if header_len > 6 {
        cur.read_bytes(header_len - 6)?;
    }
    if (division & 0x8000) != 0 {
        return Err(MidiError::new("SMPTE timecode division is not supported yet"));
    }
    let tpq = i64::from(division);
    if tpq <= 0 {
        return Err(MidiError::new("invalid ticks-per-quarter-note (0)"));
    }
    let ticks_per_whole = 4 * tpq;

    let mut set = MusicalSet::new();
    set.instruments.clear();
    let mut tempo_found = false;

    for track_idx in 0..ntrks {
        if cur.remaining() < 8 {
            break;
        }
        let trk_magic = cur.read_bytes(4)?;
        if trk_magic != b"MTrk" {
            return Err(MidiError::new(format!(
                "expected MTrk chunk at track {track_idx}"
            )));
        }
        let trk_len = cur.read_u32_be()? as usize;
        let trk_bytes = cur.read_bytes(trk_len)?;
        let mut tcur = Cursor::new(trk_bytes);

        let mut abs_tick: i64 = 0;
        let mut running_status: u8 = 0;
        let mut track_name: Option<String> = None;
        let mut channel_programs = [0u8; 16];
        let mut active: ActiveNotes = BTreeMap::new();

        while tcur.remaining() > 0 {
            let delta = i64::from(tcur.read_vlq()?);
            abs_tick = abs_tick.saturating_add(delta);
            if tcur.remaining() == 0 {
                break;
            }

            let peek = tcur.peek_u8()?;
            let status = if (peek & 0x80) != 0 {
                let s = tcur.read_u8()?;
                if s < 0xF0 {
                    running_status = s;
                } else {
                    running_status = 0;
                }
                s
            } else {
                if running_status == 0 {
                    return Err(MidiError::new("data byte encountered without running status"));
                }
                running_status
            };

            match status {
                0xFF => {
                    let meta_type = tcur.read_u8()?;
                    let meta_len = tcur.read_vlq()? as usize;
                    let payload = tcur.read_bytes(meta_len)?;
                    match meta_type {
                        0x51 if payload.len() == 3 && !tempo_found => {
                            let us_per_qn = (i64::from(payload[0]) << 16)
                                | (i64::from(payload[1]) << 8)
                                | i64::from(payload[2]);
                            if us_per_qn > 0 {
                                if let Ok(bpm) = Rational::new(60_000_000, us_per_qn) {
                                    set.tempo_bpm = bpm;
                                    tempo_found = true;
                                }
                            }
                        }
                        0x03 => {
                            let name = String::from_utf8_lossy(payload).trim().to_string();
                            if !name.is_empty() {
                                track_name = Some(name);
                            }
                        }
                        0x2F => break,
                        _ => {}
                    }
                }
                0xF0 | 0xF7 => {
                    let sysex_len = tcur.read_vlq()? as usize;
                    tcur.read_bytes(sysex_len)?;
                }
                0x80..=0xEF => {
                    let event_type = status & 0xF0;
                    let ch = status & 0x0F;
                    match event_type {
                        0x80 => {
                            let key = tcur.read_u8()?;
                            let _vel = tcur.read_u8()?;
                            close_active_note(
                                &mut set,
                                &mut active,
                                ch,
                                key,
                                abs_tick,
                                ticks_per_whole,
                                track_name.as_deref(),
                            )?;
                        }
                        0x90 => {
                            let key = tcur.read_u8()?;
                            let vel = tcur.read_u8()?;
                            if vel == 0 {
                                close_active_note(
                                    &mut set,
                                    &mut active,
                                    ch,
                                    key,
                                    abs_tick,
                                    ticks_per_whole,
                                    track_name.as_deref(),
                                )?;
                            } else {
                                // Enforce Axiom 5 (non-interference): close any prior active note on same key
                                if active.get(&(ch, key)).is_some_and(|q| !q.is_empty()) {
                                    close_active_note(
                                        &mut set,
                                        &mut active,
                                        ch,
                                        key,
                                        abs_tick,
                                        ticks_per_whole,
                                        track_name.as_deref(),
                                    )?;
                                }
                                let prog = channel_programs[ch as usize];
                                active
                                    .entry((ch, key))
                                    .or_default()
                                    .push_back((abs_tick, vel, prog));
                            }
                        }
                        0xC0 => {
                            let prog = tcur.read_u8()?;
                            channel_programs[ch as usize] = prog;
                        }
                        0xD0 => {
                            let _pressure = tcur.read_u8()?;
                        }
                        0xA0 | 0xB0 | 0xE0 => {
                            let _d1 = tcur.read_u8()?;
                            let _d2 = tcur.read_u8()?;
                        }
                        _ => {}
                    }
                }
                _ => {
                    return Err(MidiError::new(format!(
                        "unsupported status byte 0x{status:02X}"
                    )));
                }
            }
        }
    }

    if set.instruments.is_empty() {
        set.register_instrument(Instrument::piano());
    }
    Ok(set)
}

fn close_active_note(
    set: &mut MusicalSet,
    active: &mut ActiveNotes,
    ch: u8,
    key: u8,
    end_tick: i64,
    ticks_per_whole: i64,
    track_name: Option<&str>,
) -> Result<(), MidiError> {
    if let Some(queue) = active.get_mut(&(ch, key)) {
        if let Some((start_tick, vel, prog)) = queue.pop_front() {
            if end_tick > start_tick {
                let inst = instrument_from_program(track_name, prog);
                let inst_name = inst.name.clone();
                set.instruments.entry(inst_name.clone()).or_insert(inst);
                let onset = Rational::new(start_tick, ticks_per_whole)
                    .map_err(MidiError::new)?;
                let dur = Rational::new(end_tick - start_tick, ticks_per_whole)
                    .map_err(MidiError::new)?;
                set.notes.push(EventNote::new(
                    i32::from(key),
                    inst_name,
                    onset,
                    dur,
                    vel,
                ));
            }
        }
    }
    Ok(())
}

/// Choose an exact ticks-per-quarter-note (PPQN) that represents all rational onsets & durations losslessly when possible.
fn choose_tpq(set: &MusicalSet) -> u16 {
    let mut den_lcm: u128 = 4;
    for n in &set.notes {
        if let Some(l1) = lcm_u128(den_lcm, n.onset.den() as u128) {
            if let Some(l2) = lcm_u128(l1, n.duration.den() as u128) {
                if l2 <= 32_767 * 4 {
                    den_lcm = l2;
                }
            }
        }
    }
    // We want 4 * tpq to be a multiple of den_lcm -> tpq multiple of den_lcm / gcd(den_lcm, 4)
    let g = gcd_u128(den_lcm, 4);
    let min_tpq = (den_lcm / g).max(1);
    let default_tpq: u128 = 480;
    if let Some(candidate) = lcm_u128(default_tpq, min_tpq) {
        if candidate <= 32_767 {
            return candidate as u16;
        }
    }
    if min_tpq <= 32_767 {
        min_tpq as u16
    } else {
        480
    }
}

fn rational_to_ticks(r: Rational, ticks_per_whole: i64) -> i64 {
    let num = i128::from(r.num()) * i128::from(ticks_per_whole);
    let den = i128::from(r.den());
    // Round to nearest integer tick (exact whenever ticks_per_whole is a multiple of den)
    ((num + den / 2) / den) as i64
}

/// Encode a `MusicalSet` into Standard MIDI File Type 1 bytes.
pub fn encode_midi(set: &MusicalSet) -> Result<Vec<u8>, MidiError> {
    let tpq = choose_tpq(set);
    let ticks_per_whole = 4 * i64::from(tpq);

    // Group notes by instrument
    let mut by_inst: BTreeMap<String, Vec<&EventNote>> = BTreeMap::new();
    for n in &set.notes {
        by_inst.entry(n.instrument.clone()).or_default().push(n);
    }

    let ntrks = (1 + by_inst.len()) as u16;
    let mut out = Vec::new();

    // Header chunk MThd
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes()); // SMF Type 1
    out.extend_from_slice(&ntrks.to_be_bytes());
    out.extend_from_slice(&tpq.to_be_bytes());

    // Track 0: Global Tempo
    let mut trk0 = Vec::new();
    let bpm_f = set.tempo_bpm.to_f64().max(1.0);
    let us_per_qn = (60_000_000.0 / bpm_f).round().clamp(1.0, 16_777_215.0) as u32;
    write_vlq(&mut trk0, 0);
    trk0.extend_from_slice(&[
        0xFF,
        0x51,
        0x03,
        ((us_per_qn >> 16) & 0xFF) as u8,
        ((us_per_qn >> 8) & 0xFF) as u8,
        (us_per_qn & 0xFF) as u8,
    ]);
    write_vlq(&mut trk0, 0);
    trk0.extend_from_slice(&[0xFF, 0x2F, 0x00]);
    write_track_chunk(&mut out, &trk0);

    // Instrument tracks
    let mut ch_idx: u8 = 0;
    for (inst_name, notes) in by_inst {
        if ch_idx == 9 {
            ch_idx = 10; // skip GM percussion channel 10 (0-indexed 9)
        }
        let ch = ch_idx % 16;
        ch_idx = ch_idx.wrapping_add(1);

        let prog = set
            .instruments
            .get(&inst_name)
            .map_or(0u8, |i| i.midi_program);

        let mut trk = Vec::new();

        // Track Name Meta Event
        let name_bytes = inst_name.as_bytes();
        write_vlq(&mut trk, 0);
        trk.push(0xFF);
        trk.push(0x03);
        write_vlq(&mut trk, name_bytes.len() as u32);
        trk.extend_from_slice(name_bytes);

        // Program Change
        write_vlq(&mut trk, 0);
        trk.push(0xC0 | ch);
        trk.push(prog & 0x7F);

        // Collect (tick, is_note_on, pitch, velocity) -> Note Off (false) sorts before Note On (true) at equal tick
        let mut events: Vec<(i64, bool, u8, u8)> = Vec::with_capacity(notes.len() * 2);
        for n in notes {
            let pitch = u8::try_from(n.pitch.clamp(0, 127)).unwrap_or(60);
            let vel = n.velocity.clamp(1, 127);
            let t_on = rational_to_ticks(n.onset, ticks_per_whole).max(0);
            let t_off = rational_to_ticks(n.end_time(), ticks_per_whole).max(t_on + 1);
            events.push((t_on, true, pitch, vel));
            events.push((t_off, false, pitch, 0));
        }
        events.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        let mut last_tick: i64 = 0;
        for (tick, is_on, pitch, vel) in events {
            let delta = (tick - last_tick).max(0) as u32;
            last_tick = tick;
            write_vlq(&mut trk, delta);
            if is_on {
                trk.push(0x90 | ch);
                trk.push(pitch);
                trk.push(vel);
            } else {
                trk.push(0x80 | ch);
                trk.push(pitch);
                trk.push(0);
            }
        }

        // End of Track
        write_vlq(&mut trk, 0);
        trk.extend_from_slice(&[0xFF, 0x2F, 0x00]);
        write_track_chunk(&mut out, &trk);
    }

    Ok(out)
}

fn write_track_chunk(out: &mut Vec<u8>, track_data: &[u8]) {
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(track_data.len() as u32).to_be_bytes());
    out.extend_from_slice(track_data);
}

#[cfg(test)]
mod tests {
    use super::*;
    use musir_core::{compute_invariants, is_musically_isomorphic};

    #[test]
    fn midi_exact_rational_roundtrip() {
        let mut orig = MusicalSet::new();
        orig.tempo_bpm = Rational::from_int(120);
        orig.register_instrument(Instrument::piano());
        let q = Rational::new(1, 4).unwrap();
        let triplet = Rational::new(1, 12).unwrap();

        orig.add_note(EventNote::new(60, "Piano", Rational::ZERO, q, 80));
        orig.add_note(EventNote::new(64, "Piano", Rational::ZERO, q, 76));
        orig.add_note(EventNote::new(67, "Piano", q, triplet, 96));
        orig.add_note(EventNote::new(69, "Piano", q + triplet, triplet, 96));
        orig.add_note(EventNote::new(72, "Piano", q + triplet + triplet, triplet, 100));

        let bytes = encode_midi(&orig).expect("encode midi");
        let decoded = decode_midi(&bytes).expect("decode midi");

        assert_eq!(orig.notes.len(), decoded.notes.len());
        let o_sorted = orig.norm_song();
        let d_sorted = decoded.norm_song();
        for (a, b) in o_sorted.iter().zip(d_sorted.iter()) {
            assert_eq!(a.pitch, b.pitch);
            assert_eq!(a.onset, b.onset);
            assert_eq!(a.duration, b.duration);
            assert_eq!(a.velocity, b.velocity);
            assert_eq!(a.instrument, b.instrument);
        }

        let o_vec: Vec<EventNote> = o_sorted.into_iter().cloned().collect();
        let d_vec: Vec<EventNote> = d_sorted.into_iter().cloned().collect();
        assert!(is_musically_isomorphic(
            &compute_invariants(&o_vec, Some(&orig), 5),
            &compute_invariants(&d_vec, Some(&decoded), 5)
        ));
    }
}
