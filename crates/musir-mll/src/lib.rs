pub mod ast;
pub mod hungarian;
pub mod parser;

use std::collections::{BTreeMap, BTreeSet};

use ast::{DurSpec, MllEncodeConfig, MllProgram, MllStmt, PitchSpec};
use musir_core::{
    format_abs_pitch, DiagCode, Diagnostic, EventNote, Instrument, MusicalLanguage, MusicalSet,
    Rational, ValidationReport,
};

pub struct Mll;

#[derive(Debug, Clone)]
struct VoiceRuntime {
    time: Rational,
    last_pitch: Option<i32>,
    last_dur: Option<Rational>,
    max_end: Rational,
    spans: BTreeMap<Rational, Rational>,
}

impl Default for VoiceRuntime {
    fn default() -> Self {
        Self {
            time: Rational::ZERO,
            last_pitch: None,
            last_dur: None,
            max_end: Rational::ZERO,
            spans: BTreeMap::new(),
        }
    }
}

pub fn decode_with_report(
    program: &MllProgram,
) -> (Result<MusicalSet, Vec<Diagnostic>>, ValidationReport) {
    let mut report = ValidationReport::default();
    let mut m_set = MusicalSet::new();
    m_set.instruments.clear();

    if let Some(bpm) = program.bpm {
        m_set.tempo_bpm = bpm;
    }

    let inst_name = program
        .instrument
        .clone()
        .unwrap_or_else(|| "Piano".to_string());
    let inst = match inst_name.to_ascii_lowercase().as_str() {
        "piano" => Instrument::piano(),
        "guitar" => Instrument::guitar(),
        "harp" => Instrument::harp(),
        "organ" | "organchurch" => Instrument::organ_church(),
        "organrock" => Instrument::organ_rock(),
        _ => Instrument::generic_midi(inst_name.clone(), 0),
    };
    let resolved_name = inst.name.clone();
    m_set.register_instrument(inst);

    let default_ref_pitch = 60;
    let default_ref_dur = Rational::new(1, 4).expect("valid");
    let default_vel: u8 = 80;

    let mut voices: BTreeMap<usize, VoiceRuntime> = BTreeMap::new();
    let mut sync_nodes: BTreeMap<String, Rational> = BTreeMap::new();
    let mut last_active_voice: Option<usize> = None;
    let mut pending_node_time: Option<Rational> = None;

    for stmt in &program.statements {
        match stmt {
            MllStmt::NodeDecl { name, .. } => {
                let t = last_active_voice
                    .and_then(|v| voices.get(&v))
                    .map_or(Rational::ZERO, |vr| vr.time);
                sync_nodes.insert(name.clone(), t);
                pending_node_time = Some(t);
            }
            MllStmt::SingleNote {
                voice_id,
                pitch,
                duration,
                velocity,
                line,
            } => {
                let Some(vid) = voice_id.or(last_active_voice) else {
                    report.push(Diagnostic::new(
                        DiagCode::EM004,
                        format!("line {line}"),
                        "Implicit voice continuation used before any voice was declared.",
                    ));
                    continue;
                };
                let vr = voices.entry(vid).or_default();
                let onset = vr.time;
                process_voice_event(
                    &mut m_set,
                    &resolved_name,
                    vid,
                    vr,
                    onset,
                    &[*pitch],
                    *duration,
                    velocity.unwrap_or(default_vel),
                    default_ref_pitch,
                    default_ref_dur,
                    *line,
                    &mut report,
                );
                last_active_voice = Some(vid);
                pending_node_time = None;
            }
            MllStmt::GotoNote {
                node,
                voice_id,
                pitch,
                duration,
                velocity,
                line,
            } => {
                let Some(&node_t) = sync_nodes.get(node) else {
                    report.push(Diagnostic::new(
                        DiagCode::EM001,
                        format!("line {line}"),
                        format!("Node '@{node}' used before declaration."),
                    ));
                    continue;
                };
                let vr = voices.entry(*voice_id).or_default();
                process_voice_event(
                    &mut m_set,
                    &resolved_name,
                    *voice_id,
                    vr,
                    node_t,
                    &[*pitch],
                    *duration,
                    velocity.unwrap_or(default_vel),
                    default_ref_pitch,
                    default_ref_dur,
                    *line,
                    &mut report,
                );
                last_active_voice = Some(*voice_id);
                pending_node_time = None;
            }
            MllStmt::Branch { node, items, line } => {
                let anchor_t = if let Some(n_name) = node {
                    if let Some(&existing_t) = sync_nodes.get(n_name) {
                        existing_t
                    } else {
                        let t = last_active_voice
                            .and_then(|v| voices.get(&v))
                            .map_or(Rational::ZERO, |vr| vr.time);
                        sync_nodes.insert(n_name.clone(), t);
                        t
                    }
                } else if let Some(pt) = pending_node_time {
                    pt
                } else {
                    last_active_voice
                        .and_then(|v| voices.get(&v))
                        .map_or(Rational::ZERO, |vr| vr.time)
                };

                for item in items {
                    let vr = voices.entry(item.voice_id).or_default();
                    process_voice_event(
                        &mut m_set,
                        &resolved_name,
                        item.voice_id,
                        vr,
                        anchor_t,
                        &item.pitches,
                        item.duration,
                        item.velocity.unwrap_or(default_vel),
                        default_ref_pitch,
                        default_ref_dur,
                        *line,
                        &mut report,
                    );
                    last_active_voice = Some(item.voice_id);
                }
                pending_node_time = None;
            }
        }
    }

    if !report.is_valid() {
        let errs = report
            .diagnostics
            .iter()
            .filter(|d| d.is_error())
            .cloned()
            .collect();
        return (Err(errs), report);
    }

    (Ok(m_set), report)
}

