pub mod ast;
pub mod parser;

use std::collections::{BTreeMap, BTreeSet};

use ast::{Cell, SbmlProgram, SparseBlockTensor};
use musir_core::{
    format_abs_pitch, DiagCode, Diagnostic, EventNote, Instrument, MusicalLanguage, MusicalSet,
    Rational, ValidationReport,
};

pub struct SbmlLde;

fn resolve_instrument(name: &str) -> Instrument {
    match name.to_ascii_lowercase().as_str() {
        "piano" => Instrument::piano(),
        "guitar" => Instrument::guitar(),
        "harp" => Instrument::harp(),
        "organ" | "organchurch" => Instrument::organ_church(),
        "organrock" => Instrument::organ_rock(),
        _ => Instrument::generic_midi(name.to_string(), 0),
    }
}

/// Complete static semantic validator for SBML-LDE (E-S001..E-S008, Table 5).
pub fn validate_sbml(program: &SbmlProgram) -> ValidationReport {
    let mut report = ValidationReport::default();

    for inst in &program.instruments {
        let inst_meta = resolve_instrument(&inst.name);
        let enforce_release = program.release_separation && !inst_meta.instant_reattack;

        let expected_rows = inst.blocks.first().map(|b| b.rows.len());

        // Per-key state across blocks:
        // expected_next: Option<u32> -> if Some(rem), next column MUST be (rem, 0)
        // need_release_gap: bool -> previous column ended a note (rem == 1), so next must be Silent if enforce_release
        let mut expected_next: BTreeMap<i32, u32> = BTreeMap::new();
        let mut need_release_gap: BTreeSet<i32> = BTreeSet::new();

        for (b_pos, block) in inst.blocks.iter().enumerate() {
            let expected_block_num = (b_pos as u32) + 1;
            if block.index != expected_block_num {
                report.push(Diagnostic::new(
                    DiagCode::ES007,
                    format!("{}/block#{}", inst.name, block.index),
                    format!(
                        "Non-consecutive block index #{}; expected #{expected_block_num}.",
                        block.index
                    ),
                ));
            }

            if let Some(exp_r) = expected_rows {
                if block.rows.len() != exp_r {
                    report.push(Diagnostic::new(
                        DiagCode::ES005,
                        format!("{}/block#{}", inst.name, block.index),
                        format!(
                            "Row count mismatch in instrument {} at block #{}: expected {exp_r}, found {}.",
                            inst.name,
                            block.index,
                            block.rows.len()
                        ),
                    ));
                }
            }

            for row in &block.rows {
                let row_loc = format!("{}/block#{}/{}", inst.name, block.index, row.key_label);
                if row.cells.len() != program.block_width {
                    report.push(Diagnostic::new(
                        DiagCode::ES006,
                        &row_loc,
                        format!(
                            "Column count mismatch in block #{}, row {}: expected {}, found {}.",
                            block.index,
                            row.key_label,
                            program.block_width,
                            row.cells.len()
                        ),
                    ));
                }

                let Some(pitch) = row.pitch else {
                    continue;
                };

                for (c_idx, &cell) in row.cells.iter().enumerate() {
                    let col_1 = c_idx + 1;
                    let cell_loc = format!("{row_loc}/col{col_1}");
                    let exp_rem = expected_next.get(&pitch).copied();

                    match cell {
                        Cell::Silent => {
                            if let Some(rem) = exp_rem {
                                report.push(Diagnostic::new(
                                    DiagCode::ES001,
                                    &cell_loc,
                                    format!(
                                        "Countdown broken at block #{}, row {}, col {col_1}: expected ({rem},0), found [].",
                                        block.index, row.key_label
                                    ),
                                ));
                                expected_next.remove(&pitch);
                            }
                            need_release_gap.remove(&pitch);
                        }
                        Cell::Active {
                            remaining,
                            is_attack: true,
                            velocity,
                        } => {
                            if velocity > 127 {
                                report.push(Diagnostic::new(
                                    DiagCode::EG005,
                                    &cell_loc,
                                    format!("Velocity {velocity} outside [0, 127]."),
                                ));
                            }
                            if exp_rem.is_some() {
                                report.push(Diagnostic::new(
                                    DiagCode::ES002,
                                    &cell_loc,
                                    format!(
                                        "Double attack on active key {} at block #{}, col {col_1}.",
                                        row.key_label, block.index
                                    ),
                                ));
                            } else if enforce_release && need_release_gap.contains(&pitch) {
                                report.push(Diagnostic::new(
                                    DiagCode::ES004,
                                    &cell_loc,
                                    format!(
                                        "Insufficient release gap on key {} at block #{}, col {col_1}.",
                                        row.key_label, block.index
                                    ),
                                ));
                            }
                            need_release_gap.remove(&pitch);
                            if remaining > 1 {
                                expected_next.insert(pitch, remaining - 1);
                            } else {
                                expected_next.remove(&pitch);
                                need_release_gap.insert(pitch);
                            }
                        }
                        Cell::Active {
                            remaining,
                            is_attack: false,
                            ..
                        } => match exp_rem {
                            None => {
                                report.push(Diagnostic::new(
                                    DiagCode::ES003,
                                    &cell_loc,
                                    format!(
                                        "Spurious sustain on silent key {} at block #{}, col {col_1}.",
                                        row.key_label, block.index
                                    ),
                                ));
                            }
                            Some(exp) => {
                                if remaining != exp {
                                    report.push(Diagnostic::new(
                                        DiagCode::ES001,
                                        &cell_loc,
                                        format!(
                                            "Countdown broken at block #{}, row {}, col {col_1}: expected ({exp},0), found ({remaining},0).",
                                            block.index, row.key_label
                                        ),
                                    ));
                                }
                                if remaining > 1 {
                                    expected_next.insert(pitch, remaining - 1);
                                } else {
                                    expected_next.remove(&pitch);
                                    need_release_gap.insert(pitch);
                                }
                            }
                        },
                    }
                }
            }
        }

        // Any dangling countdown at end of last block -> E-S001
        for (pitch, rem) in expected_next {
            report.push(Diagnostic::new(
                DiagCode::ES001,
                format!("{}/EOF/{}", inst.name, format_abs_pitch(pitch)),
                format!(
                    "Truncated note countdown at end of {}: expected ({rem},0) in a subsequent block.",
                    inst.name
                ),
            ));
        }
    }

    report
}

