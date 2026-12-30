pub mod ast;
pub mod parser;

use std::collections::{BTreeMap, BTreeSet};

use ast::{Clef, Measure, Score, TieSpec, VoiceItem, WsnlNote};
use musir_core::{
    format_abs_pitch, DiagCode, Diagnostic, EventNote, Instrument, MusicalLanguage, MusicalSet,
    Rational, ValidationReport,
};

pub struct Wsnl;

/// Static semantic validation (E-W001..E-W006, W-W001 from Chapter 4, Appendix I.2.4).
pub fn validate_score(score: &Score) -> ValidationReport {
    let mut report = ValidationReport::default();

    for part in &score.parts {
        let mut staff_ids = BTreeSet::new();
        let mut part_measure_ids = BTreeSet::new();

        for staff in &part.staves {
            for m in &staff.measures {
                part_measure_ids.insert(m.id.clone());
            }
        }

        for staff in &part.staves {
            if !staff_ids.insert(staff.id.clone()) {
                report.push(Diagnostic::new(
                    DiagCode::EW001,
                    format!("part {}", part.name),
                    format!("Duplicate staff identifier '{}' in part {}.", staff.id, part.name),
                ));
            }

            let mut staff_measure_ids = BTreeSet::new();
            let (min_clef_p, max_clef_p) = staff.clef.pitch_range();
            let mut active_time: Option<(i64, i64)> = None;
            let mut voice_has_dynamic: BTreeMap<String, bool> = BTreeMap::new();
            let mut open_ties: BTreeMap<(String, i32), String> = BTreeMap::new();

            for (m_idx, m) in staff.measures.iter().enumerate() {
                let m_loc = format!("{}/{}/{}", part.name, staff.id, m.id);
                if !staff_measure_ids.insert(m.id.clone()) {
                    report.push(Diagnostic::new(
                        DiagCode::EW001,
                        &m_loc,
                        format!("Duplicate measure identifier '{}' in staff {}.", m.id, staff.id),
                    ));
                }

                if let Some(ts) = m.time_sig {
                    active_time = Some(ts);
                } else if m_idx == 0 {
                    report.push(Diagnostic::new(
                        DiagCode::EW002,
                        &m_loc,
                        format!("Missing time signature in the first measure of staff {}.", staff.id),
                    ));
                }

                for tgt in [&m.repeat, &m.jump].into_iter().flatten() {
                    let is_builtin = matches!(
                        tgt.as_str(),
                        "start" | "end" | "D.C." | "D.S." | "Coda" | "Fine"
                    );
                    if !is_builtin && !part_measure_ids.contains(tgt) {
                        report.push(Diagnostic::new(
                            DiagCode::EW005,
                            &m_loc,
                            format!("Jump target label '{tgt}' not found in part {}.", part.name),
                        ));
                    }
                }

                let expected_dur = active_time
                    .and_then(|(n, d)| Rational::new(n, d).ok())
                    .unwrap_or(Rational::ONE);

                let mut voice_ids = BTreeSet::new();
                for v in &m.voices {
                    let v_loc = format!("{m_loc}/{}", v.id);
                    if !voice_ids.insert(v.id.clone()) {
                        report.push(Diagnostic::new(
                            DiagCode::EW001,
                            &v_loc,
                            format!("Duplicate voice identifier '{}' in measure {}.", v.id, m.id),
                        ));
                    }
                    voice_has_dynamic.entry(v.id.clone()).or_insert(false);

                    let mut dur_sum = Rational::ZERO;
                    for item in &v.items {
                        match item {
                            VoiceItem::Rest { duration } => {
                                if !duration.is_positive() {
                                    report.push(Diagnostic::new(
                                        DiagCode::EG004,
                                        &v_loc,
                                        format!("Rest duration {duration} is not strictly positive."),
                                    ));
                                }
                                dur_sum = dur_sum + *duration;
                            }
                            VoiceItem::Note(ev) => {
                                check_note_semantics(
                                    ev,
                                    &v.id,
                                    &m.id,
                                    &v_loc,
                                    staff.clef,
                                    (min_clef_p, max_clef_p),
                                    &mut open_ties,
                                    &mut voice_has_dynamic,
                                    &mut report,
                                );
                                dur_sum = dur_sum + ev.duration;
                            }
                            VoiceItem::Chord { notes: chord_evs } => {
                                let mut max_d = Rational::ZERO;
                                for ev in chord_evs {
                                    check_note_semantics(
                                        ev,
                                        &v.id,
                                        &m.id,
                                        &v_loc,
                                        staff.clef,
                                        (min_clef_p, max_clef_p),
                                        &mut open_ties,
                                        &mut voice_has_dynamic,
                                        &mut report,
                                    );
                                    if ev.duration > max_d {
                                        max_d = ev.duration;
                                    }
                                }
                                dur_sum = dur_sum + max_d;
                            }
                        }
                    }

                    if active_time.is_some() && dur_sum != expected_dur {
                        report.push(Diagnostic::new(
                            DiagCode::EW003,
                            &v_loc,
                            format!(
                                "Voice {} in measure {} sums to {}, expected {}.",
                                v.id, m.id, dur_sum, expected_dur
                            ),
                        ));
                    }
                }
            }

            for ((vid, pitch), start_m) in open_ties {
                report.push(Diagnostic::new(
                    DiagCode::EW004,
                    format!("{}/{}/{}", part.name, staff.id, start_m),
                    format!(
                        "Unmatched TIE=start on pitch {} in voice {}.",
                        format_abs_pitch(pitch),
                        vid
                    ),
                ));
            }

            for (vid, has_dyn) in voice_has_dynamic {
                if !has_dyn {
                    report.push(Diagnostic::new(
                        DiagCode::WW001,
                        format!("{}/{}/{}", part.name, staff.id, vid),
                        format!("No dynamic marking in voice {vid}; using default mf (80)."),
                    ));
                }
            }
        }
    }

    report
}

