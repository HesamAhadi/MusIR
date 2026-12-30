#[cfg(test)]
mod exhaustive_suite {
    use std::ffi::{CStr, CString};
    use std::ptr;

    use musir_core::{
        cognitive_edit_distance, compute_invariants, extract_skeleton, is_musically_isomorphic,
        AuditoryBounds, CogDistConfig, DiagCode, EventNote, Instrument, MusicalLanguage,
        MusicalSet, Rational, SkeletonConfig,
    };
    use musir_ffi::{
        musir_cognitive_distance, musir_convert_text, musir_free_string, musir_render_gml_svg,
        musir_version,
    };
    use musir_gml::{analyze_and_encode, parser as gml_parser, validator as gml_val, Gml};
    use musir_midi::{decode_midi, encode_midi};
    use musir_mll::ast::{MllEncodeConfig, VoicePreset};
    use musir_mll::{
        decode_with_report as mll_decode_rep, encode_mll_with_config, parser as mll_parser, Mll,
    };
    use musir_musicxml::MusicXml;
    use musir_sbml::{parser as sbml_parser, validate_sbml, SbmlLde};
    use musir_wsnl::{parser as wsnl_parser, validate_score, Wsnl};

    struct XorShift64(u64);

    impl XorShift64 {
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn gen_range(&mut self, lo: usize, hi: usize) -> usize {
            lo + ((self.next_u64() as usize) % (hi - lo))
        }
    }

    fn assert_exact_roundtrip(label: &str, orig: &MusicalSet, decoded: &MusicalSet) {
        let a: Vec<EventNote> = orig.norm_song().into_iter().cloned().collect();
        let b: Vec<EventNote> = decoded.norm_song().into_iter().cloned().collect();
        assert_eq!(
            a.len(),
            b.len(),
            "[{label}] note count mismatch: {} vs {}",
            a.len(),
            b.len()
        );
        for (idx, (na, nb)) in a.iter().zip(b.iter()).enumerate() {
            assert_eq!(
                na.pitch, nb.pitch,
                "[{label}] pitch mismatch at note #{idx}: {} vs {}",
                na.pitch, nb.pitch
            );
            assert_eq!(
                na.onset, nb.onset,
                "[{label}] onset mismatch at note #{idx}: {} vs {}",
                na.onset, nb.onset
            );
            assert_eq!(
                na.duration, nb.duration,
                "[{label}] duration mismatch at note #{idx}: {} vs {}",
                na.duration, nb.duration
            );
        }
        let inv_a = compute_invariants(&a, Some(orig), 5);
        let inv_b = compute_invariants(&b, Some(decoded), 5);
        assert!(
            is_musically_isomorphic(&inv_a, &inv_b),
            "[{label}] failed musical isomorphism check"
        );
        let d_cog = cognitive_edit_distance(&inv_a, &inv_b, &CogDistConfig::default());
        assert!(
            d_cog.abs() < 1e-9,
            "[{label}] expected d_cog == 0.0, got {d_cog}"
        );
    }

