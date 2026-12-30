use std::collections::{BTreeMap, HashSet, VecDeque};

use musir_core::{EventNote, Instrument, MusicalSet, Rational};

use crate::ast::{EdgeKind, GmlDur, GmlPage, GmlPitch, GmlScore};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LoopFrame {
    loop_idx: usize,
    entry_vertex: usize,
    iter: u32,
    max_repeat: u32,
}

#[derive(Debug, Clone)]
struct PerformerThread {
    vertex_idx: usize,
    local_time: Rational,
    last_pitch: Option<i32>,
    last_dur: Option<Rational>,
    stack: Vec<LoopFrame>,
}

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

/// Execute the concurrent, deadlock-free Performer VM over all pages (Section 4.8.4).
pub fn execute_gml(score: &GmlScore) -> MusicalSet {
    let mut set = MusicalSet::new();
    set.instruments.clear();
    if let Some(bpm) = score.bpm {
        set.tempo_bpm = bpm;
    }

    for page in &score.pages {
        let inst = resolve_instrument(&page.instrument);
        let inst_name = inst.name.clone();
        set.register_instrument(inst);
        execute_page(page, &inst_name, &mut set);
    }

    if set.instruments.is_empty() {
        set.register_instrument(Instrument::piano());
    }
    set
}

fn execute_page(page: &GmlPage, inst_name: &str, set: &mut MusicalSet) {
    if page.vertices.is_empty() {
        return;
    }

    let label_to_idx: BTreeMap<&str, usize> = page
        .vertices
        .iter()
        .enumerate()
        .map(|(i, v)| (v.label.as_str(), i))
        .collect();

    let loop_name_to_idx: BTreeMap<&str, usize> = page
        .loops
        .iter()
        .enumerate()
        .map(|(i, l)| (l.name.as_str(), i))
        .collect();

    let mut in_deg = vec![0usize; page.vertices.len()];
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); page.vertices.len()];
    for (ei, e) in page.edges.iter().enumerate() {
        if let (Some(&u), Some(&v)) = (
            label_to_idx.get(e.from.as_str()),
            label_to_idx.get(e.to.as_str()),
        ) {
            out_edges[u].push(ei);
            in_deg[v] += 1;
        }
    }

    let start_idx = label_to_idx
        .get("start")
        .copied()
        .or_else(|| in_deg.iter().position(|&d| d == 0))
        .unwrap_or(0);

    let default_ref_pitch = 60;
    let default_ref_dur = Rational::new(1, 4).expect("valid");

    let mut initial_stack = Vec::new();
    if let Some(lid) = page.vertices[start_idx].loop_id {
        initial_stack.push(LoopFrame {
            loop_idx: lid,
            entry_vertex: start_idx,
            iter: 1,
            max_repeat: page.loops[lid].repeat.max(1),
        });
    }

    let mut queue = VecDeque::new();
    queue.push_back(PerformerThread {
        vertex_idx: start_idx,
        local_time: Rational::ZERO,
        last_pitch: None,
        last_dur: None,
        stack: initial_stack,
    });

    // Deduplicate reconverging threads at identical (vertex, time, loop_stack)
    let mut visited: HashSet<(usize, Rational, Vec<LoopFrame>)> = HashSet::new();
    let max_steps = 10_000_000usize;
    let mut steps = 0usize;

    while let Some(mut th) = queue.pop_front() {
        steps += 1;
        if steps > max_steps {
            break;
        }
        let state_key = (th.vertex_idx, th.local_time, th.stack.clone());
        if !visited.insert(state_key) {
            continue;
        }

        let v = &page.vertices[th.vertex_idx];
        let dur = match v.duration {
            GmlDur::Abs(r) => r,
            GmlDur::Scale(k) => th.last_dur.unwrap_or(default_ref_dur) * k,
        };
        let emitted_pitch = match v.pitch {
            GmlPitch::Abs(p) => Some(p),
            GmlPitch::Rel(delta) => Some(th.last_pitch.unwrap_or(default_ref_pitch) + delta),
            GmlPitch::Rest => None,
        };

        if let Some(p) = emitted_pitch {
            set.notes.push(EventNote::new(
                p,
                inst_name.to_string(),
                th.local_time,
                dur,
                v.velocity,
            ));
            th.last_pitch = Some(p);
        }
        th.last_dur = Some(dur);

        // Dead vertex halts unless it has an explicit `continue` edge
        if v.is_dead {
            let cont_edges: Vec<usize> = out_edges[th.vertex_idx]
                .iter()
                .copied()
                .filter(|&ei| page.edges[ei].is_continue)
                .collect();
            if cont_edges.is_empty() {
                continue;
            }
            for ei in cont_edges {
                let e = &page.edges[ei];
                if let Some(&to_idx) = label_to_idx.get(e.to.as_str()) {
                    let w = e.weight.unwrap_or(dur);
                    spawn_next(page, &mut queue, &th, to_idx, th.local_time + w, &th.stack);
                }
            }
            continue;
        }

        // Partition outgoing edges into internal (same active loop) vs external (leaving active loop)
        let active_loop = th.stack.last().cloned();
        let all_out = &out_edges[th.vertex_idx];

        if let Some(frame) = active_loop {
            let mut internal = Vec::new();
            let mut external = Vec::new();
            for &ei in all_out {
                let e = &page.edges[ei];
                if let Some(&to_idx) = label_to_idx.get(e.to.as_str()) {
                    if page.vertices[to_idx].loop_id == Some(frame.loop_idx) {
                        internal.push((ei, to_idx));
                    } else {
                        external.push((ei, to_idx));
                    }
                }
            }

            let is_final_iter = frame.iter >= frame.max_repeat;
            let loop_meta = &page.loops[frame.loop_idx];

            // If this is the final iteration of a SIMPLE loop and this vertex has an explicit exit edge,
            // take the exit edge instead of looping back.
            if is_final_iter && loop_meta.transform_target.is_none() && !external.is_empty() {
                let mut next_stack = th.stack.clone();
                next_stack.pop();
                for (ei, to_idx) in external {
                    let e = &page.edges[ei];
                    let w = match e.kind {
                        EdgeKind::Simultaneous => e.weight.unwrap_or(Rational::ZERO),
                        _ => e.weight.unwrap_or(dur),
                    };
                    spawn_next(page, &mut queue, &th, to_idx, th.local_time + w, &next_stack);
                }
                continue;
            }

            // Otherwise traverse internal edges
            for (ei, to_idx) in internal {
                let e = &page.edges[ei];
                let w = match e.kind {
                    EdgeKind::Simultaneous => e.weight.unwrap_or(Rational::ZERO),
                    _ => e.weight.unwrap_or(dur),
                };
                let next_time = th.local_time + w;

                if to_idx == frame.entry_vertex {
                    // Completing a cycle back to loop entry
                    if frame.iter < frame.max_repeat {
                        let mut next_stack = th.stack.clone();
                        if let Some(top) = next_stack.last_mut() {
                            top.iter += 1;
                        }
                        queue.push_back(PerformerThread {
                            vertex_idx: to_idx,
                            local_time: next_time,
                            last_pitch: th.last_pitch,
                            last_dur: th.last_dur,
                            stack: next_stack,
                        });
                    } else if let Some(ref tgt_loop_name) = loop_meta.transform_target {
                        // Transformed loop jump (Section 4.8.4 Rule 4)
                        if let Some(&tgt_lid) = loop_name_to_idx.get(tgt_loop_name.as_str()) {
                            if let Some(first_v_lbl) = page.loops[tgt_lid].vertices.first() {
                                if let Some(&tgt_v_idx) = label_to_idx.get(first_v_lbl.as_str()) {
                                    let mut next_stack = th.stack.clone();
                                    next_stack.pop();
                                    next_stack.push(LoopFrame {
                                        loop_idx: tgt_lid,
                                        entry_vertex: tgt_v_idx,
                                        iter: 1,
                                        max_repeat: page.loops[tgt_lid].repeat.max(1),
                                    });
                                    queue.push_back(PerformerThread {
                                        vertex_idx: tgt_v_idx,
                                        local_time: next_time,
                                        last_pitch: th.last_pitch,
                                        last_dur: th.last_dur,
                                        stack: next_stack,
                                    });
                                }
                            }
                        }
                    } else {
                        // Simple loop finished at back-edge: pop and check for exit edges on entry_vertex
                        let mut next_stack = th.stack.clone();
                        next_stack.pop();
                        for &entry_ei in &out_edges[frame.entry_vertex] {
                            let ee = &page.edges[entry_ei];
                            if let Some(&exit_to) = label_to_idx.get(ee.to.as_str()) {
                                if page.vertices[exit_to].loop_id != Some(frame.loop_idx) {
                                    let ew = ee.weight.unwrap_or(Rational::ZERO);
                                    spawn_next(
                                        page,
                                        &mut queue,
                                        &th,
                                        exit_to,
                                        next_time + ew,
                                        &next_stack,
                                    );
                                }
                            }
                        }
                    }
                } else {
                    queue.push_back(PerformerThread {
                        vertex_idx: to_idx,
                        local_time: next_time,
                        last_pitch: th.last_pitch,
                        last_dur: th.last_dur,
                        stack: th.stack.clone(),
                    });
                }
            }
        } else {
            // Outside any loop: follow all outgoing edges (supporting concurrent branches)
            for &ei in all_out {
                let e = &page.edges[ei];
                if let Some(&to_idx) = label_to_idx.get(e.to.as_str()) {
                    let w = match e.kind {
                        EdgeKind::Simultaneous => e.weight.unwrap_or(Rational::ZERO),
                        _ => e.weight.unwrap_or(dur),
                    };
                    spawn_next(page, &mut queue, &th, to_idx, th.local_time + w, &th.stack);
                }
            }
        }
    }
}

fn spawn_next(
    page: &GmlPage,
    queue: &mut VecDeque<PerformerThread>,
    parent: &PerformerThread,
    to_idx: usize,
    next_time: Rational,
    base_stack: &[LoopFrame],
) {
    let mut next_stack = base_stack.to_vec();
    if let Some(target_lid) = page.vertices[to_idx].loop_id {
        let already_in = next_stack.last().is_some_and(|f| f.loop_idx == target_lid);
        if !already_in {
            next_stack.push(LoopFrame {
                loop_idx: target_lid,
                entry_vertex: to_idx,
                iter: 1,
                max_repeat: page.loops[target_lid].repeat.max(1),
            });
        }
    }
    queue.push_back(PerformerThread {
        vertex_idx: to_idx,
        local_time: next_time,
        last_pitch: parent.last_pitch,
        last_dur: parent.last_dur,
        stack: next_stack,
    });
}