#[allow(clippy::too_many_arguments)]
fn check_note_semantics(
    ev: &WsnlNote,
    voice_id: &str,
    measure_id: &str,
    loc: &str,
    clef: Clef,
    clef_range: (i32, i32),
    open_ties: &mut BTreeMap<(String, i32), String>,
    voice_has_dynamic: &mut BTreeMap<String, bool>,
    report: &mut ValidationReport,
) {
    if !ev.duration.is_positive() {
        report.push(Diagnostic::new(
            DiagCode::EG004,
            loc,
            format!("Note duration {} is not strictly positive.", ev.duration),
        ));
    }
    if ev.pitch < clef_range.0 || ev.pitch > clef_range.1 {
        report.push(Diagnostic::new(
            DiagCode::EW006,
            loc,
            format!(
                "Pitch {} ({}) is outside the range [{}, {}] of clef {}.",
                format_abs_pitch(ev.pitch),
                ev.pitch,
                clef_range.0,
                clef_range.1,
                clef.as_str()
            ),
        ));
    }
    if ev.dynamic.is_some() {
        voice_has_dynamic.insert(voice_id.to_string(), true);
    }
    let key = (voice_id.to_string(), ev.pitch);
    match ev.tie {
        Some(TieSpec::Start) => {
            open_ties.insert(key, measure_id.to_string());
        }
        Some(TieSpec::Stop) => {
            if open_ties.remove(&key).is_none() {
                report.push(Diagnostic::new(
                    DiagCode::EW004,
                    loc,
                    format!(
                        "Unmatched TIE=stop on pitch {} in voice {}.",
                        format_abs_pitch(ev.pitch),
                        voice_id
                    ),
                ));
            }
        }
        Some(TieSpec::Both) => {
            if let std::collections::btree_map::Entry::Occupied(mut e) = open_ties.entry(key) {
                e.insert(measure_id.to_string());
            } else {
                report.push(Diagnostic::new(
                    DiagCode::EW004,
                    loc,
                    format!(
                        "Unmatched TIE=both (missing prior start) on pitch {} in voice {}.",
                        format_abs_pitch(ev.pitch),
                        voice_id
                    ),
                ));
            }
        }
        None => {}
    }
}