/// Build the 4D sparse tensor with O(1) block indexing (Section 4.6.5).
pub fn build_sparse_tensor(program: &SbmlProgram) -> SparseBlockTensor {
    let mut instrument_names = Vec::with_capacity(program.instruments.len());
    let mut blocks: BTreeMap<(usize, u32), BTreeMap<(i32, usize), Cell>> = BTreeMap::new();
    let mut max_blocks = 0usize;

    for (d, inst) in program.instruments.iter().enumerate() {
        instrument_names.push(inst.name.clone());
        max_blocks = max_blocks.max(inst.blocks.len());
        for block in &inst.blocks {
            let mut active_map = BTreeMap::new();
            for row in &block.rows {
                let Some(pitch) = row.pitch else { continue };
                for (c_idx, &cell) in row.cells.iter().enumerate() {
                    if !matches!(cell, Cell::Silent) {
                        active_map.insert((pitch, c_idx + 1), cell);
                    }
                }
            }
            if !active_map.is_empty() {
                blocks.insert((d, block.index), active_map);
            }
        }
    }

    SparseBlockTensor {
        quantum: program.quantum,
        block_width: program.block_width,
        num_blocks: max_blocks,
        bpm: program.bpm.unwrap_or_else(|| Rational::from_int(120)),
        instrument_names,
        blocks,
    }
}

/// Formal Decoding Algorithm Dec_SBML (Section 4.6.9).
pub fn decode_program(program: &SbmlProgram) -> Result<MusicalSet, Vec<Diagnostic>> {
    let report = validate_sbml(program);
    if !report.is_valid() {
        return Err(report
            .diagnostics
            .into_iter()
            .filter(Diagnostic::is_error)
            .collect());
    }

    let tensor = build_sparse_tensor(program);
    let mut set = MusicalSet::new();
    set.instruments.clear();
    set.tempo_bpm = tensor.bpm;

    for (d, inst_name) in tensor.instrument_names.iter().enumerate() {
        let inst = resolve_instrument(inst_name);
        set.register_instrument(inst);

        for b in 1..=(tensor.num_blocks as u32) {
            let Some(active_cells) = tensor.get_block(d, b) else {
                continue;
            };
            let block_offset = (i64::from(b - 1)) * (tensor.block_width as i64);
            for (&(pitch, col_1), &cell) in active_cells {
                if let Cell::Active {
                    remaining,
                    is_attack: true,
                    velocity,
                } = cell
                {
                    let q_start = block_offset + ((col_1 - 1) as i64);
                    let onset = Rational::from_int(q_start) * tensor.quantum;
                    let dur = Rational::from_int(i64::from(remaining)) * tensor.quantum;
                    set.notes
                        .push(EventNote::new(pitch, inst_name.clone(), onset, dur, velocity));
                }
            }
        }
    }

    if set.instruments.is_empty() {
        set.register_instrument(Instrument::piano());
    }
    Ok(set)
}