    fn generate_random_polyphonic_score(rng: &mut XorShift64, seed_id: usize) -> MusicalSet {
        let mut m = MusicalSet::new();
        m.tempo_bpm = Rational::from_int(60 + (rng.gen_range(0, 120) as i64));

        let durs: Vec<Rational> = if seed_id.is_multiple_of(3) {
            vec![
                Rational::new(1, 12).unwrap(),
                Rational::new(1, 6).unwrap(),
                Rational::new(1, 4).unwrap(),
                Rational::new(1, 2).unwrap(),
            ]
        } else {
            vec![
                Rational::new(1, 16).unwrap(),
                Rational::new(1, 8).unwrap(),
                Rational::new(1, 4).unwrap(),
                Rational::new(3, 8).unwrap(),
                Rational::new(1, 2).unwrap(),
            ]
        };

        let num_voices = rng.gen_range(1, 5);
        let steps_per_voice = rng.gen_range(6, 20);
        let bands = [(36, 48), (49, 61), (62, 74), (75, 92)];

        for (p_lo, p_hi) in bands.into_iter().take(num_voices) {
            let mut cursor = Rational::ZERO;
            if rng.gen_range(0, 3) == 0 {
                cursor = cursor + durs[rng.gen_range(0, durs.len())];
            }

            let motif_len = rng.gen_range(2, 5);
            let mut motif: Vec<(i32, Rational, u8)> = Vec::new();
            for _ in 0..motif_len {
                let p = (p_lo + rng.gen_range(0, p_hi - p_lo)) as i32;
                let d = durs[rng.gen_range(0, durs.len())];
                let vel = (40 + rng.gen_range(0, 80)) as u8;
                motif.push((p, d, vel));
            }

            let mut emitted = 0usize;
            while emitted < steps_per_voice {
                let mode = rng.gen_range(0, 4);
                if mode == 0 && emitted + motif_len * 2 <= steps_per_voice {
                    for _ in 0..2 {
                        for &(p, d, vel) in &motif {
                            m.add_note(EventNote::new(p, "Piano", cursor, d, vel));
                            cursor = cursor + d;
                            emitted += 1;
                        }
                    }
                } else if mode == 1 {
                    let gap = durs[rng.gen_range(0, durs.len())];
                    cursor = cursor + gap;
                    let p = (p_lo + rng.gen_range(0, p_hi - p_lo)) as i32;
                    let d = durs[rng.gen_range(0, durs.len())];
                    let vel = (40 + rng.gen_range(0, 80)) as u8;
                    m.add_note(EventNote::new(p, "Piano", cursor, d, vel));
                    cursor = cursor + d;
                    emitted += 1;
                } else {
                    let p = (p_lo + rng.gen_range(0, p_hi - p_lo)) as i32;
                    let d = durs[rng.gen_range(0, durs.len())];
                    let vel = (40 + rng.gen_range(0, 80)) as u8;
                    m.add_note(EventNote::new(p, "Piano", cursor, d, vel));
                    cursor = cursor + d;
                    emitted += 1;
                }
            }
        }

        m
    }

    #[test]
    fn fuzz_500_polyphonic_scores_six_way_lossless_roundtrip() {
        let mut rng = XorShift64(0xDEAD_BEEF_CAFE_2026);
        let bounds = AuditoryBounds::default();

        for seed_id in 0..500 {
            let orig = generate_random_polyphonic_score(&mut rng, seed_id);
            let val_rep = orig.validate(&bounds);
            assert!(
                val_rep.is_valid(),
                "seed #{seed_id} generated invalid MusicalSet: {:?}",
                val_rep.diagnostics
            );

            // 1. MIDI
            let midi_b = encode_midi(&orig).expect("midi enc");
            let dec_midi = decode_midi(&midi_b).expect("midi dec");
            assert_exact_roundtrip(&format!("seed#{seed_id}/MIDI"), &orig, &dec_midi);

            // 2. MusicXML
            let xml_s = MusicXml::encode(&orig).expect("xml enc");
            let dec_xml = MusicXml::decode(&xml_s).expect("xml dec");
            assert_exact_roundtrip(&format!("seed#{seed_id}/MusicXML"), &orig, &dec_xml);

            // 3. WSNL
            let wsnl_s = Wsnl::encode(&orig).expect("wsnl enc");
            let dec_wsnl = Wsnl::decode(&wsnl_s).expect("wsnl dec");
            assert_exact_roundtrip(&format!("seed#{seed_id}/WSNL"), &orig, &dec_wsnl);

            // 4. SBML-LDE
            let sbml_s = SbmlLde::encode(&orig).expect("sbml enc");
            let dec_sbml = SbmlLde::decode(&sbml_s).expect("sbml dec");
            assert_exact_roundtrip(&format!("seed#{seed_id}/SBML"), &orig, &dec_sbml);

            // 5. MLL (cycle through all 3 Hungarian presets)
            let preset = match seed_id % 3 {
                0 => VoicePreset::Baroque,
                1 => VoicePreset::Classical,
                _ => VoicePreset::Romantic,
            };
            let mll_cfg = MllEncodeConfig {
                preset,
                ..MllEncodeConfig::default()
            };
            let mll_s = encode_mll_with_config(&orig, &mll_cfg).expect("mll enc");
            let dec_mll = Mll::decode(&mll_s).unwrap_or_else(|err| {
                panic!("seed#{seed_id}/MLL decode error: {err:?}\nSOURCE:\n{mll_s}");
            });
            assert_exact_roundtrip(&format!("seed#{seed_id}/MLL({preset:?})"), &orig, &dec_mll);

            // 6. GML
            let gml_s = Gml::encode(&orig).expect("gml enc");
            let dec_gml = Gml::decode(&gml_s).expect("gml dec");
            assert_exact_roundtrip(&format!("seed#{seed_id}/GML"), &orig, &dec_gml);
        }
    }