fn linearize_measures(measures: &[Measure]) -> Vec<&Measure> {
    if measures.is_empty() {
        return Vec::new();
    }
    let mut id_to_idx: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, m) in measures.iter().enumerate() {
        id_to_idx.insert(m.id.as_str(), i);
    }

    let mut out = Vec::new();
    let mut idx = 0usize;
    let mut pass: u32 = 1;
    let mut repeat_start_idx: usize = 0;
    let mut jumps_taken: BTreeSet<(usize, String)> = BTreeSet::new();
    let max_steps = measures.len().saturating_mul(8).max(16);

    while idx < measures.len() && out.len() < max_steps {
        let m = &measures[idx];

        if let Some(v) = m.volta {
            if v != pass {
                idx += 1;
                continue;
            }
        }

        if m.repeat.as_deref() == Some("start") {
            repeat_start_idx = idx;
        }

        out.push(m);

        if let Some(ref j) = m.jump {
            if j == "Fine" && pass > 1 {
                break;
            }
            if j == "D.C." && jumps_taken.insert((idx, j.clone())) {
                pass += 1;
                idx = 0;
                continue;
            }
            if let Some(&target_idx) = id_to_idx.get(j.as_str()) {
                if jumps_taken.insert((idx, j.clone())) {
                    pass += 1;
                    idx = target_idx;
                    continue;
                }
            }
        }

        if let Some(ref r) = m.repeat {
            if r == "end" && jumps_taken.insert((idx, "repeat_end".to_string())) {
                pass += 1;
                idx = repeat_start_idx;
                continue;
            } else if r != "start" {
                if let Some(&target_idx) = id_to_idx.get(r.as_str()) {
                    if jumps_taken.insert((idx, format!("repeat_{r}"))) {
                        pass += 1;
                        idx = target_idx;
                        continue;
                    }
                }
            }
        }

        idx += 1;
    }

    out
}

pub fn decode_score(score: &Score) -> Result<MusicalSet, Vec<Diagnostic>> {
    let report = validate_score(score);
    if !report.is_valid() {
        return Err(report
            .diagnostics
            .into_iter()
            .filter(Diagnostic::is_error)
            .collect());
    }

    let mut m_set = MusicalSet::new();
    m_set.instruments.clear();
    if let Some(bpm) = score.tempo_bpm {
        m_set.tempo_bpm = bpm;
    }

    for part in &score.parts {
        let inst = match part.name.to_ascii_lowercase().as_str() {
            "piano" => Instrument::piano(),
            "guitar" => Instrument::guitar(),
            "harp" => Instrument::harp(),
            "organ" | "organchurch" => Instrument::organ_church(),
            "organrock" => Instrument::organ_rock(),
            _ => Instrument::generic_midi(part.name.clone(), 0),
        };
        let inst_name = inst.name.clone();
        m_set.register_instrument(inst);

        for staff in &part.staves {
            let linearized = linearize_measures(&staff.measures);
            let mut active_time = (4_i64, 4_i64);
            let mut measure_start = Rational::ZERO;

            let mut pending_ties: BTreeMap<(String, i32), (Rational, Rational, u8)> =
                BTreeMap::new();
            let mut voice_dyn: BTreeMap<String, u8> = BTreeMap::new();

            for m in linearized {
                if let Some(ts) = m.time_sig {
                    active_time = ts;
                }
                let measure_dur = Rational::new(active_time.0, active_time.1)
                    .unwrap_or(Rational::ONE);

                for v in &m.voices {
                    let mut cursor = measure_start;
                    let cur_vel = *voice_dyn.entry(v.id.clone()).or_insert(80);
                    let mut vel = cur_vel;

                    for item in &v.items {
                        match item {
                            VoiceItem::Rest { duration } => {
                                cursor = cursor + *duration;
                            }
                            VoiceItem::Note(ev) => {
                                if let Some(d) = ev.dynamic {
                                    vel = d;
                                    voice_dyn.insert(v.id.clone(), vel);
                                }
                                emit_wsnl_note(
                                    &mut m_set,
                                    &mut pending_ties,
                                    &inst_name,
                                    &v.id,
                                    ev,
                                    cursor,
                                    vel,
                                );
                                cursor = cursor + ev.duration;
                            }
                            VoiceItem::Chord { notes: chord_evs } => {
                                let mut max_d = Rational::ZERO;
                                for ev in chord_evs {
                                    let note_vel = ev.dynamic.unwrap_or(vel);
                                    if let Some(d) = ev.dynamic {
                                        vel = d;
                                        voice_dyn.insert(v.id.clone(), vel);
                                    }
                                    emit_wsnl_note(
                                        &mut m_set,
                                        &mut pending_ties,
                                        &inst_name,
                                        &v.id,
                                        ev,
                                        cursor,
                                        note_vel,
                                    );
                                    if ev.duration > max_d {
                                        max_d = ev.duration;
                                    }
                                }
                                cursor = cursor + max_d;
                            }
                        }
                    }
                }

                measure_start = measure_start + measure_dur;
            }
        }
    }

    if m_set.instruments.is_empty() {
        m_set.register_instrument(Instrument::piano());
    }
    Ok(m_set)
}