/// Formal Encoding Algorithm Enc_SBML (Section 4.12.2).
pub fn encode_sbml(set: &MusicalSet) -> Result<String, Vec<Diagnostic>> {
    use std::fmt::Write;

    let min_quantum = Rational::new(1, 128).expect("valid");
    let raw_gcd = set
        .time_quantum()
        .unwrap_or_else(|| Rational::new(1, 4).expect("valid"));

    // Ensure quantum divides 1 whole note so block_width is exact per measure
    let aligned_gcd = Rational::gcd_slice(&[raw_gcd, Rational::ONE]).unwrap_or(raw_gcd);

    // Remark 4.6.1: shortest note spans at least 2 quanta when within 1/128 resolution
    let half_gcd = aligned_gcd * Rational::new(1, 2).expect("valid");
    let quantum = if half_gcd >= min_quantum {
        half_gcd
    } else if aligned_gcd >= min_quantum {
        aligned_gcd
    } else {
        min_quantum
    };

    let block_width = ((Rational::ONE / quantum).to_f64().round() as usize).max(1);
    let block_dur = quantum * Rational::from_int(block_width as i64);

    // Group notes by instrument
    let mut by_inst: BTreeMap<String, Vec<&EventNote>> = BTreeMap::new();
    for n in &set.notes {
        by_inst.entry(n.instrument.clone()).or_default().push(n);
    }

    // Detect if any non-instant-reattack instrument has touching consecutive notes on same pitch
    let mut needs_legato_override = false;
    for (inst_name, notes) in &by_inst {
        let inst_meta = set
            .instruments
            .get(inst_name)
            .cloned()
            .unwrap_or_else(|| resolve_instrument(inst_name));
        if inst_meta.instant_reattack {
            continue;
        }
        let mut by_pitch: BTreeMap<i32, Vec<(i64, i64)>> = BTreeMap::new();
        for n in notes {
            let s = (n.onset / quantum).to_f64().round() as i64;
            let len = ((n.duration / quantum).to_f64().round() as i64).max(1);
            by_pitch.entry(n.pitch).or_default().push((s, s + len));
        }
        for mut spans in by_pitch.into_values() {
            spans.sort_unstable();
            if spans.windows(2).any(|w| w[0].1 >= w[1].0) {
                needs_legato_override = true;
                break;
            }
        }
    }

    let total_end = set
        .notes
        .iter()
        .map(EventNote::end_time)
        .max()
        .unwrap_or(block_dur);
    let num_blocks = ((total_end / block_dur).to_f64().ceil() as usize).max(1);

    let mut out = String::new();
    let _ = writeln!(out, "TEMPO {quantum};");
    let _ = writeln!(out, "BLOCK_WIDTH {block_width};");
    let _ = writeln!(out, "BPM {};", set.tempo_bpm);
    if needs_legato_override {
        let _ = writeln!(out, "RELEASE_SEPARATION OFF;");
    }

    for (inst_name, notes) in by_inst {
        let active_pitches: Vec<i32> = notes
            .iter()
            .map(|n| n.pitch)
            .collect::<BTreeSet<i32>>()
            .into_iter()
            .collect();

        // Populate sparse grid: (block_0based, pitch, col_0based) -> Cell
        let mut grid: BTreeMap<(usize, i32, usize), Cell> = BTreeMap::new();
        let mut inst_max_block = num_blocks;

        for n in notes {
            let q_start = ((n.onset / quantum).to_f64().round() as i64).max(0) as usize;
            let q_len = ((n.duration / quantum).to_f64().round() as i64).max(1) as usize;
            for k in 0..q_len {
                let q_abs = q_start + k;
                let b_idx = q_abs / block_width;
                let c_idx = q_abs % block_width;
                inst_max_block = inst_max_block.max(b_idx + 1);
                let rem = (q_len - k) as u32;
                grid.insert(
                    (b_idx, n.pitch, c_idx),
                    Cell::Active {
                        remaining: rem,
                        is_attack: k == 0,
                        velocity: n.velocity,
                    },
                );
            }
        }

        let _ = writeln!(out, "\nINSTRUMENT {inst_name} {{");
        for b_idx in 0..inst_max_block {
            let _ = writeln!(out, "  BLOCK #{} {{", b_idx + 1);
            for &pitch in &active_pitches {
                let label = format_abs_pitch(pitch);
                let _ = write!(out, "    {label}: ");
                for c_idx in 0..block_width {
                    if c_idx > 0 {
                        out.push_str(", ");
                    }
                    match grid.get(&(b_idx, pitch, c_idx)).copied().unwrap_or(Cell::Silent) {
                        Cell::Silent => out.push_str("[]"),
                        Cell::Active {
                            remaining,
                            is_attack,
                            velocity,
                        } => {
                            let flag = u8::from(is_attack);
                            if is_attack && velocity != 80 {
                                let _ = write!(out, "({remaining},{flag})[{velocity}]");
                            } else {
                                let _ = write!(out, "({remaining},{flag})");
                            }
                        }
                    }
                }
                out.push_str(";\n");
            }
            out.push_str("  }\n");
        }
        out.push_str("}\n");
    }

    Ok(out)
}

