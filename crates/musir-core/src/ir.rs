use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostics::{DiagCode, Diagnostic, ValidationReport};
use crate::instrument::Instrument;
use crate::rational::Rational;

/// Axiom 4 (The Ear): Perceptual auditory boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditoryBounds {
    pub min_pitch: i32,
    pub max_pitch: i32,
    pub min_duration: Rational,
    pub min_velocity: u8,
}

impl Default for AuditoryBounds {
    fn default() -> Self {
        Self {
            min_pitch: 0,
            max_pitch: 127,
            min_duration: Rational::new(1, 1024).expect("valid rational"),
            min_velocity: 1,
        }
    }
}

/// Axiom 3: Well-defined Event Note 5-tuple N = (p, i, t_s, d, v).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventNote {
    pub pitch: i32,
    pub instrument: String,
    pub onset: Rational,
    pub duration: Rational,
    pub velocity: u8,
}

impl EventNote {
    pub fn new(
        pitch: i32,
        instrument: impl Into<String>,
        onset: Rational,
        duration: Rational,
        velocity: u8,
    ) -> Self {
        Self {
            pitch,
            instrument: instrument.into(),
            onset,
            duration,
            velocity,
        }
    }

    pub fn end_time(&self) -> Rational {
        self.onset + self.duration
    }
}

/// Universal Musical Intermediate Representation (M in F_M, Chapter 1 Def. 14 & Chapter 4.10).
#[derive(Debug, Clone, PartialEq)]
pub struct MusicalSet {
    pub notes: Vec<EventNote>,
    pub instruments: BTreeMap<String, Instrument>,
    /// Default 120 BPM (Chapter 4.11.7).
    pub tempo_bpm: Rational,
    /// Default A4 = 440 Hz (Chapter 4.11.9).
    pub tuning_a4_hz: f64,
}

impl Default for MusicalSet {
    fn default() -> Self {
        let mut instruments = BTreeMap::new();
        let piano = Instrument::piano();
        instruments.insert(piano.name.clone(), piano);
        Self {
            notes: Vec::new(),
            instruments,
            tempo_bpm: Rational::from_int(120),
            tuning_a4_hz: 440.0,
        }
    }
}

