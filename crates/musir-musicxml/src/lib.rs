use std::collections::BTreeMap;
use std::fmt::Write;

use musir_core::rational::{gcd_u128, lcm_u128};
use musir_core::{
    DiagCode, Diagnostic, EventNote, Instrument, MusicalLanguage, MusicalSet, Rational,
};

pub struct MusicXml;

type TieMap = BTreeMap<(String, i32), (Rational, Rational, u8)>;

#[derive(Debug, Clone)]
enum XmlEvent {
    Start {
        name: String,
        attrs: BTreeMap<String, String>,
        self_closing: bool,
    },
    End(String),
    Text(String),
}

fn parse_attrs(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        if i == k_start {
            break;
        }
        let key = raw[k_start..i].to_string();
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'=') {
            i += 1;
        }
        if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
            let q = bytes[i];
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let val = raw[v_start..i].to_string();
            if i < bytes.len() {
                i += 1;
            }
            map.insert(key, val);
        }
    }
    map
}

fn tokenize_xml(src: &str) -> Vec<XmlEvent> {
    let mut events = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if src[i..].starts_with("<!--") {
                if let Some(end) = src[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                }
                break;
            }
            if i + 1 < bytes.len() && (bytes[i + 1] == b'?' || bytes[i + 1] == b'!') {
                if let Some(end) = src[i..].find('>') {
                    i += end + 1;
                    continue;
                }
                break;
            }

            let Some(close_rel) = src[i..].find('>') else {
                break;
            };
            let tag_body = src[i + 1..i + close_rel].trim();
            i += close_rel + 1;

            if let Some(end_name) = tag_body.strip_prefix('/') {
                events.push(XmlEvent::End(end_name.trim().to_string()));
            } else {
                let self_closing = tag_body.ends_with('/');
                let clean = tag_body.trim_end_matches('/').trim();
                let (name, attr_str) = match clean.find(|c: char| c.is_ascii_whitespace()) {
                    Some(sp) => (&clean[..sp], clean[sp..].trim()),
                    None => (clean, ""),
                };
                events.push(XmlEvent::Start {
                    name: name.to_string(),
                    attrs: parse_attrs(attr_str),
                    self_closing,
                });
            }
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            let txt = src[start..i].trim();
            if !txt.is_empty() {
                events.push(XmlEvent::Text(txt.to_string()));
            }
        }
    }
    events
}

fn step_to_semitone(step: &str) -> Option<i32> {
    match step.trim() {
        "C" | "c" => Some(0),
        "D" | "d" => Some(2),
        "E" | "e" => Some(4),
        "F" | "f" => Some(5),
        "G" | "g" => Some(7),
        "A" | "a" => Some(9),
        "B" | "b" => Some(11),
        _ => None,
    }
}

fn midi_to_xml_pitch(pitch: i32) -> (&'static str, i32, i32) {
    const TABLE: [(&str, i32); 12] = [
        ("C", 0),
        ("C", 1),
        ("D", 0),
        ("D", 1),
        ("E", 0),
        ("F", 0),
        ("F", 1),
        ("G", 0),
        ("G", 1),
        ("A", 0),
        ("A", 1),
        ("B", 0),
    ];
    let pc = pitch.rem_euclid(12) as usize;
    let octave = pitch.div_euclid(12) - 1;
    let (step, alter) = TABLE[pc];
    (step, alter, octave)
}

fn resolve_inst(name: &str) -> Instrument {
    match name.to_ascii_lowercase().as_str() {
        "piano" | "acoustic grand piano" => Instrument::piano(),
        "guitar" => Instrument::guitar(),
        "harp" => Instrument::harp(),
        "organ" | "organchurch" => Instrument::organ_church(),
        "organrock" => Instrument::organ_rock(),
        _ => Instrument::generic_midi(name.to_string(), 0),
    }
}

#[derive(Default)]
struct NoteBuilder {
    active: bool,
    is_rest: bool,
    is_chord: bool,
    step: Option<String>,
    alter: i32,
    octave: Option<i32>,
    duration: i64,
    voice: String,
    velocity: u8,
    tie_start: bool,
    tie_stop: bool,
}