impl MusicalLanguage for SbmlLde {
    const NAME: &'static str = "SBML-LDE";
    type Program = SbmlProgram;

    fn decode(source: &str) -> Result<MusicalSet, Vec<Diagnostic>> {
        let prog = parser::parse_sbml(source)?;
        decode_program(&prog)
    }

    fn encode(set: &MusicalSet) -> Result<String, Vec<Diagnostic>> {
        encode_sbml(set)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musir_core::{compute_invariants, is_musically_isomorphic};

    #[test]
    fn sbml_cross_block_countdown_and_random_access() {
        let src = r#"
        TEMPO 1/4;
        BLOCK_WIDTH 4;
        INSTRUMENT Piano {
          BLOCK #1 {
            C4: [], [], (4,1)[96], (3,0);
            E4: (2,1), (1,0), [], [];
          }
          BLOCK #2 {
            C4: (2,0), (1,0), [], [];
            E4: [], [], [], [];
          }
        }
        "#;
        let prog = parser::parse_sbml(src).expect("parse ok");
        let rep = validate_sbml(&prog);
        assert!(rep.is_valid(), "unexpected errors: {:?}", rep.diagnostics);

        let tensor = build_sparse_tensor(&prog);
        // O(1) block lookup check
        assert_eq!(tensor.get_block(0, 1).unwrap().len(), 4);
        assert_eq!(tensor.get_block(0, 2).unwrap().len(), 2);

        let set = decode_program(&prog).expect("decode ok");
        assert_eq!(set.notes.len(), 2);
        let c4 = set.notes.iter().find(|n| n.pitch == 60).unwrap();
        assert_eq!(c4.onset, Rational::new(1, 2).unwrap());
        assert_eq!(c4.duration, Rational::ONE);
        assert_eq!(c4.velocity, 96);
    }

    #[test]
    fn sbml_catches_es001_es003_es004_es006() {
        let bad = r#"
        TEMPO 1/4;
        BLOCK_WIDTH 4;
        INSTRUMENT Piano {
          BLOCK #1 {
            C4: (2,1), (1,0), (2,1), (1,0);
            D4: (1,0), (3,1), [], [];
            E4: [], [];
          }
        }
        "#;
        let prog = parser::parse_sbml(bad).expect("parse ok");
        let rep = validate_sbml(&prog);
        assert!(!rep.is_valid());
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::ES004)); // C4 missing release gap
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::ES003)); // D4 spurious sustain
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::ES001)); // D4 broken countdown
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::ES006)); // E4 wrong column count
    }

    #[test]
    fn sbml_exact_roundtrip_fidelity() {
        let mut orig = MusicalSet::new();
        let q = Rational::new(1, 4).unwrap();
        orig.add_note(EventNote::new(60, "Piano", Rational::ZERO, q, 80));
        orig.add_note(EventNote::new(60, "Piano", q, q, 92)); // touching legato on same key!
        orig.add_note(EventNote::new(64, "Piano", Rational::ZERO, Rational::new(3, 4).unwrap(), 70));
        orig.add_note(EventNote::new(67, "Piano", Rational::new(3, 4).unwrap(), Rational::new(1, 2).unwrap(), 100));

        let text = SbmlLde::encode(&orig).expect("encode sbml");
        let decoded = SbmlLde::decode(&text).expect("decode sbml");

        let o_vec: Vec<EventNote> = orig.norm_song().into_iter().cloned().collect();
        let d_vec: Vec<EventNote> = decoded.norm_song().into_iter().cloned().collect();
        assert_eq!(o_vec.len(), d_vec.len());
        for (a, b) in o_vec.iter().zip(d_vec.iter()) {
            assert_eq!(a.pitch, b.pitch);
            assert_eq!(a.onset, b.onset);
            assert_eq!(a.duration, b.duration);
            assert_eq!(a.velocity, b.velocity);
        }
        assert!(is_musically_isomorphic(
            &compute_invariants(&o_vec, Some(&orig), 5),
            &compute_invariants(&d_vec, Some(&decoded), 5)
        ));
    }
}
