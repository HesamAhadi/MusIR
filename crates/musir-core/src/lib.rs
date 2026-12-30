pub mod diagnostics;
pub mod instrument;
pub mod invariants;
pub mod ir;
pub mod rational;

pub use diagnostics::{DiagCode, Diagnostic, Severity, ValidationReport};
pub use instrument::{dynamic_mark_to_velocity, format_abs_pitch, parse_abs_pitch, Instrument};
pub use invariants::{
    cognitive_edit_distance, compute_invariants, extract_skeleton, is_musically_isomorphic,
    CogDistConfig, DynamicRel, SkeletonConfig, SkeletonInvariants,
};
pub use ir::{AuditoryBounds, EventNote, MusicalSet};
pub use rational::Rational;

/// Unified trait for all faithful musical languages in the Hub-and-Spoke architecture (Chapter 4.10).
pub trait MusicalLanguage {
    const NAME: &'static str;
    type Program;

    fn decode(source: &str) -> Result<MusicalSet, Vec<Diagnostic>>;
    fn encode(set: &MusicalSet) -> Result<String, Vec<Diagnostic>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_melody() -> MusicalSet {
        let mut m = MusicalSet::new();
        let q = Rational::new(1, 4).unwrap();
        let h = Rational::new(1, 2).unwrap();
        m.add_note(EventNote::new(60, "Piano", Rational::ZERO, q, 80));
        m.add_note(EventNote::new(64, "Piano", q, q, 92));
        m.add_note(EventNote::new(67, "Piano", h, h, 70));
        m
    }

    #[test]
    fn rational_arithmetic_and_gcd() {
        let a = Rational::new(1, 4).unwrap();
        let b = Rational::new(1, 6).unwrap();
        assert_eq!(a + b, Rational::new(5, 12).unwrap());
        assert_eq!(Rational::gcd_slice(&[a, b]), Some(Rational::new(1, 12).unwrap()));
        assert_eq!(a / b, Rational::new(3, 2).unwrap());
    }

    #[test]
    fn pitch_parsing_roundtrip() {
        assert_eq!(parse_abs_pitch("C4"), Some(60));
        assert_eq!(parse_abs_pitch("F#5"), Some(78));
        assert_eq!(parse_abs_pitch("Eb3"), Some(51));
        assert_eq!(format_abs_pitch(60), "C4");
        assert_eq!(format_abs_pitch(78), "F#5");
    }

    #[test]
    fn axiom_validation_catches_overlap_and_out_of_range() {
        let mut m = sample_melody();
        let bounds = AuditoryBounds::default();
        assert!(m.validate(&bounds).is_valid());

        // Violate Axiom 5 (self-overlap on Piano C4)
        m.add_note(EventNote::new(
            60,
            "Piano",
            Rational::new(1, 8).unwrap(),
            Rational::new(1, 4).unwrap(),
            80,
        ));
        // Violate Axiom 2 (key outside piano 21..=108)
        m.add_note(EventNote::new(10, "Piano", Rational::from_int(2), Rational::ONE, 80));

        let rep = m.validate(&bounds);
        assert!(!rep.is_valid());
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::EG002));
        assert!(rep.diagnostics.iter().any(|d| d.code == DiagCode::EG001));
    }

    #[test]
    fn theorems_transposition_and_tempo_invariance() {
        let orig = sample_melody();
        let transposed = orig.transpose_uniform(7);
        let scaled = orig.scale_tempo(Rational::new(3, 2).unwrap()).unwrap();

        let inv_orig = compute_invariants(&orig.notes, Some(&orig), 5);
        let inv_tr = compute_invariants(&transposed.notes, Some(&transposed), 5);
        let inv_sc = compute_invariants(&scaled.notes, Some(&scaled), 5);

        assert!(is_musically_isomorphic(&inv_orig, &inv_tr));
        assert!(is_musically_isomorphic(&inv_orig, &inv_sc));
        assert_eq!(
            cognitive_edit_distance(&inv_orig, &inv_tr, &CogDistConfig::default()),
            0.0
        );
        assert_eq!(
            cognitive_edit_distance(&inv_orig, &inv_sc, &CogDistConfig::default()),
            0.0
        );
    }

    #[test]
    fn cognitive_edit_distance_detects_deviation() {
        let orig = sample_melody();
        let mut altered = sample_melody();
        altered.notes[2].pitch = 69; // shift last note by +2 semitones

        let i1 = compute_invariants(&orig.notes, Some(&orig), 5);
        let i2 = compute_invariants(&altered.notes, Some(&altered), 5);
        assert!(!is_musically_isomorphic(&i1, &i2));

        let d = cognitive_edit_distance(&i1, &i2, &CogDistConfig::default());
        assert!((d - 1.0).abs() < 1e-9); // w_pitch(0.5) * |2| = 1.0
    }
}
