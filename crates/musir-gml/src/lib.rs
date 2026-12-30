pub mod ast;
pub mod loops;
pub mod parser;
pub mod validator;
pub mod viz;
pub mod vm;

use ast::{GmlScore, LoopDiscoveryReport};
use musir_core::{Diagnostic, MusicalLanguage, MusicalSet, ValidationReport};

pub struct Gml;

pub fn decode_with_report(
    source: &str,
) -> (Result<MusicalSet, Vec<Diagnostic>>, ValidationReport) {
    match parser::parse_gml(source) {
        Err(errs) => {
            let mut rep = ValidationReport::default();
            for e in &errs {
                rep.push(e.clone());
            }
            (Err(errs), rep)
        }
        Ok(score) => {
            let rep = validator::validate_gml(&score);
            if !rep.is_valid() {
                let errs = rep
                    .diagnostics
                    .iter()
                    .filter(|d| d.is_error())
                    .cloned()
                    .collect();
                (Err(errs), rep)
            } else {
                (Ok(vm::execute_gml(&score)), rep)
            }
        }
    }
}

pub fn analyze_and_encode(set: &MusicalSet) -> (GmlScore, String, LoopDiscoveryReport) {
    let (score, report) = loops::encode_to_gml_score(set);
    let text = loops::format_gml(&score);
    (score, text, report)
}

impl MusicalLanguage for Gml {
    const NAME: &'static str = "GML";
    type Program = GmlScore;

    fn decode(source: &str) -> Result<MusicalSet, Vec<Diagnostic>> {
        let (res, _) = decode_with_report(source);
        res
    }

    fn encode(set: &MusicalSet) -> Result<String, Vec<Diagnostic>> {
        let (_, text, _) = analyze_and_encode(set);
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musir_core::{compute_invariants, is_musically_isomorphic, DiagCode, EventNote, Rational};

    #[test]
    fn gml_drum_beat_with_transformed_loop_from_4_8_6_6() {
        let src = r#"
        BPM 120;
        page Drums {
          @start: rest 1/4;
          loop @main_beat {
            @kick: C2 1/4 f;
            @hat: C#2 1/8 mf;
            @snare: D2 1/4 f;
            @hat2: C#2 1/8 mf;
            @start -> @kick 1/4;
            @kick => @hat;
            @kick -> @snare 1/4;
            @hat -> @snare 1/8;
            @snare => @hat2;
            @snare -> @kick 1/4;
            @hat2 -> @kick 1/8;
          } repeat 4 transform @variant_beat;

          loop @variant_beat {
            @k: C2 1/4 f;
            @h: C#2 1/16 mf;
            @s: D2 1/4 f;
            @h2: C#2 1/16 mf;
            @k => @h;
            @k -> @s 1/4;
            @h -> @s 1/16;
            @s => @h2;
            @s -> @k 1/4;
            @h2 -> @k 1/16;
          } repeat 2;

          @k -> @end 1/4;
          @end: rest 1/1 dead;
        }
        "#;

        let score = parser::parse_gml(src).expect("parse drum gml");
        let rep = validator::validate_gml(&score);
        assert!(rep.is_valid(), "unexpected GML errors: {:?}", rep.diagnostics);

        let set = vm::execute_gml(&score);
        assert!(!set.notes.is_empty());
        // Should contain notes from both @main_beat (1/8 hats) and @variant_beat (1/16 hats)
        assert!(set.notes.iter().any(|n| n.duration == Rational::new(1, 8).unwrap()));
        assert!(set.notes.iter().any(|n| n.duration == Rational::new(1, 16).unwrap()));
    }

    #[test]
    fn gml_validator_catches_egml001_egml002_egml003_egml004() {
        // E-GML001 (non-strongly-connected loop) + E-GML002 (non-isomorphic transform)
        let bad1 = r#"
        page Piano {
          @start: rest 1/4;
          loop @L1 {
            @a: C4 1/4;
            @b: D4 1/4;
            @a -> @b;
          } repeat 2 transform @L2;
          loop @L2 {
            @c: E4 1/4;
            @c -> @c;
          } repeat 2;
          @start -> @a;
        }
        "#;
        let s1 = parser::parse_gml(bad1).expect("parse ok");
        let r1 = validator::validate_gml(&s1);
        assert!(r1.diagnostics.iter().any(|d| d.code == DiagCode::EGML001));
        assert!(r1.diagnostics.iter().any(|d| d.code == DiagCode::EGML002));

        // E-GML003 (inter-page edge) + E-GML004 (no start vertex in page 2)
        let bad2 = r#"
        page P1 {
          @start: C4 1/4;
          @start -> @other;
        }
        page P2 {
          @other: D4 1/4;
          @other -> @other;
        }
        "#;
        let s2 = parser::parse_gml(bad2).expect("parse ok");
        let r2 = validator::validate_gml(&s2);
        assert!(r2.diagnostics.iter().any(|d| d.code == DiagCode::EGML003));
        assert!(r2.diagnostics.iter().any(|d| d.code == DiagCode::EGML004));
    }

    #[test]
    fn gml_suffix_array_discovers_simple_and_transformed_loops_losslessly() {
        let mut orig = MusicalSet::new();
        let e = Rational::new(1, 8).unwrap();
        let mut t = Rational::ZERO;

        // Motif [C4, E4, G4] repeated 3 times
        for _ in 0..3 {
            for p in [60, 64, 67] {
                orig.add_note(EventNote::new(p, "Piano", t, e, 80));
                t = t + e;
            }
        }
        // Transformed motif (+5 semitones: [F4, A4, C5]) repeated 3 times!
        for _ in 0..3 {
            for p in [65, 69, 72] {
                orig.add_note(EventNote::new(p, "Piano", t, e, 80));
                t = t + e;
            }
        }
        // Final cadence note C5
        orig.add_note(EventNote::new(72, "Piano", t, Rational::new(1, 2).unwrap(), 96));

        let (score, text, report) = analyze_and_encode(&orig);
        assert_eq!(report.loops.len(), 2);
        assert_eq!(report.loops[0].repeat_count, 3);
        assert_eq!(report.loops[0].pitch_shift, Some(5));
        assert!(report.loops[0].transform_to.is_some());
        assert!(report.compression_ratio() > 2.0);

        // Validate generated GML & check exact lossless roundtrip!
        let val = validator::validate_gml(&score);
        assert!(val.is_valid(), "generated GML invalid: {:?}", val.diagnostics);

        let decoded = Gml::decode(&text).expect("decode generated GML");
        let n0: Vec<EventNote> = orig.norm_song().into_iter().cloned().collect();
        let n1: Vec<EventNote> = decoded.norm_song().into_iter().cloned().collect();
        assert_eq!(n0.len(), n1.len());
        for (a, b) in n0.iter().zip(n1.iter()) {
            assert_eq!(a.pitch, b.pitch);
            assert_eq!(a.onset, b.onset);
            assert_eq!(a.duration, b.duration);
            assert_eq!(a.velocity, b.velocity);
        }
        assert!(is_musically_isomorphic(
            &compute_invariants(&n0, Some(&orig), 5),
            &compute_invariants(&n1, Some(&decoded), 5)
        ));

        // Verify DOT & SVG renderers produce non-empty valid markup
        let dot = viz::render_dot(&score);
        let svg = viz::render_svg(&score);
        assert!(dot.contains("digraph GML") && dot.contains("transform"));
        assert!(svg.starts_with("<svg") && svg.contains("loop @L1"));
    }
}