#[allow(clippy::too_many_arguments)]
fn process_voice_event(
    m_set: &mut MusicalSet,
    inst_name: &str,
    voice_id: usize,
    vr: &mut VoiceRuntime,
    onset: Rational,
    pitches: &[PitchSpec],
    dur_spec: Option<DurSpec>,
    velocity: u8,
    default_ref_pitch: i32,
    default_ref_dur: Rational,
    line: usize,
    report: &mut ValidationReport,
) {
    let dur = match dur_spec {
        Some(DurSpec::Abs(r)) => r,
        Some(DurSpec::Scale(k)) => vr.last_dur.unwrap_or(default_ref_dur) * k,
        None => vr.last_dur.unwrap_or(default_ref_dur),
    };
    let end = onset + dur;

    let is_rest = pitches.len() == 1 && matches!(pitches[0], PitchSpec::Rest);
    if !is_rest {
        let overlaps = if vr.spans.is_empty() || onset >= vr.max_end {
            false
        } else {
            let prev_ov = vr
                .spans
                .range(..=onset)
                .next_back()
                .is_some_and(|(_, e)| *e > onset);
            let next_ov = vr
                .spans
                .range(onset..)
                .next()
                .is_some_and(|(s, _)| *s < end);
            prev_ov || next_ov
        };
        if overlaps {
            report.push(Diagnostic::new(
                DiagCode::EM005,
                format!("line {line}, voice {voice_id}"),
                format!(
                    "Overlapping note in voice {voice_id} at onset {onset} (duration {dur})."
                ),
            ));
        }

        let mut new_last_pitch = vr.last_pitch;
        for &ps in pitches {
            let p = match ps {
                PitchSpec::Abs(abs_p) => abs_p,
                PitchSpec::Rel(delta) => vr.last_pitch.unwrap_or(default_ref_pitch) + delta,
                PitchSpec::Rest => continue,
            };
            if let Some(prev_p) = vr.last_pitch {
                let leap = (p - prev_p).abs();
                if leap > 12 {
                    report.push(Diagnostic::new(
                        DiagCode::WM001,
                        format!("line {line}, voice {voice_id}"),
                        format!("Large melodic leap (d_p={leap} semitones) in voice {voice_id}."),
                    ));
                }
            }
            m_set
                .notes
                .push(EventNote::new(p, inst_name.to_string(), onset, dur, velocity));
            new_last_pitch = Some(p);
        }
        vr.last_pitch = new_last_pitch;
        vr.spans
            .entry(onset)
            .and_modify(|e| *e = (*e).max(end))
            .or_insert(end);
        if end > vr.max_end {
            vr.max_end = end;
        }
    }

    vr.time = end;
    vr.last_dur = Some(dur);
}