pub fn decode_musicxml(source: &str) -> Result<MusicalSet, Vec<Diagnostic>> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let events = tokenize_xml(source);
    if events.is_empty() {
        return Err(vec![Diagnostic::new(
            DiagCode::EW001,
            "musicxml",
            "Empty or invalid MusicXML document.",
        )]);
    }

    let mut m_set = MusicalSet::new();
    m_set.instruments.clear();
    let mut part_names: BTreeMap<String, String> = BTreeMap::new();

    let mut stack: Vec<String> = Vec::new();
    let mut cur_score_part_id: Option<String> = None;
    let mut cur_part_inst = String::from("Piano");
    let mut divisions: i64 = 1;
    let mut tempo_set = false;

    let mut measure_start = Rational::ZERO;
    let mut pos_divs: i64 = 0;
    let mut last_onset_divs: i64 = 0;
    let mut max_pos_divs: i64 = 0;
    let mut pending_ties: TieMap = BTreeMap::new();

    let mut in_backup = false;
    let mut in_forward = false;
    let mut nb = NoteBuilder::default();

    for ev in events {
        match ev {
            XmlEvent::Start {
                name,
                attrs,
                self_closing,
            } => {
                match name.as_str() {
                    "score-part" => {
                        cur_score_part_id = attrs.get("id").cloned();
                    }
                    "part" => {
                        let pid = attrs.get("id").cloned().unwrap_or_else(|| "P1".to_string());
                        let pname = part_names
                            .get(&pid)
                            .cloned()
                            .unwrap_or_else(|| "Piano".to_string());
                        let inst = resolve_inst(&pname);
                        cur_part_inst = inst.name.clone();
                        m_set.register_instrument(inst);
                        measure_start = Rational::ZERO;
                        divisions = 1;
                        pending_ties.clear();
                    }
                    "measure" => {
                        pos_divs = 0;
                        last_onset_divs = 0;
                        max_pos_divs = 0;
                    }
                    "sound" => {
                        if !tempo_set {
                            if let Some(t_str) = attrs.get("tempo") {
                                if let Ok(bpm) = Rational::parse_str(t_str) {
                                    if bpm.is_positive() {
                                        m_set.tempo_bpm = bpm;
                                        tempo_set = true;
                                    }
                                }
                            }
                        }
                    }
                    "backup" => in_backup = true,
                    "forward" => in_forward = true,
                    "note" => {
                        let vel = attrs
                            .get("dynamics")
                            .and_then(|d| d.parse::<f64>().ok())
                            .map_or(80u8, |d| (d * 0.9).round().clamp(1.0, 127.0) as u8);
                        nb = NoteBuilder {
                            active: true,
                            voice: "1".to_string(),
                            velocity: vel,
                            ..NoteBuilder::default()
                        };
                    }
                    "rest" if nb.active => nb.is_rest = true,
                    "chord" if nb.active => nb.is_chord = true,
                    "tie" if nb.active => {
                        if let Some(tt) = attrs.get("type") {
                            if tt == "start" {
                                nb.tie_start = true;
                            } else if tt == "stop" {
                                nb.tie_stop = true;
                            }
                        }
                    }
                    _ => {}
                }
                if !self_closing {
                    stack.push(name);
                }
            }
            XmlEvent::Text(txt) => {
                let top = stack.last().map(String::as_str).unwrap_or("");
                match top {
                    "part-name" => {
                        if let Some(ref pid) = cur_score_part_id {
                            part_names.insert(pid.clone(), txt);
                        }
                    }
                    "divisions" => {
                        if let Ok(d) = txt.parse::<i64>() {
                            if d > 0 {
                                divisions = d;
                            }
                        }
                    }
                    "duration" => {
                        if let Ok(d) = txt.parse::<i64>() {
                            if nb.active {
                                nb.duration = d;
                            } else if in_backup {
                                pos_divs = pos_divs.saturating_sub(d.max(0)).max(0);
                            } else if in_forward {
                                pos_divs = pos_divs.saturating_add(d.max(0));
                                max_pos_divs = max_pos_divs.max(pos_divs);
                            }
                        }
                    }
                    "step" if nb.active => nb.step = Some(txt),
                    "alter" if nb.active => {
                        if let Ok(a) = txt.parse::<i32>() {
                            nb.alter = a;
                        }
                    }
                    "octave" if nb.active => {
                        if let Ok(o) = txt.parse::<i32>() {
                            nb.octave = Some(o);
                        }
                    }
                    "voice" if nb.active => nb.voice = txt,
                    _ => {}
                }
            }
            XmlEvent::End(name) => {
                stack.pop();
                match name.as_str() {
                    "score-part" => cur_score_part_id = None,
                    "backup" => in_backup = false,
                    "forward" => in_forward = false,
                    "measure" => {
                        let denom = (4 * divisions).max(1);
                        if let Ok(m_dur) = Rational::new(max_pos_divs, denom) {
                            measure_start = measure_start + m_dur;
                        }
                    }
                    "note" if nb.active => {
                        let denom = (4 * divisions).max(1);
                        let onset_d = if nb.is_chord {
                            last_onset_divs
                        } else {
                            pos_divs
                        };
                        if !nb.is_chord {
                            last_onset_divs = onset_d;
                            pos_divs = pos_divs.saturating_add(nb.duration.max(0));
                            max_pos_divs = max_pos_divs.max(pos_divs);
                        }
                        if !nb.is_rest && nb.duration > 0 {
                            if let (Some(ref st), Some(oct)) = (&nb.step, nb.octave) {
                                if let Some(semi) = step_to_semitone(st) {
                                    let pitch = (oct + 1) * 12 + semi + nb.alter;
                                    let onset = measure_start
                                        + Rational::new(onset_d, denom).unwrap_or(Rational::ZERO);
                                    let dur =
                                        Rational::new(nb.duration, denom).unwrap_or(Rational::ZERO);
                                    let tkey = (nb.voice.clone(), pitch);

                                    if nb.tie_start && !nb.tie_stop {
                                        pending_ties.insert(tkey, (onset, dur, nb.velocity));
                                    } else if nb.tie_start && nb.tie_stop {
                                        pending_ties
                                            .entry(tkey)
                                            .and_modify(|e| e.1 = e.1 + dur)
                                            .or_insert((onset, dur, nb.velocity));
                                    } else if nb.tie_stop {
                                        if let Some((s_on, acc_d, s_vel)) =
                                            pending_ties.remove(&tkey)
                                        {
                                            m_set.notes.push(EventNote::new(
                                                pitch,
                                                cur_part_inst.clone(),
                                                s_on,
                                                acc_d + dur,
                                                s_vel,
                                            ));
                                        } else {
                                            m_set.notes.push(EventNote::new(
                                                pitch,
                                                cur_part_inst.clone(),
                                                onset,
                                                dur,
                                                nb.velocity,
                                            ));
                                        }
                                    } else {
                                        m_set.notes.push(EventNote::new(
                                            pitch,
                                            cur_part_inst.clone(),
                                            onset,
                                            dur,
                                            nb.velocity,
                                        ));
                                    }
                                }
                            }
                        }
                        nb.active = false;
                    }
                    _ => {}
                }
            }
        }
    }

    if m_set.instruments.is_empty() {
        m_set.register_instrument(Instrument::piano());
    }
    Ok(m_set)
}