fn emit_wsnl_note(
    m_set: &mut MusicalSet,
    pending_ties: &mut BTreeMap<(String, i32), (Rational, Rational, u8)>,
    inst_name: &str,
    voice_id: &str,
    ev: &WsnlNote,
    onset: Rational,
    vel: u8,
) {
    let key = (voice_id.to_string(), ev.pitch);
    match ev.tie {
        Some(TieSpec::Start) => {
            pending_ties.insert(key, (onset, ev.duration, vel));
        }
        Some(TieSpec::Both) => {
            if let Some(entry) = pending_ties.get_mut(&key) {
                entry.1 = entry.1 + ev.duration;
            } else {
                pending_ties.insert(key, (onset, ev.duration, vel));
            }
        }
        Some(TieSpec::Stop) => {
            if let Some((start_t, acc_d, start_v)) = pending_ties.remove(&key) {
                m_set.notes.push(EventNote::new(
                    ev.pitch,
                    inst_name,
                    start_t,
                    acc_d + ev.duration,
                    start_v,
                ));
            } else {
                m_set
                    .notes
                    .push(EventNote::new(ev.pitch, inst_name, onset, ev.duration, vel));
            }
        }
        None => {
            m_set
                .notes
                .push(EventNote::new(ev.pitch, inst_name, onset, ev.duration, vel));
        }
    }
}