    #[test]
    fn twelve_hop_chained_translation_zero_drift() {
        let mut rng = XorShift64(0x9988_7766_5544_3322);
        for trial in 0..25 {
            let orig = generate_random_polyphonic_score(&mut rng, trial);
            // 2 complete revolutions through all 6 codecs = 12 consecutive translations!
            let mut cur = orig.clone();
            for _ in 0..2 {
                cur = decode_midi(&encode_midi(&cur).unwrap()).unwrap();
                cur = MusicXml::decode(&MusicXml::encode(&cur).unwrap()).unwrap();
                cur = Wsnl::decode(&Wsnl::encode(&cur).unwrap()).unwrap();
                cur = SbmlLde::decode(&SbmlLde::encode(&cur).unwrap()).unwrap();
                cur = Mll::decode(&Mll::encode(&cur).unwrap()).unwrap();
                cur = Gml::decode(&Gml::encode(&cur).unwrap()).unwrap();
            }
            assert_exact_roundtrip(&format!("12-Hop/trial#{trial}"), &orig, &cur);
        }
    }

    #[test]
    fn multi_instrument_ensemble_five_way_roundtrip() {
        let mut ens = MusicalSet::new();
        ens.register_instrument(Instrument::piano());
        ens.register_instrument(Instrument::guitar());
        ens.register_instrument(Instrument::organ_church());
        ens.register_instrument(Instrument::harp());

        let q = Rational::new(1, 4).unwrap();
        let h = Rational::new(1, 2).unwrap();

        ens.add_note(EventNote::new(60, "Piano", Rational::ZERO, q, 80));
        ens.add_note(EventNote::new(67, "Piano", q, h, 92));
        ens.add_note(EventNote::new(52, "Guitar", Rational::ZERO, h, 74));
        ens.add_note(EventNote::new(59, "Guitar", h, h, 78));
        ens.add_note(EventNote::new(48, "OrganChurch", Rational::ZERO, Rational::ONE, 88));
        ens.add_note(EventNote::new(72, "Harp", q, q, 64));
        ens.add_note(EventNote::new(76, "Harp", h, q, 68));

        assert!(ens.validate(&AuditoryBounds::default()).is_valid());

        assert_exact_roundtrip("Ensemble/MIDI", &ens, &decode_midi(&encode_midi(&ens).unwrap()).unwrap());
        assert_exact_roundtrip("Ensemble/MusicXML", &ens, &MusicXml::decode(&MusicXml::encode(&ens).unwrap()).unwrap());
        assert_exact_roundtrip("Ensemble/WSNL", &ens, &Wsnl::decode(&Wsnl::encode(&ens).unwrap()).unwrap());
        assert_exact_roundtrip("Ensemble/SBML", &ens, &SbmlLde::decode(&SbmlLde::encode(&ens).unwrap()).unwrap());
        assert_exact_roundtrip("Ensemble/GML", &ens, &Gml::decode(&Gml::encode(&ens).unwrap()).unwrap());
    }

