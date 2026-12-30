use std::fs;
use std::path::Path;
use std::time::Instant;

use musir_core::{
    cognitive_edit_distance, compute_invariants, format_abs_pitch, is_musically_isomorphic,
    AuditoryBounds, CogDistConfig, EventNote, MusicalLanguage, MusicalSet, Rational,
};
use musir_gml::{analyze_and_encode, viz as gml_viz, Gml};
use musir_midi::{decode_midi, encode_midi};
use musir_mll::ast::{MllEncodeConfig, VoicePreset};
use musir_mll::{encode_mll_with_config, Mll};
use musir_musicxml::MusicXml;
use musir_sbml::SbmlLde;
use musir_wsnl::Wsnl;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        Some("demo") | None => {
            run_demo();
            Ok(())
        }
        Some("convert") if args.len() >= 3 => cmd_convert(&args[1], &args[2], &args[3..]),
        Some("validate") if args.len() >= 2 => cmd_validate(&args[1]),
        Some("verify-roundtrip") if args.len() >= 2 => cmd_verify_roundtrip(&args[1]),
        Some("info") if args.len() >= 2 => cmd_info(&args[1]),
        Some("loops") if args.len() >= 2 => cmd_loops(&args[1]),
        Some("graph") if args.len() >= 3 => cmd_graph(&args[1], &args[2]),
        Some("diff-cog") if args.len() >= 3 => cmd_diff_cog(&args[1], &args[2]),
        Some("bench") => {
            let count = args
                .get(1)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(2000);
            cmd_bench(count);
            Ok(())
        }
        _ => {
            print_usage();
            Err("invalid arguments".to_string())
        }
    };
    if let Err(e) = res {
        eprintln!("[ERROR] {e}");
        std::process::exit(1);
    }
}

fn print_usage() {
    eprintln!("MusIR v1.0.0 - Universal Music Intermediate Representation Compiler");
    eprintln!("Supported formats: .mid, .musicxml/.xml, .wsnl, .sbml, .mll, .gml");
    eprintln!("Usage:");
    eprintln!("  musir demo");
    eprintln!("  musir info <file>");
    eprintln!("  musir validate <file>");
    eprintln!("  musir convert <input> <output> [--preset baroque|classical|romantic] [--rel]");
    eprintln!("  musir verify-roundtrip <file>");
    eprintln!("  musir diff-cog <fileA> <fileB>");
    eprintln!("  musir loops <file>");
    eprintln!("  musir graph <input> <output.dot|output.svg>");
    eprintln!("  musir bench [note_count]");
}

fn fmt_diags(diags: Vec<musir_core::Diagnostic>) -> String {
    diags
        .into_iter()
        .map(|d| d.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn load_ir(path: &str) -> Result<MusicalSet, String> {
    let ext = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mid" | "midi" => {
            let bytes = fs::read(path).map_err(|e| format!("failed to read '{path}': {e}"))?;
            decode_midi(&bytes).map_err(|e| e.to_string())
        }
        "musicxml" | "xml" => {
            let src = fs::read_to_string(path).map_err(|e| format!("failed to read '{path}': {e}"))?;
            MusicXml::decode(&src).map_err(fmt_diags)
        }
        "wsnl" => {
            let src = fs::read_to_string(path).map_err(|e| format!("failed to read '{path}': {e}"))?;
            Wsnl::decode(&src).map_err(fmt_diags)
        }
        "sbml" => {
            let src = fs::read_to_string(path).map_err(|e| format!("failed to read '{path}': {e}"))?;
            SbmlLde::decode(&src).map_err(fmt_diags)
        }
        "mll" => {
            let src = fs::read_to_string(path).map_err(|e| format!("failed to read '{path}': {e}"))?;
            Mll::decode(&src).map_err(fmt_diags)
        }
        "gml" => {
            let src = fs::read_to_string(path).map_err(|e| format!("failed to read '{path}': {e}"))?;
            Gml::decode(&src).map_err(fmt_diags)
        }
        _ => Err(format!(
            "unsupported input extension '.{ext}' (expected .mid, .musicxml/.xml, .wsnl, .sbml, .mll, or .gml)"
        )),
    }
}