#[derive(Debug, Clone)]
struct VoiceEncoderState {
    end_time: Rational,
    last_pitch: i32,
    last_velocity: u8,
    ev_vec: Vec<EventNote>,
}

fn assignment_cost(ev: &EventNote, voice: &VoiceEncoderState, cfg: &MllEncodeConfig) -> f64 {
    if voice.end_time > ev.onset {
        return 1e9;
    }
    let gap = (ev.onset - voice.end_time).to_f64();
    let dt = (gap / cfg.t_max_beats).min(10.0);
    let dp = f64::from((ev.pitch - voice.last_pitch).abs()) / cfg.p_max_semitones;
    let dv = f64::from((i16::from(ev.velocity) - i16::from(voice.last_velocity)).abs()) / 127.0;
    let dk = if cfg.is_keyboard { dp } else { 0.0 };
    let (l1, l2, l3, l4) = cfg.preset.weights();
    l1 * dt + l2 * dp + l3 * dv + l4 * dk
}

pub fn encode_mll_with_config(
    m_set: &MusicalSet,
    cfg: &MllEncodeConfig,
) -> Result<String, Vec<Diagnostic>> {
    use std::fmt::Write;

    let ordered = m_set.norm_song();
    if ordered.is_empty() {
        return Ok(String::from("// Empty MLL composition\n"));
    }

    let mut blocks: Vec<Vec<&EventNote>> = Vec::new();
    for ev in ordered {
        if let Some(last) = blocks.last_mut() {
            if last[0].onset == ev.onset {
                last.push(ev);
                continue;
            }
        }
        blocks.push(vec![ev]);
    }

    let mut voices: Vec<VoiceEncoderState> = Vec::new();
    let mut block_assignments: Vec<(Rational, Vec<(usize, &EventNote)>)> =
        Vec::with_capacity(blocks.len());

    for block in blocks {
        let block_onset = block[0].onset;
        if block.len() == 1 {
            let ev = block[0];
            let mut best_v: Option<(usize, f64)> = None;
            for (v_idx, vs) in voices.iter().enumerate() {
                if vs.end_time <= ev.onset {
                    let c = assignment_cost(ev, vs, cfg);
                    if best_v.is_none_or(|(_, bc)| c < bc) {
                        best_v = Some((v_idx, c));
                    }
                }
            }
            let chosen = if let Some((v_idx, _)) = best_v {
                v_idx
            } else {
                voices.push(VoiceEncoderState {
                    end_time: Rational::ZERO,
                    last_pitch: ev.pitch,
                    last_velocity: ev.velocity,
                    ev_vec: Vec::new(),
                });
                voices.len() - 1
            };
            voices[chosen].end_time = ev.end_time();
            voices[chosen].last_pitch = ev.pitch;
            voices[chosen].last_velocity = ev.velocity;
            voices[chosen].ev_vec.push(ev.clone());
            block_assignments.push((block_onset, vec![(chosen, ev)]));
        } else {
            let free_voices: Vec<usize> = voices
                .iter()
                .enumerate()
                .filter(|(_, vs)| vs.end_time <= block_onset)
                .map(|(idx, _)| idx)
                .collect();

            let d = block.len();
            let extra_needed = d.saturating_sub(free_voices.len());
            let total_cols = free_voices.len() + extra_needed;
            let fresh_cost = 1.5;

            let mut cost_mat = vec![vec![0.0; total_cols]; d];
            for (row, &ev) in block.iter().enumerate() {
                for (col, &v_idx) in free_voices.iter().enumerate() {
                    cost_mat[row][col] = assignment_cost(ev, &voices[v_idx], cfg);
                }
                cost_mat[row][free_voices.len()..total_cols].fill(fresh_cost);
            }

            let matching = hungarian::solve_min_assignment(&cost_mat);
            let mut assigned_pairs = Vec::with_capacity(d);
            let mut extra_map: BTreeMap<usize, usize> = BTreeMap::new();

            for (row, &col) in matching.iter().enumerate() {
                let ev = block[row];
                let v_idx = if col < free_voices.len() {
                    free_voices[col]
                } else if let Some(&existing_new) = extra_map.get(&col) {
                    existing_new
                } else {
                    voices.push(VoiceEncoderState {
                        end_time: Rational::ZERO,
                        last_pitch: ev.pitch,
                        last_velocity: ev.velocity,
                        ev_vec: Vec::new(),
                    });
                    let new_id = voices.len() - 1;
                    extra_map.insert(col, new_id);
                    new_id
                };
                voices[v_idx].end_time = ev.end_time();
                voices[v_idx].last_pitch = ev.pitch;
                voices[v_idx].last_velocity = ev.velocity;
                voices[v_idx].ev_vec.push(ev.clone());
                assigned_pairs.push((v_idx, ev));
            }
            assigned_pairs.sort_by_key(|&(v, _)| v);
            block_assignments.push((block_onset, assigned_pairs));
        }
    }

    let poly_onsets: BTreeSet<Rational> = block_assignments
        .iter()
        .filter(|(_, pairs)| pairs.len() > 1)
        .map(|(t, _)| *t)
        .collect();

    let mut out = String::new();
    let inst_name = m_set
        .notes
        .first()
        .map_or("Piano", |ev| ev.instrument.as_str());

    if cfg.relative {
        let _ = writeln!(out, "// MusIR MLL_rel (Invariant Language, preset={:?})", cfg.preset);
        let _ = writeln!(out, "MODE REL;");
    } else {
        let _ = writeln!(out, "// MusIR MLL_abs (Hyper-Invariant Language, preset={:?})", cfg.preset);
        let _ = writeln!(out, "BPM {};", m_set.tempo_bpm);
        let _ = writeln!(out, "INSTRUMENT {inst_name};");
    }

    let global_ref_pitch = block_assignments
        .first()
        .and_then(|(_, pairs)| pairs.first())
        .map(|(_, ev)| ev.pitch);
    let global_ref_dur = block_assignments
        .first()
        .and_then(|(_, pairs)| pairs.first())
        .map(|(_, ev)| ev.duration);

    let mut v_cursors = vec![Rational::ZERO; voices.len()];
    let mut v_last_pitch: Vec<Option<i32>> = vec![None; voices.len()];
    let mut v_last_dur: Vec<Option<Rational>> = vec![None; voices.len()];
    let mut declared_nodes: BTreeMap<Rational, String> = BTreeMap::new();
    let mut node_counter = 0usize;

    if poly_onsets.contains(&Rational::ZERO) {
        node_counter += 1;
        let name = format!("N{node_counter}");
        let _ = writeln!(out, "@{name}");
        declared_nodes.insert(Rational::ZERO, name);
    }

    for (block_onset, mut pairs) in block_assignments {
        for &(v_idx, _) in &pairs {
            if block_onset > v_cursors[v_idx] {
                let gap = block_onset - v_cursors[v_idx];
                let gap_str = format_dur(gap, v_last_dur[v_idx], global_ref_dur, cfg.relative);
                let _ = writeln!(out, "{}: rest: {}", v_idx + 1, gap_str);
                v_cursors[v_idx] = block_onset;
                v_last_dur[v_idx] = Some(gap);
                if poly_onsets.contains(&block_onset) && !declared_nodes.contains_key(&block_onset)
                {
                    node_counter += 1;
                    let name = format!("N{node_counter}");
                    let _ = writeln!(out, "@{name}");
                    declared_nodes.insert(block_onset, name);
                }
            }
        }

        if pairs.len() > 1 && declared_nodes.contains_key(&block_onset) {
            if let Some(pos) = pairs.iter().position(|&(_, ev)| {
                let et = ev.end_time();
                poly_onsets.contains(&et) && !declared_nodes.contains_key(&et)
            }) {
                let last_idx = pairs.len() - 1;
                pairs.swap(pos, last_idx);
            }

            let node_name = declared_nodes.get(&block_onset).expect("checked").clone();
            let _ = write!(out, "@{node_name}: ");
            for (k, &(v_idx, ev)) in pairs.iter().enumerate() {
                if k > 0 {
                    out.push_str(", ");
                }
                let p_str = format_pitch(ev.pitch, v_last_pitch[v_idx], global_ref_pitch, cfg.relative);
                let d_str = format_dur(ev.duration, v_last_dur[v_idx], global_ref_dur, cfg.relative);
                if !cfg.relative && ev.velocity != 80 {
                    let _ = write!(out, "{}({}:{} [{}])", v_idx + 1, p_str, d_str, ev.velocity);
                } else {
                    let _ = write!(out, "{}({}:{})", v_idx + 1, p_str, d_str);
                }
                v_cursors[v_idx] = ev.end_time();
                v_last_pitch[v_idx] = Some(ev.pitch);
                v_last_dur[v_idx] = Some(ev.duration);
            }
            out.push('\n');

            if let Some(&(last_v, _)) = pairs.last() {
                let last_end = v_cursors[last_v];
                if poly_onsets.contains(&last_end) && !declared_nodes.contains_key(&last_end) {
                    node_counter += 1;
                    let name = format!("N{node_counter}");
                    let _ = writeln!(out, "@{name}");
                    declared_nodes.insert(last_end, name);
                }
            }
        } else {
            for &(v_idx, ev) in &pairs {
                let p_str = format_pitch(ev.pitch, v_last_pitch[v_idx], global_ref_pitch, cfg.relative);
                let d_str = format_dur(ev.duration, v_last_dur[v_idx], global_ref_dur, cfg.relative);
                if !cfg.relative && ev.velocity != 80 {
                    let _ = writeln!(out, "{}: {}: {} [{}]", v_idx + 1, p_str, d_str, ev.velocity);
                } else {
                    let _ = writeln!(out, "{}: {}: {}", v_idx + 1, p_str, d_str);
                }
                let end_t = ev.end_time();
                v_cursors[v_idx] = end_t;
                v_last_pitch[v_idx] = Some(ev.pitch);
                v_last_dur[v_idx] = Some(ev.duration);

                if poly_onsets.contains(&end_t) && !declared_nodes.contains_key(&end_t) {
                    node_counter += 1;
                    let name = format!("N{node_counter}");
                    let _ = writeln!(out, "@{name}");
                    declared_nodes.insert(end_t, name);
                }
            }
        }
    }

    Ok(out)
}