    #[test]
    fn edge_cases_silence_drone_multibar_ties_and_volta_dc_fine() {
        let empty = MusicalSet::new();
        assert!(empty.is_silence());
        assert!(decode_midi(&encode_midi(&empty).unwrap()).unwrap().is_silence());
        assert!(MusicXml::decode(&MusicXml::encode(&empty).unwrap()).unwrap().is_silence());
        assert!(Wsnl::decode(&Wsnl::encode(&empty).unwrap()).unwrap().is_silence());
        assert!(SbmlLde::decode(&SbmlLde::encode(&empty).unwrap()).unwrap().is_silence());
        assert!(Mll::decode(&Mll::encode(&empty).unwrap()).unwrap().is_silence());
        assert!(Gml::decode(&Gml::encode(&empty).unwrap()).unwrap().is_silence());

        let mut drone = MusicalSet::new();
        drone.add_note(EventNote::new(
            60,
            "OrganChurch",
            Rational::ZERO,
            Rational::new(11, 4).unwrap(),
            84,
        ));
        assert_eq!(drone.vocabulary_cardinality(), 1);
        assert_exact_roundtrip("Drone/MIDI", &drone, &decode_midi(&encode_midi(&drone).unwrap()).unwrap());
        assert_exact_roundtrip("Drone/MusicXML", &drone, &MusicXml::decode(&MusicXml::encode(&drone).unwrap()).unwrap());
        assert_exact_roundtrip("Drone/WSNL", &drone, &Wsnl::decode(&Wsnl::encode(&drone).unwrap()).unwrap());
        assert_exact_roundtrip("Drone/SBML", &drone, &SbmlLde::decode(&SbmlLde::encode(&drone).unwrap()).unwrap());
        assert_exact_roundtrip("Drone/MLL", &drone, &Mll::decode(&Mll::encode(&drone).unwrap()).unwrap());
        assert_exact_roundtrip("Drone/GML", &drone, &Gml::decode(&Gml::encode(&drone).unwrap()).unwrap());

        let volta_wsnl = r#"
        SCORE TEMPO=120 {
          PART "Piano" {
            STAFF id="upper" CLEF=G {
              MEASURE id="m1" TIME=4/4 REPEAT="start" {
                VOICE id="v1" {
                  NOTE PITCH=C5 DURATION=1 DYNAMIC=mf;
                }
              }
              MEASURE id="m2" VOLTA=1 REPEAT="end" {
                VOICE id="v1" {
                  NOTE PITCH=D5 DURATION=1;
                }
              }
              MEASURE id="m3" VOLTA=2 {
                VOICE id="v1" {
                  NOTE PITCH=E5 DURATION=1;
                }
              }
            }
          }
        }
        "#;
        let dec_v = Wsnl::decode(volta_wsnl).expect("valid volta WSNL");
        let pitches: Vec<i32> = dec_v.norm_song().into_iter().map(|ev| ev.pitch).collect();
        assert_eq!(pitches, vec![72, 74, 72, 76]);
    }

    #[test]
    fn gml_combined_pitch_time_velocity_transformed_loop_discovery() {
        let mut m = MusicalSet::new();
        let q = Rational::new(1, 4).unwrap();
        let e = Rational::new(1, 8).unwrap();
        let mut t = Rational::ZERO;

        for _ in 0..2 {
            for p in [60, 64, 67] {
                m.add_note(EventNote::new(p, "Piano", t, q, 70));
                t = t + q;
            }
        }
        for _ in 0..2 {
            for p in [62, 66, 69] {
                m.add_note(EventNote::new(p, "Piano", t, e, 90));
                t = t + e;
            }
        }

        let (score, text, report) = analyze_and_encode(&m);
        assert_eq!(report.loops.len(), 2);
        assert_eq!(report.loops[0].pitch_shift, Some(2));
        assert_eq!(report.loops[0].duration_scale, Some(Rational::new(1, 2).unwrap()));
        assert_eq!(report.loops[0].velocity_shift, Some(20));
        assert!(gml_val::validate_gml(&score).is_valid());

        let dec = Gml::decode(&text).expect("decode transformed GML");
        assert_exact_roundtrip("GML/TransformedScale", &m, &dec);
    }