fn save_ir(m_set: &MusicalSet, path: &str, mll_cfg: &MllEncodeConfig) -> Result<(), String> {
    let ext = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mid" | "midi" => {
            let bytes = encode_midi(m_set).map_err(|e| e.to_string())?;
            fs::write(path, bytes).map_err(|e| format!("failed to write '{path}': {e}"))
        }
        "musicxml" | "xml" => {
            let text = MusicXml::encode(m_set).map_err(fmt_diags)?;
            fs::write(path, text).map_err(|e| format!("failed to write '{path}': {e}"))
        }
        "wsnl" => {
            let text = Wsnl::encode(m_set).map_err(fmt_diags)?;
            fs::write(path, text).map_err(|e| format!("failed to write '{path}': {e}"))
        }
        "sbml" => {
            let text = SbmlLde::encode(m_set).map_err(fmt_diags)?;
            fs::write(path, text).map_err(|e| format!("failed to write '{path}': {e}"))
        }
        "mll" => {
            let text = encode_mll_with_config(m_set, mll_cfg).map_err(fmt_diags)?;
            fs::write(path, text).map_err(|e| format!("failed to write '{path}': {e}"))
        }
        "gml" => {
            let text = Gml::encode(m_set).map_err(fmt_diags)?;
            fs::write(path, text).map_err(|e| format!("failed to write '{path}': {e}"))
        }
        _ => Err(format!(
            "unsupported output extension '.{ext}' (expected .mid, .musicxml/.xml, .wsnl, .sbml, .mll, or .gml)"
        )),
    }
}