fn choose_divisions(m_set: &MusicalSet) -> i64 {
    let mut den_lcm: u128 = 4;
    for ev in &m_set.notes {
        if let Some(l1) = lcm_u128(den_lcm, ev.onset.den() as u128) {
            if let Some(l2) = lcm_u128(l1, ev.duration.den() as u128) {
                if l2 <= 400_000 {
                    den_lcm = l2;
                }
            }
        }
    }
    let g = gcd_u128(den_lcm, 4);
    let min_div = (den_lcm / g).max(1);
    min_div.min(100_000) as i64
}

fn to_divs(r: Rational, divs_per_whole: i64) -> i64 {
    let num = i128::from(r.num()) * i128::from(divs_per_whole);
    let den = i128::from(r.den());
    ((num + den / 2) / den) as i64
}

/// Linear-time O(N + M) MusicXML 3.1 encoder with sliding voice pointers.
pub fn encode_musicxml(m_set: &MusicalSet) -> Result<String, Vec<Diagnostic>> {
    let divisions = choose_divisions(m_set);
    let divs_per_whole = 4 * divisions;
    let measure_len = Rational::ONE;

    let mut by_inst: BTreeMap<String, Vec<&EventNote>> = BTreeMap::new();
    for ev in &m_set.notes {
        by_inst.entry(ev.instrument.clone()).or_default().push(ev);
    }
    if by_inst.is_empty() {
        by_inst.insert("Piano".to_string(), Vec::new());
    }

    let global_end = m_set
        .notes
        .iter()
        .map(EventNote::end_time)
        .max()
        .unwrap_or(measure_len);
    let num_measures = ((global_end.to_f64() / measure_len.to_f64()).ceil() as usize).max(1);

    let mut out = String::new();
    let _ = writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(out, "<score-partwise version=\"3.1\">");
    let _ = writeln!(out, "  <part-list>");
    for (idx, inst_name) in by_inst.keys().enumerate() {
        let _ = writeln!(out, "    <score-part id=\"P{}\">", idx + 1);
        let _ = writeln!(out, "      <part-name>{inst_name}</part-name>");
        let _ = writeln!(out, "    </score-part>");
    }
    let _ = writeln!(out, "  </part-list>");

    for (idx, (_, mut inst_ev)) in by_inst.into_iter().enumerate() {
        inst_ev.sort_by(|a, b| a.onset.cmp(&b.onset).then_with(|| a.pitch.cmp(&b.pitch)));
        let mut voices: Vec<Vec<&EventNote>> = Vec::new();
        let mut v_ends: Vec<Rational> = Vec::new();
        for ev in inst_ev {
            if let Some(vi) = v_ends.iter().position(|e| *e <= ev.onset) {
                voices[vi].push(ev);
                v_ends[vi] = ev.end_time();
            } else {
                voices.push(vec![ev]);
                v_ends.push(ev.end_time());
            }
        }
        if voices.is_empty() {
            voices.push(Vec::new());
        }

        let _ = writeln!(out, "  <part id=\"P{}\">", idx + 1);
        let mut v_ptrs = vec![0usize; voices.len()];
        for m_idx in 0..num_measures {
            let m_start = Rational::from_int(m_idx as i64) * measure_len;
            let m_end = m_start + measure_len;
            let _ = writeln!(out, "    <measure number=\"{}\">", m_idx + 1);
            if m_idx == 0 {
                let _ = writeln!(out, "      <attributes>");
                let _ = writeln!(out, "        <divisions>{divisions}</divisions>");
                let _ = writeln!(
                    out,
                    "        <time><beats>4</beats><beat-type>4</beat-type></time>"
                );
                let _ = writeln!(out, "        <clef><sign>G</sign><line>2</line></clef>");
                let _ = writeln!(out, "      </attributes>");
                let _ = writeln!(
                    out,
                    "      <direction><sound tempo=\"{:.3}\"/></direction>",
                    m_set.tempo_bpm.to_f64()
                );
            }

            for (vi, v_events) in voices.iter().enumerate() {
                if vi > 0 {
                    let _ = writeln!(
                        out,
                        "      <backup><duration>{divs_per_whole}</duration></backup>"
                    );
                }
                let mut cur_pos = m_start;
                let ptr = &mut v_ptrs[vi];
                while *ptr < v_events.len() && v_events[*ptr].end_time() <= m_start {
                    *ptr += 1;
                }
                let mut j = *ptr;
                while j < v_events.len() && v_events[j].onset < m_end {
                    let ev = v_events[j];
                    let n_end = ev.end_time();
                    let seg_s = ev.onset.max(m_start);
                    let seg_e = n_end.min(m_end);
                    if seg_s > cur_pos {
                        let gap_d = to_divs(seg_s - cur_pos, divs_per_whole);
                        if gap_d > 0 {
                            let _ = writeln!(
                                out,
                                "      <note><rest/><duration>{gap_d}</duration><voice>{}</voice></note>",
                                vi + 1
                            );
                        }
                    }
                    let seg_d = to_divs(seg_e - seg_s, divs_per_whole).max(1);
                    let (step, alter, oct) = midi_to_xml_pitch(ev.pitch);
                    let dyn_pct = (f64::from(ev.velocity) / 90.0) * 100.0;
                    let tie_stop = ev.onset < m_start;
                    let tie_start = n_end > m_end;

                    let _ = write!(out, "      <note dynamics=\"{dyn_pct:.2}\">");
                    let _ = write!(out, "<pitch><step>{step}</step>");
                    if alter != 0 {
                        let _ = write!(out, "<alter>{alter}</alter>");
                    }
                    let _ = write!(out, "<octave>{oct}</octave></pitch>");
                    let _ = write!(out, "<duration>{seg_d}</duration>");
                    if tie_stop {
                        out.push_str("<tie type=\"stop\"/>");
                    }
                    if tie_start {
                        out.push_str("<tie type=\"start\"/>");
                    }
                    let _ = writeln!(out, "<voice>{}</voice></note>", vi + 1);
                    cur_pos = seg_e;
                    if n_end <= m_end {
                        *ptr = j + 1;
                    }
                    j += 1;
                }
                if cur_pos < m_end {
                    let rem_d = to_divs(m_end - cur_pos, divs_per_whole);
                    if rem_d > 0 {
                        let _ = writeln!(
                            out,
                            "      <note><rest/><duration>{rem_d}</duration><voice>{}</voice></note>",
                            vi + 1
                        );
                    }
                }
            }

            let _ = writeln!(out, "    </measure>");
        }
        let _ = writeln!(out, "  </part>");
    }

    let _ = writeln!(out, "</score-partwise>");
    Ok(out)
}