    #[test]
    fn mll_rel_invariance_across_polyphonic_and_monophonic_scores() {
        let mut rng = XorShift64(0x1234_5678_9ABC_DEF0);
        let cfg = MllEncodeConfig {
            relative: true,
            ..MllEncodeConfig::default()
        };

        for seed_id in 0..30 {
            let mut m = generate_random_polyphonic_score(&mut rng, seed_id);
            // Uniform velocity so MLL_rel (which omits absolute velocity) is also exact on dynamic contour
            for ev in &mut m.notes {
                ev.velocity = 80;
            }
            let tr = m.transpose_uniform(5);
            let sc = m.scale_tempo(Rational::new(3, 2).unwrap()).unwrap();
            let both = tr.scale_tempo(Rational::new(1, 2).unwrap()).unwrap();

            let s0 = encode_mll_with_config(&m, &cfg).unwrap();
            assert_eq!(s0, encode_mll_with_config(&tr, &cfg).unwrap());
            assert_eq!(s0, encode_mll_with_config(&sc, &cfg).unwrap());
            assert_eq!(s0, encode_mll_with_config(&both, &cfg).unwrap());

            let dec = Mll::decode(&s0).expect("decode polyphonic MLL_rel");
            let orig_ev: Vec<EventNote> = m.norm_song().into_iter().cloned().collect();
            let dec_ev: Vec<EventNote> = dec.norm_song().into_iter().cloned().collect();
            assert_eq!(orig_ev.len(), dec_ev.len());
            let inv0 = compute_invariants(&orig_ev, Some(&m), 5);
            let inv1 = compute_invariants(&dec_ev, Some(&dec), 5);
            assert!(is_musically_isomorphic(&inv0, &inv1));
            assert_eq!(cognitive_edit_distance(&inv0, &inv1, &CogDistConfig::default()), 0.0);

            let sk = extract_skeleton(&m, &SkeletonConfig::default());
            assert!(!sk.is_empty());
        }
    }

    #[test]
    fn malformed_and_adversarial_inputs_never_panic() {
        let garbage_bytes: &[&[u8]] = &[
            b"",
            b"MThd",
            b"MThd\x00\x00\x00\x06\x00\x01\x00\x01\x00\x00",
            b"MThd\x00\x00\x00\x06\x00\x01\x00\x01\x80\x00",
            b"MThd\x00\x00\x00\x06\x00\x01\x00\x01\x01\xE0MTrk\x00\x00\x00\xFF\xFF\xFF",
            &[0xFF; 64],
        ];
        for g in garbage_bytes {
            let _ = decode_midi(g);
        }

        let garbage_text = [
            "",
            "   \n\t  ",
            "{{{{}}}}((((()))))[[[]]]",
            "SCORE { PART \"unterminated",
            "TEMPO 0; BLOCK_WIDTH 0; INSTRUMENT Piano { BLOCK #1 { C4: (0,9); } }",
            "@: : : : : ()()(",
            "page P { loop @L { @a: Z99 0/0 999; } repeat abc transform @; }",
            "<score-partwise><part><measure><note><duration>-99999999999999999999</duration></note>",
            "<!-- unclosed comment",
        ];
        for txt in garbage_text {
            let _ = Wsnl::decode(txt);
            let _ = SbmlLde::decode(txt);
            let _ = Mll::decode(txt);
            let _ = Gml::decode(txt);
            let _ = MusicXml::decode(txt);
        }

        // 200 random binary payloads for MIDI parser (anti-panic / anti-OOM)
        let mut rng = XorShift64(0xBAD_C0DE_5EED_9999);
        for _ in 0..200 {
            let blen = rng.gen_range(0, 128);
            let mut buf = Vec::with_capacity(blen);
            for _ in 0..blen {
                buf.push((rng.next_u64() & 0xFF) as u8);
            }
            let _ = decode_midi(&buf);
        }

        // 200 adversarial symbol-heavy ASCII strings for all 5 text parsers
        let alphabet = b" \n\t{}()[]<>:;,@#/-=->=>-->\"0123456789ABCDEFGabcdefg._*+!?";
        for _ in 0..200 {
            let slen = rng.gen_range(1, 160);
            let mut s = String::with_capacity(slen);
            for _ in 0..slen {
                let ch = alphabet[rng.gen_range(0, alphabet.len())] as char;
                s.push(ch);
            }
            let _ = Wsnl::decode(&s);
            let _ = SbmlLde::decode(&s);
            let _ = Mll::decode(&s);
            let _ = Gml::decode(&s);
            let _ = MusicXml::decode(&s);
        }
    }

