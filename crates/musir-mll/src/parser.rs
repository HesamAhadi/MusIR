use musir_core::{
    dynamic_mark_to_velocity, parse_abs_pitch, DiagCode, Diagnostic, Rational,
};

use crate::ast::{BranchItem, DurSpec, MllProgram, MllStmt, PitchSpec};

fn strip_comment(line: &str) -> &str {
    if let Some(idx) = line.find("//") {
        &line[..idx]
    } else {
        line
    }
}

fn parse_pitch_spec(s: &str, line: usize) -> Result<PitchSpec, Diagnostic> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("rest") {
        return Ok(PitchSpec::Rest);
    }
    if (t.starts_with('+') || t.starts_with('-')) && t.len() > 1 {
        let delta: i32 = t.parse().map_err(|_| {
            Diagnostic::new(
                DiagCode::EM001,
                format!("line {line}"),
                format!("Invalid relative pitch interval '{t}'."),
            )
        })?;
        return Ok(PitchSpec::Rel(delta));
    }
    if let Some(p) = parse_abs_pitch(t) {
        return Ok(PitchSpec::Abs(p));
    }
    if let Ok(midi) = t.parse::<i32>() {
        return Ok(PitchSpec::Abs(midi));
    }
    Err(Diagnostic::new(
        DiagCode::EG001,
        format!("line {line}"),
        format!("Invalid MLL pitch specifier '{t}'."),
    ))
}

fn parse_dur_and_vel(s: &str, line: usize) -> Result<(Option<DurSpec>, Option<u8>), Diagnostic> {
    let t = s.trim().trim_end_matches(';').trim();
    if t.is_empty() {
        return Ok((None, None));
    }

    // Support optional velocity suffix: "[96]" or whitespace-separated dynamic/number
    let (dur_part, vel_part) = if let Some(b_idx) = t.find('[') {
        let d = t[..b_idx].trim();
        let rest = t[b_idx + 1..].trim();
        let v_str = rest.strip_suffix(']').unwrap_or(rest).trim();
        (d, Some(v_str))
    } else {
        let mut parts = t.split_whitespace();
        let first = parts.next().unwrap_or("");
        let second = parts.next();
        (first, second)
    };

    let dur = if dur_part.is_empty() {
        None
    } else if let Some(scale_s) = dur_part.strip_prefix('*') {
        let r = Rational::parse_str(scale_s).map_err(|e| {
            Diagnostic::new(
                DiagCode::EG004,
                format!("line {line}"),
                format!("Invalid MLL relative duration scaling '*{scale_s}': {e}"),
            )
        })?;
        if !r.is_positive() {
            return Err(Diagnostic::new(
                DiagCode::EG004,
                format!("line {line}"),
                format!("Duration scaling must be strictly positive, found '{dur_part}'."),
            ));
        }
        Some(DurSpec::Scale(r))
    } else {
        let r = Rational::parse_str(dur_part).map_err(|e| {
            Diagnostic::new(
                DiagCode::EG004,
                format!("line {line}"),
                format!("Invalid MLL duration '{dur_part}': {e}"),
            )
        })?;
        if !r.is_positive() {
            return Err(Diagnostic::new(
                DiagCode::EG004,
                format!("line {line}"),
                format!("Duration must be strictly positive, found '{dur_part}'."),
            ));
        }
        Some(DurSpec::Abs(r))
    };

    let vel = if let Some(vs) = vel_part {
        let v = dynamic_mark_to_velocity(vs)
            .or_else(|| vs.parse::<u8>().ok())
            .ok_or_else(|| {
                Diagnostic::new(
                    DiagCode::EG005,
                    format!("line {line}"),
                    format!("Invalid velocity/dynamic specifier '{vs}'."),
                )
            })?;
        if v > 127 {
            return Err(Diagnostic::new(
                DiagCode::EG005,
                format!("line {line}"),
                format!("Velocity {v} exceeds 127."),
            ));
        }
        Some(v)
    } else {
        None
    };

    Ok((dur, vel))
}