impl MusicalSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_instrument(&mut self, inst: Instrument) {
        self.instruments.insert(inst.name.clone(), inst);
    }

    pub fn add_note(&mut self, note: EventNote) {
        if !self.instruments.contains_key(&note.instrument) {
            self.instruments.insert(
                note.instrument.clone(),
                Instrument::generic_midi(note.instrument.clone(), 0),
            );
        }
        self.notes.push(note);
    }

    /// Axiom 6: Silence / Null Set check.
    pub fn is_silence(&self) -> bool {
        self.notes.is_empty()
    }

    /// Definition 16 (Chapter 1): The Norm Song (chronologically ordered sequence).
    pub fn norm_song(&self) -> Vec<&EventNote> {
        let mut ordered: Vec<&EventNote> = self.notes.iter().collect();
        ordered.sort_by(|a, b| {
            a.onset
                .cmp(&b.onset)
                .then_with(|| a.pitch.cmp(&b.pitch))
                .then_with(|| a.instrument.cmp(&b.instrument))
        });
        ordered
    }

    /// Effective duration of a note respecting mortal/immortal instrument bounds.
    pub fn effective_duration(&self, note: &EventNote) -> Rational {
        self.instruments
            .get(&note.instrument)
            .map_or(note.duration, |inst| inst.effective_duration(note.duration))
    }

    /// Chapter 1, Def. 1 (Temporal Foundations): Rational GCD of all durations & non-zero IOIs.
    pub fn time_quantum(&self) -> Option<Rational> {
        if self.notes.is_empty() {
            return None;
        }
        let mut quantities = Vec::with_capacity(self.notes.len() * 2);
        let mut onsets: Vec<Rational> = self.notes.iter().map(|n| n.onset).collect();
        onsets.sort();
        onsets.dedup();

        for n in &self.notes {
            if n.duration.is_positive() {
                quantities.push(n.duration);
            }
        }
        for pair in onsets.windows(2) {
            let diff = pair[1] - pair[0];
            if diff.is_positive() {
                quantities.push(diff);
            }
        }
        Rational::gcd_slice(&quantities)
    }

    /// Chapter 1, Def. 4: Total Song Duration.
    pub fn total_duration(&self) -> Rational {
        let Some(min_start) = self.notes.iter().map(|n| n.onset).min() else {
            return Rational::ZERO;
        };
        let Some(max_end) = self.notes.iter().map(EventNote::end_time).max() else {
            return Rational::ZERO;
        };
        max_end - min_start
    }

    /// Definition 17 (Chapter 1): Vocabulary cardinality K_M and Structural Multiplicity Index mu.
    pub fn vocabulary_cardinality(&self) -> usize {
        let set: BTreeSet<i32> = self.notes.iter().map(|n| n.pitch).collect();
        set.len()
    }

    pub fn multiplicity_index(&self) -> f64 {
        let k = self.vocabulary_cardinality();
        if k == 0 {
            0.0
        } else {
            (self.notes.len() as f64) / (k as f64)
        }
    }

    /// Uniform transposition T_k (unclamped on pitch; preserves musical isomorphism).
    pub fn transpose_uniform(&self, semitones: i32) -> Self {
        let mut out = self.clone();
        for n in &mut out.notes {
            n.pitch += semitones;
        }
        out
    }

    /// Uniform tempo scaling T_tau (multiplies all onsets & durations by tau > 0).
    pub fn scale_tempo(&self, tau: Rational) -> Result<Self, &'static str> {
        if !tau.is_positive() {
            return Err("tempo scaling factor must be strictly positive");
        }
        let mut out = self.clone();
        for n in &mut out.notes {
            n.onset = n.onset * tau;
            n.duration = n.duration * tau;
        }
        out.tempo_bpm = out.tempo_bpm / tau;
        Ok(out)
    }

    /// Full general axiom validator emitting Appendix I codes (E-G001..W-G002).
    pub fn validate(&self, bounds: &AuditoryBounds) -> ValidationReport {
        let mut report = ValidationReport::default();

        // W-G002: Implausible tempo outside [20, 300] BPM
        let bpm = self.tempo_bpm.to_f64();
        if !(20.0..=300.0).contains(&bpm) {
            report.push(Diagnostic::new(
                DiagCode::WG002,
                "global",
                format!("Implied tempo {bpm:.1} BPM may be unplayable (expected [20, 300])."),
            ));
        }

        // Per-note checks: E-G001, E-G003, E-G004, E-G005, W-G001
        let mut per_key: BTreeMap<(&str, i32), Vec<&EventNote>> = BTreeMap::new();

        for (idx, n) in self.notes.iter().enumerate() {
            let loc = format!("note#{idx} ({}, p={}, t={})", n.instrument, n.pitch, n.onset);

            if n.pitch < bounds.min_pitch || n.pitch > bounds.max_pitch {
                report.push(Diagnostic::new(
                    DiagCode::EG003,
                    &loc,
                    format!(
                        "Pitch {} is outside the audible range [{}, {}].",
                        n.pitch, bounds.min_pitch, bounds.max_pitch
                    ),
                ));
            }

            if !n.duration.is_positive() || n.duration < bounds.min_duration {
                report.push(Diagnostic::new(
                    DiagCode::EG004,
                    &loc,
                    format!("Duration {} is not strictly positive / audible.", n.duration),
                ));
            }

            if n.velocity > 127 || n.velocity < bounds.min_velocity {
                report.push(Diagnostic::new(
                    DiagCode::EG005,
                    &loc,
                    format!(
                        "Velocity {} is outside valid range [{}, 127].",
                        n.velocity, bounds.min_velocity
                    ),
                ));
            }

            if let Some(inst) = self.instruments.get(&n.instrument) {
                if !inst.contains_key(n.pitch) {
                    report.push(Diagnostic::new(
                        DiagCode::EG001,
                        &loc,
                        format!(
                            "Pitch {} is outside the key capacity [{}, {}] of instrument {}.",
                            n.pitch, inst.min_key, inst.max_key, inst.name
                        ),
                    ));
                } else if !inst.is_comfortable(n.pitch) {
                    report.push(Diagnostic::new(
                        DiagCode::WG001,
                        &loc,
                        format!(
                            "Pitch {} lies outside the comfortable tessitura [{}, {}] of instrument {}.",
                            n.pitch, inst.comfortable_min, inst.comfortable_max, inst.name
                        ),
                    ));
                }
            }

            per_key
                .entry((n.instrument.as_str(), n.pitch))
                .or_default()
                .push(n);
        }

        // Per-(instrument, pitch) temporal checks: E-G006 (duplicate) & E-G002 (non-interference)
        for ((inst_name, pitch), mut group) in per_key {
            group.sort_by(|a, b| a.onset.cmp(&b.onset).then_with(|| a.duration.cmp(&b.duration)));
            for pair in group.windows(2) {
                let n1 = pair[0];
                let n2 = pair[1];
                let loc = format!("({}, p={}, t={})", inst_name, pitch, n2.onset);
                if n1.onset == n2.onset {
                    report.push(Diagnostic::new(
                        DiagCode::EG006,
                        loc,
                        format!(
                            "Duplicate note (p={}, i={}) at identical onset {}.",
                            pitch, inst_name, n2.onset
                        ),
                    ));
                } else if n1.end_time() > n2.onset {
                    report.push(Diagnostic::new(
                        DiagCode::EG002,
                        loc,
                        format!(
                            "Key {} of instrument {} overlaps itself: previous ends at {}, next starts at {}.",
                            pitch,
                            inst_name,
                            n1.end_time(),
                            n2.onset
                        ),
                    ));
                }
            }
        }

        report
    }
}