fn format_pitch(
    pitch: i32,
    last_pitch: Option<i32>,
    global_ref_pitch: Option<i32>,
    relative: bool,
) -> String {
    if relative {
        let base = last_pitch.or(global_ref_pitch).unwrap_or(pitch);
        let diff = pitch - base;
        if diff >= 0 {
            format!("+{diff}")
        } else {
            format!("{diff}")
        }
    } else {
        format_abs_pitch(pitch)
    }
}

fn format_dur(
    dur: Rational,
    last_dur: Option<Rational>,
    global_ref_dur: Option<Rational>,
    relative: bool,
) -> String {
    if relative {
        let base = last_dur.or(global_ref_dur).unwrap_or(dur);
        format!("*{}", dur / base)
    } else {
        dur.to_string()
    }
}

impl MusicalLanguage for Mll {
    const NAME: &'static str = "MLL";
    type Program = MllProgram;

    fn decode(source: &str) -> Result<MusicalSet, Vec<Diagnostic>> {
        let prog = parser::parse_mll(source)?;
        let (res, _) = decode_with_report(&prog);
        res
    }

    fn encode(m_set: &MusicalSet) -> Result<String, Vec<Diagnostic>> {
        encode_mll_with_config(m_set, &MllEncodeConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ast::VoicePreset;
    use musir_core::{compute_invariants, is_musically_isomorphic};

    #[test]
    fn mll_fugue_exposition_from_chapter_4_7_7_5() {
        let src = r#"
        @A: 1(C5:1/4), 2(rest:1/4), 3(rest:1/4)
        1: D5:1/4
        1: E5:1/4
        1: F5:1/4
        @B: 2(C5:1/4)
        1: G5:1/4
        1: A5:1/4
        2: D5:1/4
        2: E5:1/4
        @C: 3(C4:1/4)
        1: B5:1/2
        2: F5:1/4
        2: G5:1/4
        3: D4:1/4
        3: E4:1/4
        "#;
        let m_set = Mll::decode(src).expect("valid fugue exposition");
        assert_eq!(m_set.notes.len(), 15);
        let c5_at_1 = m_set
            .notes
            .iter()
            .find(|ev| ev.pitch == 72 && ev.onset == Rational::ONE);
        assert!(c5_at_1.is_some());
    }

    #[test]
    fn mll_rel_is_strictly_invariant_under_transposition_and_tempo_scaling() {
        let mut orig = MusicalSet::new();
        let q = Rational::new(1, 4).unwrap();
        let e = Rational::new(1, 8).unwrap();
        orig.add_note(EventNote::new(60, "Piano", Rational::ZERO, q, 80));
        orig.add_note(EventNote::new(64, "Piano", q, e, 80));
        orig.add_note(EventNote::new(67, "Piano", q + e, q, 80));

        let transposed = orig.transpose_uniform(5);
        let scaled = orig.scale_tempo(Rational::from_int(2)).unwrap();

        let cfg = MllEncodeConfig {
            relative: true,
            ..MllEncodeConfig::default()
        };
        let s0 = encode_mll_with_config(&orig, &cfg).expect("enc orig");
        let s_tr = encode_mll_with_config(&transposed, &cfg).expect("enc tr");
        let s_sc = encode_mll_with_config(&scaled, &cfg).expect("enc sc");

        assert_eq!(s0, s_tr);
        assert_eq!(s0, s_sc);

        let dec = Mll::decode(&s0).expect("decode rel");
        let n0: Vec<EventNote> = orig.norm_song().into_iter().cloned().collect();
        let n1: Vec<EventNote> = dec.norm_song().into_iter().cloned().collect();
        assert!(is_musically_isomorphic(
            &compute_invariants(&n0, Some(&orig), 5),
            &compute_invariants(&n1, Some(&dec), 5)
        ));
    }

    #[test]
    fn mll_hungarian_polyphonic_roundtrip_and_diagnostics() {
        let mut orig = MusicalSet::new();
        let q = Rational::new(1, 4).unwrap();
        orig.add_note(EventNote::new(48, "Piano", Rational::ZERO, q, 70));
        orig.add_note(EventNote::new(60, "Piano", Rational::ZERO, q, 80));
        orig.add_note(EventNote::new(64, "Piano", Rational::ZERO, q, 90));
        orig.add_note(EventNote::new(50, "Piano", q, q, 72));
        orig.add_note(EventNote::new(62, "Piano", q, q, 82));
        orig.add_note(EventNote::new(67, "Piano", q, q, 94));

        for preset in [VoicePreset::Baroque, VoicePreset::Classical, VoicePreset::Romantic] {
            let cfg = MllEncodeConfig {
                preset,
                ..MllEncodeConfig::default()
            };
            let encoded = encode_mll_with_config(&orig, &cfg).expect("encode mll");
            let decoded = Mll::decode(&encoded).expect("decode mll");

            let n0: Vec<EventNote> = orig.norm_song().into_iter().cloned().collect();
            let n1: Vec<EventNote> = decoded.norm_song().into_iter().cloned().collect();
            assert_eq!(n0.len(), n1.len());
            assert!(is_musically_isomorphic(
                &compute_invariants(&n0, Some(&orig), 5),
                &compute_invariants(&n1, Some(&decoded), 5)
            ));
        }

        let bad = "@Start\n1: C4: 1/2\n@Start: 1: C6: 1/4\n@Ghost: 2: D4: 1/4\n";
        let prog = parser::parse_mll(bad).expect("parse ok");
        let (_, rep) = decode_with_report(&prog);
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::EM005));
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::WM001));
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::EM001));
    }
}