    #[test]
    fn complete_appendix_i_diagnostic_matrix_coverage() {
        let mut bad_core = MusicalSet::new();
        bad_core.tempo_bpm = Rational::from_int(400);
        bad_core.add_note(EventNote::new(10, "Piano", Rational::ZERO, Rational::ONE, 80));
        bad_core.add_note(EventNote::new(60, "Piano", Rational::ZERO, Rational::ONE, 80));
        bad_core.add_note(EventNote::new(60, "Piano", Rational::ZERO, Rational::ONE, 80));
        bad_core.add_note(EventNote::new(60, "Piano", Rational::new(1, 2).unwrap(), Rational::ONE, 80));
        bad_core.add_note(EventNote::new(140, "Piano", Rational::from_int(3), Rational::ONE, 80));
        bad_core.add_note(EventNote::new(64, "Piano", Rational::from_int(4), Rational::ZERO, 80));
        bad_core.add_note(EventNote::new(65, "Piano", Rational::from_int(5), Rational::ONE, 200));
        bad_core.add_note(EventNote::new(25, "Piano", Rational::from_int(6), Rational::ONE, 80));

        let rep_core = bad_core.validate(&AuditoryBounds::default());
        for expected in [
            DiagCode::EG001, DiagCode::EG002, DiagCode::EG003, DiagCode::EG004,
            DiagCode::EG005, DiagCode::EG006, DiagCode::WG001, DiagCode::WG002,
        ] {
            assert!(rep_core.diagnostics.iter().any(|d| d.code == expected), "Missing {expected:?}");
        }

        let bad_wsnl = r#"
        SCORE {
          PART "Piano" {
            STAFF id="s1" CLEF=G {
              MEASURE id="m1" JUMP="nonexistent" {
                VOICE id="v1" { NOTE PITCH=C2 DURATION=0.5 TIE=start; }
                VOICE id="v1" { NOTE PITCH=C5 DURATION=0.5; }
              }
              MEASURE id="m2" TIME=4/4 {
                VOICE id="v1" { NOTE PITCH=D5 DURATION=0.5; }
              }
            }
          }
        }
        "#;
        let rep_w = validate_score(&wsnl_parser::parse_wsnl(bad_wsnl).unwrap());
        for expected in [
            DiagCode::EW001, DiagCode::EW002, DiagCode::EW003, DiagCode::EW004,
            DiagCode::EW005, DiagCode::EW006, DiagCode::WW001,
        ] {
            assert!(rep_w.diagnostics.iter().any(|d| d.code == expected), "Missing {expected:?}");
        }

        assert!(sbml_parser::parse_sbml("TEMPO 1/4;\nTEMPO 1/4;\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == DiagCode::ES008));

        let bad_sbml = r#"
        TEMPO 1/4;
        BLOCK_WIDTH 4;
        INSTRUMENT Piano {
          BLOCK #1 {
            C4: (3,1), (2,1), [], [];
            D4: (1,0), (2,1), (1,0), (1,1);
            E4: [], [];
          }
          BLOCK #3 {
            C4: [], [], [], [];
          }
        }
        "#;
        let rep_s = validate_sbml(&sbml_parser::parse_sbml(bad_sbml).unwrap());
        for expected in [
            DiagCode::ES001, DiagCode::ES002, DiagCode::ES003, DiagCode::ES004,
            DiagCode::ES005, DiagCode::ES006, DiagCode::ES007,
        ] {
            assert!(rep_s.diagnostics.iter().any(|d| d.code == expected), "Missing {expected:?}");
        }

        let bad_mll = ": C4: 1/4\n@A\n1: C4: 1/2\n@A: 1: C6: 1/4\n@Missing: 2: D4: 1/4\n";
        let (_, rep_m) = mll_decode_rep(&mll_parser::parse_mll(bad_mll).unwrap());
        for expected in [DiagCode::EM001, DiagCode::EM004, DiagCode::EM005, DiagCode::WM001] {
            assert!(rep_m.diagnostics.iter().any(|d| d.code == expected), "Missing {expected:?}");
        }

        let bad_gml = r#"
        page P1 {
          @start: rest 1/4;
          @dup: C4 1/4;
          @dup: D4 1/4;
          loop @L1 { @a: E4 1/4; @b: F4 1/4; @a -> @b; } repeat 2 transform @L2;
          loop @L2 { @c: G4 1/4; @c -> @c; } repeat 2;
          @start -> @a;
          @b -> @ghost;
          @b -> @other_page_v;
          @fin: C4 1/4 dead;
        }
        page P2 {
          @other_page_v: D4 1/4;
          @other_page_v -> @other_page_v;
        }
        "#;
        let rep_g = gml_val::validate_gml(&gml_parser::parse_gml(bad_gml).unwrap());
        for expected in [
            DiagCode::EGML001, DiagCode::EGML002, DiagCode::EGML003, DiagCode::EGML004,
            DiagCode::EGML005, DiagCode::EGML006, DiagCode::WGML001,
        ] {
            assert!(rep_g.diagnostics.iter().any(|d| d.code == expected), "Missing {expected:?}");
        }
    }