/// Linear-time O(N + M) WSNL encoder with sliding voice pointers, automatic clef splitting, and barline ties.
pub fn encode_wsnl(m_set: &MusicalSet) -> Result<String, Vec<Diagnostic>> {
    use std::fmt::Write;

    let mut out = String::new();
    let _ = writeln!(out, "SCORE TEMPO={} {{", m_set.tempo_bpm);

    let mut by_inst: BTreeMap<String, Vec<&EventNote>> = BTreeMap::new();
    for ev in &m_set.notes {
        by_inst.entry(ev.instrument.clone()).or_default().push(ev);
    }

    let measure_len = Rational::ONE;

    for (inst_name, ev_vec) in by_inst {
        let _ = writeln!(out, "  PART \"{inst_name}\" {{");

        let min_p = ev_vec.iter().map(|ev| ev.pitch).min().unwrap_or(60);
        let max_p = ev_vec.iter().map(|ev| ev.pitch).max().unwrap_or(60);

        let staves_spec: Vec<(&str, Clef, Vec<&EventNote>)> = if min_p < 48 && max_p > 76 {
            let upper: Vec<&EventNote> = ev_vec.iter().copied().filter(|ev| ev.pitch >= 60).collect();
            let lower: Vec<&EventNote> = ev_vec.iter().copied().filter(|ev| ev.pitch < 60).collect();
            let mut v = Vec::new();
            if !upper.is_empty() {
                v.push(("upper", Clef::G, upper));
            }
            if !lower.is_empty() {
                v.push(("lower", Clef::F, lower));
            }
            v
        } else if max_p <= 76 && min_p < 48 {
            vec![("lower", Clef::F, ev_vec)]
        } else {
            vec![("upper", Clef::G, ev_vec)]
        };

        let global_end = m_set
            .notes
            .iter()
            .map(EventNote::end_time)
            .max()
            .unwrap_or(measure_len);
        let num_measures = ((global_end.to_f64() / measure_len.to_f64()).ceil() as usize).max(1);

        for (staff_id, clef, mut s_evs) in staves_spec {
            s_evs.sort_by(|a, b| a.onset.cmp(&b.onset).then_with(|| a.pitch.cmp(&b.pitch)));

            let mut voices: Vec<Vec<&EventNote>> = Vec::new();
            let mut voice_ends: Vec<Rational> = Vec::new();
            for ev in s_evs {
                if let Some(v_idx) = voice_ends.iter().position(|e| *e <= ev.onset) {
                    voices[v_idx].push(ev);
                    voice_ends[v_idx] = ev.end_time();
                } else {
                    voices.push(vec![ev]);
                    voice_ends.push(ev.end_time());
                }
            }

            let _ = writeln!(out, "    STAFF id=\"{staff_id}\" CLEF={} {{", clef.as_str());
            let mut v_ptrs = vec![0usize; voices.len()];
            for m_idx in 0..num_measures {
                let m_start = Rational::from_int(m_idx as i64) * measure_len;
                let m_end = m_start + measure_len;
                if m_idx == 0 {
                    let _ = writeln!(
                        out,
                        "      MEASURE id=\"{staff_id}_m{}\" TIME=4/4 {{",
                        m_idx + 1
                    );
                } else {
                    let _ = writeln!(out, "      MEASURE id=\"{staff_id}_m{}\" {{", m_idx + 1);
                }

                for (v_idx, v_items) in voices.iter().enumerate() {
                    let _ = writeln!(out, "        VOICE id=\"v{}\" {{", v_idx + 1);
                    let mut cursor = m_start;
                    let ptr = &mut v_ptrs[v_idx];
                    while *ptr < v_items.len() && v_items[*ptr].end_time() <= m_start {
                        *ptr += 1;
                    }
                    let mut j = *ptr;
                    while j < v_items.len() && v_items[j].onset < m_end {
                        let ev = v_items[j];
                        let n_end = ev.end_time();
                        let seg_start = ev.onset.max(m_start);
                        let seg_end = n_end.min(m_end);
                        if seg_start > cursor {
                            let gap = seg_start - cursor;
                            let _ = writeln!(out, "          REST DURATION={gap};");
                        }
                        let seg_dur = seg_end - seg_start;
                        let tie_stop = ev.onset < m_start;
                        let tie_start = n_end > m_end;
                        let tie_str = match (tie_stop, tie_start) {
                            (true, true) => " TIE=both",
                            (true, false) => " TIE=stop",
                            (false, true) => " TIE=start",
                            (false, false) => "",
                        };
                        let _ = writeln!(
                            out,
                            "          NOTE PITCH={} DURATION={}{} DYNAMIC={};",
                            format_abs_pitch(ev.pitch),
                            seg_dur,
                            tie_str,
                            ev.velocity
                        );
                        cursor = seg_end;
                        if n_end <= m_end {
                            *ptr = j + 1;
                        }
                        j += 1;
                    }
                    if cursor < m_end {
                        let rem = m_end - cursor;
                        let _ = writeln!(out, "          REST DURATION={rem};");
                    }
                    let _ = writeln!(out, "        }}");
                }
                let _ = writeln!(out, "      }}");
            }
            let _ = writeln!(out, "    }}");
        }
        let _ = writeln!(out, "  }}");
    }
    let _ = writeln!(out, "}}");
    Ok(out)
}

