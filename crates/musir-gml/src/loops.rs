use std::collections::BTreeMap;

use musir_core::{format_abs_pitch, EventNote, MusicalSet, Rational};

use crate::ast::{
    DiscoveredLoop, EdgeKind, GmlDur, GmlEdge, GmlLoop, GmlPage, GmlPitch, GmlScore, GmlVertex,
    LoopDiscoveryReport,
};

/// True O(N log N) Counting-Sort Prefix-Doubling Suffix Array + O(N) Kasai LCP array.
pub fn build_suffix_array(tokens: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let n = tokens.len();
    if n == 0 {
        return (Vec::new(), Vec::new());
    }
    if n == 1 {
        return (vec![0], vec![0]);
    }

    let max_tok = tokens.iter().copied().max().unwrap_or(0);
    let mut classes = (max_tok + 1).max(n) + 1;

    let mut sa = vec![0usize; n];
    let mut rank: Vec<usize> = tokens.iter().map(|&t| t + 1).collect();
    let mut tmp_sa = vec![0usize; n];
    let mut tmp_rank = vec![0usize; n];
    let mut cnt = vec![0usize; classes];

    // Initial counting sort (k = 0)
    for &r in &rank {
        cnt[r] += 1;
    }
    for i in 1..classes {
        cnt[i] += cnt[i - 1];
    }
    for i in (0..n).rev() {
        let r = rank[i];
        cnt[r] -= 1;
        sa[cnt[r]] = i;
    }

    tmp_rank[sa[0]] = 1;
    let mut num_classes = 1usize;
    for i in 1..n {
        if rank[sa[i]] != rank[sa[i - 1]] {
            num_classes += 1;
        }
        tmp_rank[sa[i]] = num_classes;
    }
    rank.copy_from_slice(&tmp_rank);
    classes = num_classes + 1;

    // Prefix doubling with radix/counting sort
    let mut k = 1usize;
    while k < n && num_classes < n {
        let mut p = 0usize;
        for i in (n - k)..n {
            tmp_sa[p] = i;
            p += 1;
        }
        for &s in &sa {
            if s >= k {
                tmp_sa[p] = s - k;
                p += 1;
            }
        }

        cnt[..classes].fill(0);
        for &s in &tmp_sa {
            cnt[rank[s]] += 1;
        }
        for i in 1..classes {
            cnt[i] += cnt[i - 1];
        }
        for i in (0..n).rev() {
            let s = tmp_sa[i];
            let r = rank[s];
            cnt[r] -= 1;
            sa[cnt[r]] = s;
        }

        tmp_rank[sa[0]] = 1;
        num_classes = 1;
        for i in 1..n {
            let prev = sa[i - 1];
            let curr = sa[i];
            let prev_second = if prev + k < n { rank[prev + k] } else { 0 };
            let curr_second = if curr + k < n { rank[curr + k] } else { 0 };
            if rank[curr] != rank[prev] || curr_second != prev_second {
                num_classes += 1;
            }
            tmp_rank[curr] = num_classes;
        }
        rank.copy_from_slice(&tmp_rank);
        classes = num_classes + 1;
        k <<= 1;
    }

    // Kasai's O(N) LCP array
    let mut inv = vec![0usize; n];
    for (i, &s) in sa.iter().enumerate() {
        inv[s] = i;
    }
    let mut lcp = vec![0usize; n];
    let mut h = 0usize;
    for i in 0..n {
        let r = inv[i];
        if r > 0 {
            let j = sa[r - 1];
            while i + h < n && j + h < n && tokens[i + h] == tokens[j + h] {
                h += 1;
            }
            lcp[r] = h;
            h = h.saturating_sub(1);
        }
    }

    (sa, lcp)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct NoteStep {
    pitch: i32,
    duration: Rational,
    velocity: u8,
    ioi_next: Rational,
}

impl NoteStep {
    #[inline]
    fn matches_content(&self, other: &Self) -> bool {
        self.pitch == other.pitch
            && self.duration == other.duration
            && self.velocity == other.velocity
    }
}

#[derive(Debug, Clone)]
enum VoiceChunk {
    Single(NoteStep),
    Loop {
        motif: Vec<NoteStep>,
        repeat: u32,
        exit_ioi: Rational,
        transform_info: Option<(i32, Rational, i16)>,
    },
}

fn separate_voices(mut ev_list: Vec<&EventNote>) -> Vec<Vec<&EventNote>> {
    ev_list.sort_by(|a, b| a.onset.cmp(&b.onset).then_with(|| a.pitch.cmp(&b.pitch)));
    let mut voices: Vec<Vec<&EventNote>> = Vec::new();
    let mut ends: Vec<Rational> = Vec::new();

    for ev in ev_list {
        let mut best: Option<(usize, i32)> = None;
        for (vi, &end_t) in ends.iter().enumerate() {
            if end_t <= ev.onset {
                let last_p = voices[vi].last().map_or(ev.pitch, |ln| ln.pitch);
                let dist = (ev.pitch - last_p).abs();
                if best.is_none_or(|(_, bd)| dist < bd) {
                    best = Some((vi, dist));
                }
            }
        }
        if let Some((vi, _)) = best {
            voices[vi].push(ev);
            ends[vi] = ev.end_time();
        } else {
            voices.push(vec![ev]);
            ends.push(ev.end_time());
        }
    }
    voices
}

/// Strictly O(N log N) loop factorization using Counting-Sort SA + O(1) LCP repeat extraction.
fn factor_voice_into_chunks(steps: &[NoteStep]) -> Vec<VoiceChunk> {
    let n = steps.len();
    if n == 0 {
        return Vec::new();
    }

    let mut vocab: BTreeMap<NoteStep, usize> = BTreeMap::new();
    let mut tokens = Vec::with_capacity(n);
    for s in steps {
        let next_id = vocab.len();
        let id = *vocab.entry(s.clone()).or_insert(next_id);
        tokens.push(id);
    }
    let (sa, lcp) = build_suffix_array(&tokens);

    let mut best_at: Vec<Option<(usize, u32)>> = vec![None; n];

    // O(N) pass: every adjacent SA entry yields exact tandem repeat count in O(1)
    for r in 1..n {
        let l = lcp[r];
        if l == 0 {
            continue;
        }
        let a = sa[r - 1].min(sa[r]);
        let b = sa[r - 1].max(sa[r]);
        let period = b - a;
        if period == 0 || l + 1 < period {
            continue;
        }

        let mut reps = (1 + (l / period)) as u32;

        // O(1) check for one final repetition whose exit ioi_next differs from the cycle back-edge
        if l % period == period - 1 {
            let extra_end = a + ((reps as usize) + 1) * period;
            if extra_end <= n && steps[a + period - 1].matches_content(&steps[extra_end - 1]) {
                reps += 1;
            }
        }

        if reps >= 2 {
            let saved = (reps as usize - 1) * period;
            let replace = best_at[a].is_none_or(|(bp, br)| saved > (br as usize - 1) * bp);
            if replace {
                best_at[a] = Some((period, reps));
            }
        }
    }

    // Greedy partition with lightweight O(1)-guarded local fallback ONLY at uncovered positions
    let mut chunks = Vec::new();
    let mut i = 0usize;
    while i < n {
        let chosen = best_at[i].or_else(|| find_short_local_repeat(steps, &tokens, i));
        if let Some((period, reps)) = chosen {
            let end_idx = i + (reps as usize) * period;
            let motif = steps[i..i + period].to_vec();
            let exit_ioi = steps[end_idx - 1].ioi_next;
            chunks.push(VoiceChunk::Loop {
                motif,
                repeat: reps,
                exit_ioi,
                transform_info: None,
            });
            i = end_idx;
        } else {
            chunks.push(VoiceChunk::Single(steps[i].clone()));
            i += 1;
        }
    }

    // Link adjacent uniformly transformed loops (pitch shift, duration scale, velocity shift)
    for idx in 0..chunks.len().saturating_sub(1) {
        let link = match (&chunks[idx], &chunks[idx + 1]) {
            (
                VoiceChunk::Loop {
                    motif: m1,
                    exit_ioi: exit1,
                    ..
                },
                VoiceChunk::Loop { motif: m2, .. },
            ) => detect_uniform_transform(m1, m2, *exit1),
            _ => None,
        };
        if let Some(info) = link {
            if let VoiceChunk::Loop {
                ref mut transform_info,
                ..
            } = chunks[idx]
            {
                *transform_info = Some(info);
            }
        }
    }

    chunks
}

/// Fast local check (period 1..=8) for short repeats whose boundary exit IOI differed
/// and were not adjacent in the Suffix Array. Runs only at uncovered greedy positions.
fn find_short_local_repeat(
    steps: &[NoteStep],
    tokens: &[usize],
    start: usize,
) -> Option<(usize, u32)> {
    let n = steps.len();
    let max_p = ((n - start) / 2).min(8);
    let mut best: Option<(usize, u32)> = None;

    for period in 1..=max_p {
        if !steps[start].matches_content(&steps[start + period]) {
            continue;
        }
        let back_ioi = steps[start + period - 1].ioi_next;
        let mut reps = 1u32;
        while start + ((reps as usize) + 1) * period <= n {
            let cyc_start = start + (reps as usize) * period;
            let body_ok = period == 1
                || tokens[start..start + period - 1] == tokens[cyc_start..cyc_start + period - 1];
            let last_ok = steps[start + period - 1].matches_content(&steps[cyc_start + period - 1]);
            let prev_end = cyc_start - 1;
            let ioi_ok = steps[prev_end].ioi_next == back_ioi;
            if body_ok && last_ok && ioi_ok {
                reps += 1;
            } else {
                break;
            }
        }
        if reps >= 2 {
            let saved = (reps as usize - 1) * period;
            if best.is_none_or(|(bp, br)| saved > (br as usize - 1) * bp) {
                best = Some((period, reps));
            }
        }
    }
    best
}

fn detect_uniform_transform(
    m1: &[NoteStep],
    m2: &[NoteStep],
    exit1: Rational,
) -> Option<(i32, Rational, i16)> {
    if m1.len() != m2.len() || m1.is_empty() {
        return None;
    }
    if exit1 != m1[m1.len() - 1].ioi_next {
        return None;
    }

    let dp = m2[0].pitch - m1[0].pitch;
    let scale = m2[0].duration / m1[0].duration;
    let dv = i16::from(m2[0].velocity) - i16::from(m1[0].velocity);

    if dp == 0 && scale == Rational::ONE && dv == 0 {
        return None;
    }

    for (a, b) in m1.iter().zip(m2.iter()) {
        if b.pitch - a.pitch != dp {
            return None;
        }
        if b.duration != a.duration * scale {
            return None;
        }
        if i16::from(b.velocity) - i16::from(a.velocity) != dv {
            return None;
        }
        if b.ioi_next != a.ioi_next * scale {
            return None;
        }
    }

    Some((dp, scale, dv))
}

pub fn encode_to_gml_score(m_set: &MusicalSet) -> (GmlScore, LoopDiscoveryReport) {
    let mut by_inst: BTreeMap<String, Vec<&EventNote>> = BTreeMap::new();
    for ev in &m_set.notes {
        by_inst.entry(ev.instrument.clone()).or_default().push(ev);
    }

    let mut pages = Vec::new();
    let mut report = LoopDiscoveryReport {
        original_notes: m_set.notes.len(),
        graph_vertices: 0,
        loops: Vec::new(),
    };

    for (inst_name, ev_list) in by_inst {
        let voices = separate_voices(ev_list);
        let mut page = GmlPage {
            instrument: inst_name.clone(),
            vertices: Vec::new(),
            edges: Vec::new(),
            loops: Vec::new(),
            line: 1,
        };

        page.vertices.push(GmlVertex {
            label: "start".to_string(),
            pitch: GmlPitch::Rest,
            duration: GmlDur::Abs(Rational::new(1, 16).expect("valid")),
            velocity: 80,
            is_dead: false,
            loop_id: None,
            line: 1,
        });

        let mut v_counter = 0usize;
        let mut l_counter = 0usize;

        for (v_idx, voice_evs) in voices.iter().enumerate() {
            if voice_evs.is_empty() {
                continue;
            }
            let first_onset = voice_evs[0].onset;
            let mut steps = Vec::with_capacity(voice_evs.len());
            for k in 0..voice_evs.len() {
                let cur = voice_evs[k];
                let ioi = if k + 1 < voice_evs.len() {
                    voice_evs[k + 1].onset - cur.onset
                } else {
                    cur.duration
                };
                steps.push(NoteStep {
                    pitch: cur.pitch,
                    duration: cur.duration,
                    velocity: cur.velocity,
                    ioi_next: ioi,
                });
            }

            let chunks = factor_voice_into_chunks(&steps);

            let mut chunk_loop_names: Vec<Option<String>> = vec![None; chunks.len()];
            for (ci, ch) in chunks.iter().enumerate() {
                if matches!(ch, VoiceChunk::Loop { .. }) {
                    l_counter += 1;
                    chunk_loop_names[ci] = Some(format!("L{l_counter}"));
                }
            }

            let mut prev_tail: Option<(String, Rational, bool)> = None;

            for (ci, ch) in chunks.iter().enumerate() {
                let is_last_chunk = ci + 1 == chunks.len();

                match ch {
                    VoiceChunk::Single(st) => {
                        v_counter += 1;
                        let lbl = format!("v{v_counter}");
                        page.vertices.push(GmlVertex {
                            label: lbl.clone(),
                            pitch: GmlPitch::Abs(st.pitch),
                            duration: GmlDur::Abs(st.duration),
                            velocity: st.velocity,
                            is_dead: is_last_chunk,
                            loop_id: None,
                            line: 1,
                        });
                        if let Some((ref p_lbl, p_w, transformed)) = prev_tail {
                            if !transformed {
                                page.edges.push(GmlEdge {
                                    from: p_lbl.clone(),
                                    to: lbl.clone(),
                                    kind: EdgeKind::Sequential,
                                    weight: Some(p_w),
                                    is_continue: false,
                                    line: 1,
                                });
                            }
                        } else {
                            page.edges.push(GmlEdge {
                                from: "start".to_string(),
                                to: lbl.clone(),
                                kind: if first_onset.is_zero() {
                                    EdgeKind::Simultaneous
                                } else {
                                    EdgeKind::Sequential
                                },
                                weight: Some(first_onset),
                                is_continue: false,
                                line: 1,
                            });
                        }
                        prev_tail = Some((lbl, st.ioi_next, false));
                    }
                    VoiceChunk::Loop {
                        motif,
                        repeat,
                        exit_ioi,
                        transform_info,
                    } => {
                        let loop_name = chunk_loop_names[ci].clone().expect("loop name");
                        let transform_target = if transform_info.is_some() {
                            chunk_loop_names.get(ci + 1).cloned().flatten()
                        } else {
                            None
                        };

                        let loop_idx = page.loops.len();
                        let mut loop_verts = Vec::with_capacity(motif.len());

                        for st in motif {
                            v_counter += 1;
                            let lbl = format!("v{v_counter}");
                            loop_verts.push(lbl.clone());
                            page.vertices.push(GmlVertex {
                                label: lbl,
                                pitch: GmlPitch::Abs(st.pitch),
                                duration: GmlDur::Abs(st.duration),
                                velocity: st.velocity,
                                is_dead: false,
                                loop_id: Some(loop_idx),
                                line: 1,
                            });
                        }

                        for k in 0..motif.len() {
                            let from = loop_verts[k].clone();
                            let to = loop_verts[(k + 1) % motif.len()].clone();
                            page.edges.push(GmlEdge {
                                from,
                                to,
                                kind: EdgeKind::Sequential,
                                weight: Some(motif[k].ioi_next),
                                is_continue: false,
                                line: 1,
                            });
                        }

                        page.loops.push(GmlLoop {
                            name: loop_name.clone(),
                            vertices: loop_verts.clone(),
                            repeat: *repeat,
                            transform_target: transform_target.clone(),
                            line: 1,
                        });

                        report.loops.push(DiscoveredLoop {
                            instrument: inst_name.clone(),
                            voice_index: v_idx + 1,
                            label: loop_name,
                            motif_len: motif.len(),
                            repeat_count: *repeat,
                            transform_to: transform_target.clone(),
                            pitch_shift: transform_info.map(|(dp, _, _)| dp),
                            duration_scale: transform_info.map(|(_, sc, _)| sc),
                            velocity_shift: transform_info.map(|(_, _, dv)| dv),
                        });

                        let entry_lbl = loop_verts[0].clone();
                        let tail_lbl = loop_verts[loop_verts.len() - 1].clone();

                        if let Some((ref p_lbl, p_w, transformed)) = prev_tail {
                            if !transformed {
                                page.edges.push(GmlEdge {
                                    from: p_lbl.clone(),
                                    to: entry_lbl,
                                    kind: EdgeKind::Sequential,
                                    weight: Some(p_w),
                                    is_continue: false,
                                    line: 1,
                                });
                            }
                        } else {
                            page.edges.push(GmlEdge {
                                from: "start".to_string(),
                                to: entry_lbl,
                                kind: if first_onset.is_zero() {
                                    EdgeKind::Simultaneous
                                } else {
                                    EdgeKind::Sequential
                                },
                                weight: Some(first_onset),
                                is_continue: false,
                                line: 1,
                            });
                        }

                        prev_tail = Some((tail_lbl, *exit_ioi, transform_target.is_some()));
                    }
                }
            }
        }

        report.graph_vertices += page.vertices.len();
        pages.push(page);
    }

    (
        GmlScore {
            bpm: Some(m_set.tempo_bpm),
            pages,
        },
        report,
    )
}

pub fn format_gml(score: &GmlScore) -> String {
    use std::fmt::Write;

    let mut out = String::new();
    let _ = writeln!(out, "// MusIR Graphical Music Language (GML)");
    if let Some(bpm) = score.bpm {
        let _ = writeln!(out, "BPM {bpm};");
    }

    for page in &score.pages {
        let _ = writeln!(out, "page {} {{", page.instrument);

        let mut v_to_loop: BTreeMap<&str, usize> = BTreeMap::new();
        let mut verts_by_loop: Vec<Vec<&GmlVertex>> = vec![Vec::new(); page.loops.len()];
        for v in &page.vertices {
            if let Some(lid) = v.loop_id {
                v_to_loop.insert(v.label.as_str(), lid);
                verts_by_loop[lid].push(v);
            } else {
                write_vertex(&mut out, "  ", v);
            }
        }

        let mut edges_by_loop: Vec<Vec<&GmlEdge>> = vec![Vec::new(); page.loops.len()];
        let mut ext_edges: Vec<&GmlEdge> = Vec::new();
        for e in &page.edges {
            match (v_to_loop.get(e.from.as_str()), v_to_loop.get(e.to.as_str())) {
                (Some(&l1), Some(&l2)) if l1 == l2 => edges_by_loop[l1].push(e),
                _ => ext_edges.push(e),
            }
        }

        for (lid, lp) in page.loops.iter().enumerate() {
            let _ = writeln!(out, "  loop @{} {{", lp.name);
            for v in &verts_by_loop[lid] {
                write_vertex(&mut out, "    ", v);
            }
            for e in &edges_by_loop[lid] {
                write_edge(&mut out, "    ", e);
            }
            if let Some(ref tgt) = lp.transform_target {
                let _ = writeln!(out, "  }} repeat {} transform @{tgt};", lp.repeat);
            } else {
                let _ = writeln!(out, "  }} repeat {};", lp.repeat);
            }
        }

        for e in ext_edges {
            write_edge(&mut out, "  ", e);
        }

        let _ = writeln!(out, "}}");
    }

    out
}

fn write_vertex(out: &mut String, indent: &str, v: &GmlVertex) {
    use std::fmt::Write;
    let p_str = match v.pitch {
        GmlPitch::Abs(p) => format_abs_pitch(p),
        GmlPitch::Rel(d) if d >= 0 => format!("+{d}"),
        GmlPitch::Rel(d) => format!("{d}"),
        GmlPitch::Rest => "rest".to_string(),
    };
    let d_str = match v.duration {
        GmlDur::Abs(r) => r.to_string(),
        GmlDur::Scale(r) => format!("*{r}"),
    };
    let dead_s = if v.is_dead { " dead" } else { "" };
    if v.velocity != 80 {
        let _ = writeln!(out, "{indent}@{}: {p_str} {d_str} {}{dead_s};", v.label, v.velocity);
    } else {
        let _ = writeln!(out, "{indent}@{}: {p_str} {d_str}{dead_s};", v.label);
    }
}

fn write_edge(out: &mut String, indent: &str, e: &GmlEdge) {
    use std::fmt::Write;
    if e.is_continue {
        if let Some(w) = e.weight {
            let _ = writeln!(out, "{indent}@{} continue @{} {w};", e.from, e.to);
        } else {
            let _ = writeln!(out, "{indent}@{} continue @{};", e.from, e.to);
        }
        return;
    }
    let arrow = match e.kind {
        EdgeKind::Sequential => "->",
        EdgeKind::Simultaneous => "=>",
        EdgeKind::Conditional => "-->",
    };
    match (e.kind, e.weight) {
        (EdgeKind::Simultaneous, Some(w)) if w.is_zero() => {
            let _ = writeln!(out, "{indent}@{} {arrow} @{};", e.from, e.to);
        }
        (_, Some(w)) => {
            let _ = writeln!(out, "{indent}@{} {arrow} @{} {w};", e.from, e.to);
        }
        (_, None) => {
            let _ = writeln!(out, "{indent}@{} {arrow} @{};", e.from, e.to);
        }
    }
}