fn cmd_convert(input: &str, output: &str, flags: &[String]) -> Result<(), String> {
    let mut mll_cfg = MllEncodeConfig::default();
    let mut i = 0usize;
    while i < flags.len() {
        match flags[i].as_str() {
            "--rel" => mll_cfg.relative = true,
            "--preset" if i + 1 < flags.len() => {
                mll_cfg.preset = VoicePreset::parse(&flags[i + 1])
                    .ok_or_else(|| format!("unknown preset '{}'", flags[i + 1]))?;
                i += 1;
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let ir = load_ir(input)?;
    save_ir(&ir, output, &mll_cfg)?;
    println!(
        "[OK] Converted '{input}' -> '{output}' via MusIR ({} notes, tempo={} BPM)",
        ir.notes.len(),
        ir.tempo_bpm
    );
    Ok(())
}

fn cmd_validate(input: &str) -> Result<(), String> {
    let ir = load_ir(input)?;
    let report = ir.validate(&AuditoryBounds::default());
    println!(
        "[VALIDATE] '{input}' -> valid={} (errors={}, warnings={})",
        report.is_valid(),
        report.error_count(),
        report.warning_count()
    );
    for d in &report.diagnostics {
        println!("  {d}");
    }
    if report.is_valid() {
        Ok(())
    } else {
        Err("validation failed".to_string())
    }
}

fn cmd_info(input: &str) -> Result<(), String> {
    let ir = load_ir(input)?;
    let insts: Vec<&str> = ir.instruments.keys().map(String::as_str).collect();
    println!("File            : {input}");
    println!("Notes           : {}", ir.notes.len());
    println!("Instruments     : {insts:?}");
    println!("Tempo (BPM)     : {}", ir.tempo_bpm);
    println!("Total Duration  : {} whole notes", ir.total_duration());
    println!(
        "Time Quantum    : {}",
        ir.time_quantum()
            .map_or_else(|| "none".to_string(), |r| r.to_string())
    );
    println!("Vocab K_M       : {}", ir.vocabulary_cardinality());
    println!("Multiplicity mu : {:.2}", ir.multiplicity_index());
    Ok(())
}

fn cmd_diff_cog(file_a: &str, file_b: &str) -> Result<(), String> {
    let ir_a = load_ir(file_a)?;
    let ir_b = load_ir(file_b)?;
    let ev_a: Vec<EventNote> = ir_a.norm_song().into_iter().cloned().collect();
    let ev_b: Vec<EventNote> = ir_b.norm_song().into_iter().cloned().collect();
    let inv_a = compute_invariants(&ev_a, Some(&ir_a), 5);
    let inv_b = compute_invariants(&ev_b, Some(&ir_b), 5);
    let iso = is_musically_isomorphic(&inv_a, &inv_b);
    let d = cognitive_edit_distance(&inv_a, &inv_b, &CogDistConfig::default());

    println!("=== Cross-Format Structural & Cognitive Comparison ===");
    println!("  A: {file_a} ({} notes)", ev_a.len());
    println!("  B: {file_b} ({} notes)", ev_b.len());
    println!("  Musically Isomorphic (~=_mus) : {iso}");
    println!("  Cognitive Edit Distance d_cog : {d:.6}");
    Ok(())
}

fn cmd_loops(input: &str) -> Result<(), String> {
    let ir = load_ir(input)?;
    let (_, _, report) = analyze_and_encode(&ir);
    println!("=== GML Suffix-Array Loop Discovery: {input} ===");
    println!(
        "Notes: {} -> Graph Vertices: {} | Structural Compression: {:.2}x | Loops Found: {}",
        report.original_notes,
        report.graph_vertices,
        report.compression_ratio(),
        report.loops.len()
    );
    for lp in &report.loops {
        if let Some(ref tgt) = lp.transform_to {
            println!(
                "  [TRANSFORMED] {} (voice {}): @{} (len={}, repeat={}) -> @{} (dp={:+}, scale={}, dv={:+})",
                lp.instrument,
                lp.voice_index,
                lp.label,
                lp.motif_len,
                lp.repeat_count,
                tgt,
                lp.pitch_shift.unwrap_or(0),
                lp.duration_scale.map_or_else(|| "1".to_string(), |r| r.to_string()),
                lp.velocity_shift.unwrap_or(0)
            );
        } else {
            println!(
                "  [SIMPLE]      {} (voice {}): @{} (len={}, repeat={})",
                lp.instrument, lp.voice_index, lp.label, lp.motif_len, lp.repeat_count
            );
        }
    }
    Ok(())
}

fn cmd_graph(input: &str, output: &str) -> Result<(), String> {
    let ir = load_ir(input)?;
    let (score, _, report) = analyze_and_encode(&ir);
    let ext = Path::new(output)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let rendered = match ext.as_str() {
        "dot" => gml_viz::render_dot(&score),
        "svg" => gml_viz::render_svg(&score),
        _ => return Err(format!("unsupported graph output '.{ext}' (expected .dot or .svg)")),
    };
    fs::write(output, rendered).map_err(|e| format!("failed to write '{output}': {e}"))?;
    println!(
        "[GRAPH OK] Rendered '{input}' -> '{output}' ({} vertices, {} loops, {:.2}x compression)",
        report.graph_vertices,
        report.loops.len(),
        report.compression_ratio()
    );
    Ok(())
}

fn check_target(
    label: &str,
    orig_inv: &musir_core::SkeletonInvariants,
    orig_len: usize,
    decoded: &MusicalSet,
) -> bool {
    let ev_list: Vec<EventNote> = decoded.norm_song().into_iter().cloned().collect();
    let inv = compute_invariants(&ev_list, Some(decoded), 5);
    let iso = is_musically_isomorphic(orig_inv, &inv);
    let d = cognitive_edit_distance(orig_inv, &inv, &CogDistConfig::default());
    println!(
        "  {label:<24}: isomorphic={iso:<5} | d_cog={d:.6} | notes={orig_len} -> {}",
        ev_list.len()
    );
    iso
}

fn cmd_verify_roundtrip(input: &str) -> Result<(), String> {
    let orig = load_ir(input)?;
    let orig_ev: Vec<EventNote> = orig.norm_song().into_iter().cloned().collect();
    let inv_orig = compute_invariants(&orig_ev, Some(&orig), 5);

    let midi_bytes = encode_midi(&orig).map_err(|e| e.to_string())?;
    let from_midi = decode_midi(&midi_bytes).map_err(|e| e.to_string())?;

    let xml_src = MusicXml::encode(&orig).map_err(fmt_diags)?;
    let from_xml = MusicXml::decode(&xml_src).map_err(fmt_diags)?;

    let wsnl_src = Wsnl::encode(&orig).map_err(fmt_diags)?;
    let from_wsnl = Wsnl::decode(&wsnl_src).map_err(fmt_diags)?;

    let sbml_src = SbmlLde::encode(&orig).map_err(fmt_diags)?;
    let from_sbml = SbmlLde::decode(&sbml_src).map_err(fmt_diags)?;

    let mll_src = Mll::encode(&orig).map_err(fmt_diags)?;
    let from_mll = Mll::decode(&mll_src).map_err(fmt_diags)?;

    let gml_src = Gml::encode(&orig).map_err(fmt_diags)?;
    let from_gml = Gml::decode(&gml_src).map_err(fmt_diags)?;

    println!("=== Axiom of Language Fidelity Verification (6-Way): {input} ===");
    let ok1 = check_target("IR -> MIDI     -> IR", &inv_orig, orig_ev.len(), &from_midi);
    let ok2 = check_target("IR -> MusicXML -> IR", &inv_orig, orig_ev.len(), &from_xml);
    let ok3 = check_target("IR -> WSNL     -> IR", &inv_orig, orig_ev.len(), &from_wsnl);
    let ok4 = check_target("IR -> SBML-LDE -> IR", &inv_orig, orig_ev.len(), &from_sbml);
    let ok5 = check_target("IR -> MLL      -> IR", &inv_orig, orig_ev.len(), &from_mll);
    let ok6 = check_target("IR -> GML      -> IR", &inv_orig, orig_ev.len(), &from_gml);

    if ok1 && ok2 && ok3 && ok4 && ok5 && ok6 {
        Ok(())
    } else {
        Err("round-trip fidelity check failed".to_string())
    }
}

fn cmd_bench(target_notes: usize) {
    let mut m = MusicalSet::new();
    let e = Rational::new(1, 8).expect("valid");
    let mut t = Rational::ZERO;
    let motifs = [
        [60, 64, 67, 72],
        [65, 69, 72, 77],
        [67, 71, 74, 79],
        [60, 64, 67, 64],
    ];
    let mut count = 0usize;
    let mut block_idx = 0usize;
    while count < target_notes {
        let pat = motifs[block_idx % motifs.len()];
        for _ in 0..4 {
            for &p in &pat {
                if count >= target_notes {
                    break;
                }
                m.add_note(EventNote::new(p, "Piano", t, e, 80));
                if count + 1 < target_notes {
                    m.add_note(EventNote::new(p - 12, "Piano", t, e, 72));
                    count += 1;
                }
                count += 1;
                t = t + e;
            }
        }
        block_idx += 1;
    }

    let n = m.notes.len();
    println!("=== MusIR v1.0.0 Throughput Benchmark ({n} polyphonic notes) ===");

    let t0 = Instant::now();
    let midi_b = encode_midi(&m).expect("midi enc");
    let dm = decode_midi(&midi_b).expect("midi dec"); assert_eq!(dm.notes.len(), n);
    let d_midi = t0.elapsed().as_secs_f64();

    let t1 = Instant::now();
    let xml_s = MusicXml::encode(&m).expect("xml enc");
    let dx = MusicXml::decode(&xml_s).expect("xml dec"); assert_eq!(dx.notes.len(), n);
    let d_xml = t1.elapsed().as_secs_f64();

    let t2 = Instant::now();
    let wsnl_s = Wsnl::encode(&m).expect("wsnl enc");
    let dw = Wsnl::decode(&wsnl_s).expect("wsnl dec"); assert_eq!(dw.notes.len(), n);
    let d_wsnl = t2.elapsed().as_secs_f64();

    let t3 = Instant::now();
    let sbml_s = SbmlLde::encode(&m).expect("sbml enc");
    let ds = SbmlLde::decode(&sbml_s).expect("sbml dec"); assert_eq!(ds.notes.len(), n);
    let d_sbml = t3.elapsed().as_secs_f64();

    let t4 = Instant::now();
    let mll_s = Mll::encode(&m).expect("mll enc");
    let dml = Mll::decode(&mll_s).expect("mll dec"); assert_eq!(dml.notes.len(), n);
    let d_mll = t4.elapsed().as_secs_f64();

    let t5 = Instant::now();
    let (_, gml_s, loop_rep) = analyze_and_encode(&m);
    let dg = Gml::decode(&gml_s).expect("gml dec"); assert_eq!(dg.notes.len(), n);
    let d_gml = t5.elapsed().as_secs_f64();

    println!(
        "  MIDI     (enc+dec) : {:>7.2} ms | {:>10.0} notes/s | {} bytes",
        d_midi * 1000.0,
        (n as f64) / d_midi.max(1e-9),
        midi_b.len()
    );
    println!(
        "  MusicXML (enc+dec) : {:>7.2} ms | {:>10.0} notes/s | {} bytes",
        d_xml * 1000.0,
        (n as f64) / d_xml.max(1e-9),
        xml_s.len()
    );
    println!(
        "  WSNL     (enc+dec) : {:>7.2} ms | {:>10.0} notes/s | {} bytes",
        d_wsnl * 1000.0,
        (n as f64) / d_wsnl.max(1e-9),
        wsnl_s.len()
    );
    println!(
        "  SBML-LDE (enc+dec) : {:>7.2} ms | {:>10.0} notes/s | {} bytes",
        d_sbml * 1000.0,
        (n as f64) / d_sbml.max(1e-9),
        sbml_s.len()
    );
    println!(
        "  MLL      (enc+dec) : {:>7.2} ms | {:>10.0} notes/s | {} bytes (Hungarian matching)",
        d_mll * 1000.0,
        (n as f64) / d_mll.max(1e-9),
        mll_s.len()
    );
    println!(
        "  GML      (enc+dec) : {:>7.2} ms | {:>10.0} notes/s | {} bytes ({:.2}x loop compression, {} loops)",
        d_gml * 1000.0,
        (n as f64) / d_gml.max(1e-9),
        gml_s.len(),
        loop_rep.compression_ratio(),
        loop_rep.loops.len()
    );
}

fn run_demo() {
    println!("=== MusIR v1.0.0 (Complete 6-Way Hub-and-Spoke Chain) ===");
    let mut m = MusicalSet::new();
    let e = Rational::new(1, 8).expect("valid");
    let mut t = Rational::ZERO;
    for _ in 0..3 {
        for p in [60, 64, 67] {
            m.add_note(EventNote::new(p, "Piano", t, e, 80));
            t = t + e;
        }
    }
    for _ in 0..3 {
        for p in [65, 69, 72] {
            m.add_note(EventNote::new(p, "Piano", t, e, 80));
            t = t + e;
        }
    }
    m.add_note(EventNote::new(72, "Piano", t, Rational::new(1, 2).unwrap(), 96));

    let midi_b = encode_midi(&m).expect("midi");
    let m1 = decode_midi(&midi_b).expect("midi dec");
    let xml_s = MusicXml::encode(&m1).expect("xml");
    let m2 = MusicXml::decode(&xml_s).expect("xml dec");
    let sbml_s = SbmlLde::encode(&m2).expect("sbml");
    let m3 = SbmlLde::decode(&sbml_s).expect("sbml dec");
    let mll_s = Mll::encode(&m3).expect("mll");
    let m4 = Mll::decode(&mll_s).expect("mll dec");
    let (_, gml_s, loop_rep) = analyze_and_encode(&m4);
    let m5 = Gml::decode(&gml_s).expect("gml dec");
    let wsnl_s = Wsnl::encode(&m5).expect("wsnl");
    let m6 = Wsnl::decode(&wsnl_s).expect("wsnl dec");

    let n0: Vec<EventNote> = m.norm_song().into_iter().cloned().collect();
    let n6: Vec<EventNote> = m6.norm_song().into_iter().cloned().collect();
    let inv0 = compute_invariants(&n0, Some(&m), 5);
    let inv6 = compute_invariants(&n6, Some(&m6), 5);

    println!(
        "6-Way Chain: MIDI({}B) -> MusicXML({}B) -> SBML({}B) -> MLL({}B) -> GML({}B, {:.2}x) -> WSNL({}B)",
        midi_b.len(),
        xml_s.len(),
        sbml_s.len(),
        mll_s.len(),
        gml_s.len(),
        loop_rep.compression_ratio(),
        wsnl_s.len()
    );
    println!(
        "Notes: {} -> {} | First 6 pitches: {:?} | Isomorphic: {} | d_cog: {:.6}",
        n0.len(),
        n6.len(),
        n6.iter().take(6).map(|ev| format_abs_pitch(ev.pitch)).collect::<Vec<_>>(),
        is_musically_isomorphic(&inv0, &inv6),
        cognitive_edit_distance(&inv0, &inv6, &CogDistConfig::default())
    );
}