    #[test]
    fn ffi_null_pointer_and_cross_format_safety() {
        unsafe {
            let ver = CStr::from_ptr(musir_version()).to_str().unwrap();
            assert_eq!(ver, "1.0.0");

            assert!(musir_convert_text(ptr::null(), ptr::null(), ptr::null()).is_null());
            assert!(musir_render_gml_svg(ptr::null(), ptr::null()).is_null());
            assert!(musir_cognitive_distance(ptr::null(), ptr::null(), ptr::null(), ptr::null()) < 0.0);
            musir_free_string(ptr::null_mut());

            let f_bad = CString::new("unknown_fmt").unwrap();
            let f_mll = CString::new("mll").unwrap();
            let f_gml = CString::new("gml").unwrap();
            let f_xml = CString::new("musicxml").unwrap();
            let f_sbml = CString::new("sbml").unwrap();
            let src = CString::new("1: C4: 1/4\n1: E4: 1/4\n1: G4: 1/4\n").unwrap();

            assert!(musir_convert_text(f_bad.as_ptr(), f_gml.as_ptr(), src.as_ptr()).is_null());

            let gml_p = musir_convert_text(f_mll.as_ptr(), f_gml.as_ptr(), src.as_ptr());
            assert!(!gml_p.is_null());
            let sbml_p = musir_convert_text(f_gml.as_ptr(), f_sbml.as_ptr(), gml_p);
            assert!(!sbml_p.is_null());
            let xml_p = musir_convert_text(f_sbml.as_ptr(), f_xml.as_ptr(), sbml_p);
            assert!(!xml_p.is_null());

            let dist = musir_cognitive_distance(f_mll.as_ptr(), src.as_ptr(), f_xml.as_ptr(), xml_p);
            assert!((dist - 0.0).abs() < 1e-9);

            let svg_p = musir_render_gml_svg(f_xml.as_ptr(), xml_p);
            assert!(!svg_p.is_null());
            let svg_s = CStr::from_ptr(svg_p).to_str().unwrap();
            assert!(svg_s.starts_with("<svg"));

            musir_free_string(gml_p);
            musir_free_string(sbml_p);
            musir_free_string(xml_p);
            musir_free_string(svg_p);
        }
    }