impl MusicalLanguage for Wsnl {
    const NAME: &'static str = "WSNL";
    type Program = Score;

    fn decode(source: &str) -> Result<MusicalSet, Vec<Diagnostic>> {
        let score = parser::parse_wsnl(source)?;
        decode_score(&score)
    }

    fn encode(m_set: &MusicalSet) -> Result<String, Vec<Diagnostic>> {
        encode_wsnl(m_set)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musir_core::{compute_invariants, is_musically_isomorphic};

    #[test]
    fn wsnl_ties_chords_and_repeats() {
        let src = r#"
        SCORE TEMPO=120 {
          PART "Piano" {
            STAFF id="upper" CLEF=G {
              MEASURE id="m1" TIME=4/4 REPEAT="start" {
                VOICE id="v1" {
                  NOTE PITCH=C5 DURATION=0.5 DYNAMIC=f;
                  NOTE PITCH=D5 DURATION=0.5 TIE=start;
                }
              }
              MEASURE id="m2" REPEAT="end" {
                VOICE id="v1" {
                  NOTE PITCH=D5 DURATION=0.25 TIE=stop;
                  CHORD {
                    NOTE PITCH=E5 DURATION=0.75;
                    NOTE PITCH=G5 DURATION=0.75;
                  };
                }
              }
            }
          }
        }
        "#;

        let m_set = Wsnl::decode(src).expect("valid WSNL");
        assert_eq!(m_set.notes.len(), 8);
        let d5_list: Vec<&EventNote> = m_set.notes.iter().filter(|ev| ev.pitch == 74).collect();
        assert_eq!(d5_list.len(), 2);
        assert_eq!(d5_list[0].duration, Rational::new(3, 4).unwrap());
    }

    #[test]
    fn wsnl_catches_ew003_and_ew006() {
        let bad = r#"
        SCORE {
          PART "Piano" {
            STAFF id="upper" CLEF=G {
              MEASURE id="m1" TIME=4/4 {
                VOICE id="v1" {
                  NOTE PITCH=C2 DURATION=0.5;
                }
              }
            }
          }
        }
        "#;
        let score = parser::parse_wsnl(bad).expect("parse ok");
        let rep = validate_score(&score);
        assert!(!rep.is_valid());
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::EW003));
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::EW006));
    }

    #[test]
    fn wsnl_roundtrip_preserves_isomorphism_across_barlines() {
        let mut orig = MusicalSet::new();
        orig.add_note(EventNote::new(60, "Piano", Rational::ZERO, Rational::new(1, 2).unwrap(), 80));
        orig.add_note(EventNote::new(67, "Piano", Rational::new(3, 4).unwrap(), Rational::new(3, 4).unwrap(), 96));
        orig.add_note(EventNote::new(36, "Piano", Rational::ZERO, Rational::ONE, 70));

        let encoded = Wsnl::encode(&orig).expect("encode wsnl");
        let decoded = Wsnl::decode(&encoded).expect("decode wsnl");

        let o_vec: Vec<EventNote> = orig.norm_song().into_iter().cloned().collect();
        let d_vec: Vec<EventNote> = decoded.norm_song().into_iter().cloned().collect();
        assert_eq!(o_vec.len(), d_vec.len());
        for (a, b) in o_vec.iter().zip(d_vec.iter()) {
            assert_eq!(a.pitch, b.pitch);
            assert_eq!(a.onset, b.onset);
            assert_eq!(a.duration, b.duration);
        }
        assert!(is_musically_isomorphic(
            &compute_invariants(&o_vec, Some(&orig), 5),
            &compute_invariants(&d_vec, Some(&decoded), 5)
        ));
    }
}