/// Split top-level comma-separated branch items (ignoring commas inside parentheses).
fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                let slice = s[start..idx].trim();
                if !slice.is_empty() {
                    parts.push(slice);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

fn parse_branch_item(raw: &str, line: usize) -> Result<BranchItem, Diagnostic> {
    let open = raw.find('(').ok_or_else(|| {
        Diagnostic::new(
            DiagCode::EM001,
            format!("line {line}"),
            format!("Expected '(' in branch item '{raw}'."),
        )
    })?;
    let close = raw.rfind(')').ok_or_else(|| {
        Diagnostic::new(
            DiagCode::EM001,
            format!("line {line}"),
            format!("Missing ')' in branch item '{raw}'."),
        )
    })?;
    let vid_str = raw[..open].trim();
    let voice_id: usize = vid_str.parse().map_err(|_| {
        Diagnostic::new(
            DiagCode::EM004,
            format!("line {line}"),
            format!("Invalid VoiceID '{vid_str}' in branch item."),
        )
    })?;
    if voice_id == 0 {
        return Err(Diagnostic::new(
            DiagCode::EM004,
            format!("line {line}"),
            "VoiceID must be >= 1.",
        ));
    }
    let inner = raw[open + 1..close].trim();
    let (pitches_str, dur_str) = match inner.split_once(':') {
        Some((p, d)) => (p.trim(), d.trim()),
        None => (inner, ""),
    };
    let mut pitches = Vec::new();
    for ps in pitches_str.split(',') {
        let pt = ps.trim();
        if !pt.is_empty() {
            pitches.push(parse_pitch_spec(pt, line)?);
        }
    }
    if pitches.is_empty() {
        return Err(Diagnostic::new(
            DiagCode::EM001,
            format!("line {line}"),
            format!("Branch item '{raw}' contains no pitch specifiers."),
        ));
    }
    let (duration, velocity) = parse_dur_and_vel(dur_str, line)?;
    Ok(BranchItem {
        voice_id,
        pitches,
        duration,
        velocity,
    })
}

pub fn parse_mll(source: &str) -> Result<MllProgram, Vec<Diagnostic>> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut bpm = None;
    let mut instrument = None;
    let mut relative_mode = false;
    let mut statements = Vec::new();
    let mut errors = Vec::new();

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_comment(raw_line).trim().trim_end_matches(';').trim();
        if line.is_empty() {
            continue;
        }

        // Optional metadata directives
        if let Some(rest) = line.strip_prefix("BPM ") {
            match Rational::parse_str(rest.trim()) {
                Ok(r) if r.is_positive() => bpm = Some(r),
                _ => errors.push(Diagnostic::new(
                    DiagCode::WG002,
                    format!("line {line_no}"),
                    format!("Invalid BPM directive '{line}'."),
                )),
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("INSTRUMENT ") {
            let name = rest.trim().trim_matches('"').to_string();
            if !name.is_empty() {
                instrument = Some(name);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("MODE ") {
            let m = rest.trim();
            if m.eq_ignore_ascii_case("REL") || m.eq_ignore_ascii_case("RELATIVE") {
                relative_mode = true;
            } else if m.eq_ignore_ascii_case("ABS") || m.eq_ignore_ascii_case("ABSOLUTE") {
                relative_mode = false;
            }
            continue;
        }

        match parse_statement(line, line_no) {
            Ok(stmt) => statements.push(stmt),
            Err(d) => errors.push(d),
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(MllProgram {
        bpm,
        instrument,
        relative_mode,
        statements,
    })
}

fn parse_statement(line: &str, line_no: usize) -> Result<MllStmt, Diagnostic> {
    if let Some(after_at) = line.strip_prefix('@') {
        // Standalone NodeDecl: "@A"
        if !after_at.contains(':') {
            let name = after_at.trim();
            if name.is_empty() {
                return Err(Diagnostic::new(
                    DiagCode::EM001,
                    format!("line {line_no}"),
                    "Empty node identifier after '@'.",
                ));
            }
            return Ok(MllStmt::NodeDecl {
                name: name.to_string(),
                line: line_no,
            });
        }

        let (node_raw, rhs) = after_at.split_once(':').expect("checked");
        let node = node_raw.trim().to_string();
        let rhs_trim = rhs.trim();

        // Branch with node prefix: "@A: 1(C4:1/4), 2(rest:1/4)"
        if rhs_trim.contains('(') {
            let mut items = Vec::new();
            for chunk in split_top_level_commas(rhs_trim) {
                items.push(parse_branch_item(chunk, line_no)?);
            }
            return Ok(MllStmt::Branch {
                node: Some(node),
                items,
                line: line_no,
            });
        }

        // GotoNote: "@A: 2: G3: 1/2"
        let parts: Vec<&str> = rhs_trim.split(':').collect();
        if parts.len() < 2 {
            return Err(Diagnostic::new(
                DiagCode::EM001,
                format!("line {line_no}"),
                format!("Malformed goto statement '{line}'."),
            ));
        }
        let voice_id: usize = parts[0].trim().parse().map_err(|_| {
            Diagnostic::new(
                DiagCode::EM004,
                format!("line {line_no}"),
                format!("Invalid VoiceID '{}' in goto statement.", parts[0].trim()),
            )
        })?;
        let pitch = parse_pitch_spec(parts[1], line_no)?;
        let dur_raw = if parts.len() >= 3 { parts[2] } else { "" };
        let (duration, velocity) = parse_dur_and_vel(dur_raw, line_no)?;
        return Ok(MllStmt::GotoNote {
            node,
            voice_id,
            pitch,
            duration,
            velocity,
            line: line_no,
        });
    }

    // Branch without node prefix: "1(C4, E4, G4: 1/2)" or "1(C4:1/4), 2(E4:1/4)"
    if line.contains('(') {
        let mut items = Vec::new();
        for chunk in split_top_level_commas(line) {
            items.push(parse_branch_item(chunk, line_no)?);
        }
        return Ok(MllStmt::Branch {
            node: None,
            items,
            line: line_no,
        });
    }

    // SingleNote: "1: C4: 1/4" or implicit voice ": D4: 1/4"
    let parts: Vec<&str> = line.split(':').collect();
    if parts.len() < 2 {
        return Err(Diagnostic::new(
            DiagCode::EM001,
            format!("line {line_no}"),
            format!("Malformed MLL statement '{line}'."),
        ));
    }
    let v_raw = parts[0].trim();
    let voice_id = if v_raw.is_empty() {
        None
    } else {
        let v: usize = v_raw.parse().map_err(|_| {
            Diagnostic::new(
                DiagCode::EM004,
                format!("line {line_no}"),
                format!("Invalid VoiceID '{v_raw}'."),
            )
        })?;
        if v == 0 {
            return Err(Diagnostic::new(
                DiagCode::EM004,
                format!("line {line_no}"),
                "VoiceID must be >= 1.",
            ));
        }
        Some(v)
    };
    let pitch = parse_pitch_spec(parts[1], line_no)?;
    let dur_raw = if parts.len() >= 3 { parts[2] } else { "" };
    let (duration, velocity) = parse_dur_and_vel(dur_raw, line_no)?;

    Ok(MllStmt::SingleNote {
        voice_id,
        pitch,
        duration,
        velocity,
        line: line_no,
    })
}