    #[test]
    fn symphony_20k_notes_six_way_stress_test() {
        let mut sym = MusicalSet::new();
        let e = Rational::new(1, 8).unwrap();
        let mut t = Rational::ZERO;
        let motifs = [[60, 64, 67, 72], [65, 69, 72, 77], [67, 71, 74, 79], [60, 64, 67, 64]];
        let target = 20_000usize;
        let mut count = 0usize;
        let mut blk = 0usize;
        while count < target {
            let pat = motifs[blk % motifs.len()];
            for _ in 0..4 {
                for &p in &pat {
                    if count >= target {
                        break;
                    }
                    sym.add_note(EventNote::new(p, "Piano", t, e, 84));
                    sym.add_note(EventNote::new(p - 12, "Piano", t, e, 72));
                    count += 2;
                    t = t + e;
                }
            }
            blk += 1;
        }
        assert_eq!(sym.notes.len(), 20_000);

        assert_exact_roundtrip("Symphony20k/MIDI", &sym, &decode_midi(&encode_midi(&sym).unwrap()).unwrap());
        assert_exact_roundtrip("Symphony20k/MusicXML", &sym, &MusicXml::decode(&MusicXml::encode(&sym).unwrap()).unwrap());
        assert_exact_roundtrip("Symphony20k/WSNL", &sym, &Wsnl::decode(&Wsnl::encode(&sym).unwrap()).unwrap());
        assert_exact_roundtrip("Symphony20k/SBML", &sym, &SbmlLde::decode(&SbmlLde::encode(&sym).unwrap()).unwrap());
        assert_exact_roundtrip("Symphony20k/MLL", &sym, &Mll::decode(&Mll::encode(&sym).unwrap()).unwrap());
        assert_exact_roundtrip("Symphony20k/GML", &sym, &Gml::decode(&Gml::encode(&sym).unwrap()).unwrap());
    }

    #[test]
    fn real_world_midi_running_status_overlap_and_vel0_note_off() {
        // Hand-crafted SMF Type 0 binary exercising:
        // - Running Status (omitted 0x90 status byte on subsequent events)
        // - Note-On with velocity 0 acting as Note-Off
        // - Self-overlapping Note-On on pitch 60 (must auto-close per Axiom 5!)
        // - Tempo meta event (100 BPM = 600,000 us/qn = 0x0927C0)
        let mut trk: Vec<u8> = Vec::new();
        // Tempo 100 BPM
        trk.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x09, 0x27, 0xC0]);
        // Program change ch 0 -> 25 (Guitar)
        trk.extend_from_slice(&[0x00, 0xC0, 25]);
        // t=0: NoteOn ch0, C4 (60), vel=90
        trk.extend_from_slice(&[0x00, 0x90, 60, 90]);
        // t=240 (1/8): Running status NoteOn ch0, C4 (60), vel=100 (self-overlap -> closes first note at t=240!)
        trk.extend_from_slice(&[0x81, 0x70, 60, 100]);
        // t=480 (1/4): Running status NoteOn ch0, C4 (60), vel=0 (vel-0 NoteOff!)
        trk.extend_from_slice(&[0x81, 0x70, 60, 0]);
        // End of track
        trk.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);

        let mut smf: Vec<u8> = Vec::new();
        smf.extend_from_slice(b"MThd");
        smf.extend_from_slice(&6u32.to_be_bytes());
        smf.extend_from_slice(&0u16.to_be_bytes()); // Type 0
        smf.extend_from_slice(&1u16.to_be_bytes()); // 1 track
        smf.extend_from_slice(&480u16.to_be_bytes()); // 480 TPQ
        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(trk.len() as u32).to_be_bytes());
        smf.extend_from_slice(&trk);

        let dec = decode_midi(&smf).expect("decode raw SMF Type 0");
        assert_eq!(dec.tempo_bpm, Rational::from_int(100));
        assert_eq!(dec.notes.len(), 2);
        // Must satisfy Axiom 5 (non-interference) cleanly!
        assert!(dec.validate(&AuditoryBounds::default()).is_valid());
        assert_eq!(dec.notes[0].onset, Rational::ZERO);
        assert_eq!(dec.notes[0].duration, Rational::new(1, 8).unwrap());
        assert_eq!(dec.notes[1].onset, Rational::new(1, 8).unwrap());
        assert_eq!(dec.notes[1].duration, Rational::new(1, 8).unwrap());
    }
}