impl MusicalLanguage for MusicXml {
    const NAME: &'static str = "MusicXML";
    type Program = String;

    fn decode(source: &str) -> Result<MusicalSet, Vec<Diagnostic>> {
        decode_musicxml(source)
    }

    fn encode(m_set: &MusicalSet) -> Result<String, Vec<Diagnostic>> {
        encode_musicxml(m_set)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musir_core::{compute_invariants, is_musically_isomorphic};

    #[test]
    fn musicxml_polyphonic_triplets_and_three_measure_tie() {
        let mut orig = MusicalSet::new();
        let q = Rational::new(1, 4).unwrap();
        let tr = Rational::new(1, 12).unwrap();
        orig.add_note(EventNote::new(60, "Piano", Rational::ZERO, q, 80));
        orig.add_note(EventNote::new(64, "Piano", Rational::ZERO, Rational::new(1, 2).unwrap(), 92));
        orig.add_note(EventNote::new(67, "Piano", q, tr, 84));
        orig.add_note(EventNote::new(69, "Piano", q + tr, tr, 84));
        orig.add_note(EventNote::new(
            72,
            "Piano",
            Rational::new(1, 2).unwrap(),
            Rational::new(9, 4).unwrap(),
            96,
        ));

        let xml = MusicXml::encode(&orig).expect("encode xml");
        let dec = MusicXml::decode(&xml).expect("decode xml");

        let v0: Vec<EventNote> = orig.norm_song().into_iter().cloned().collect();
        let v1: Vec<EventNote> = dec.norm_song().into_iter().cloned().collect();
        assert_eq!(v0.len(), v1.len());
        for (a, b) in v0.iter().zip(v1.iter()) {
            assert_eq!(a.pitch, b.pitch);
            assert_eq!(a.onset, b.onset);
            assert_eq!(a.duration, b.duration);
            assert_eq!(a.velocity, b.velocity);
        }
        assert!(is_musically_isomorphic(
            &compute_invariants(&v0, Some(&orig), 5),
            &compute_invariants(&v1, Some(&dec), 5)
        ));
    }
}
