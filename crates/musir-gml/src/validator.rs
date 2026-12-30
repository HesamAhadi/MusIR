use std::collections::{BTreeMap, BTreeSet};

use musir_core::{DiagCode, Diagnostic, ValidationReport};

use crate::ast::{GmlPage, GmlScore};

/// Full static semantic validator for GML (E-GML001..E-GML006, W-GML001 from Table 7).
pub fn validate_gml(score: &GmlScore) -> ValidationReport {
    let mut report = ValidationReport::default();

    // Collect labels per page to distinguish E-GML003 (inter-page reference) from E-GML006 (undefined)
    let mut global_labels: BTreeMap<String, String> = BTreeMap::new();
    for page in &score.pages {
        for v in &page.vertices {
            global_labels.insert(v.label.clone(), page.instrument.clone());
        }
        for l in &page.loops {
            global_labels.insert(l.name.clone(), page.instrument.clone());
        }
    }

    for page in &score.pages {
        validate_page(page, &global_labels, &mut report);
    }
    report
}

fn validate_page(
    page: &GmlPage,
    global_labels: &BTreeMap<String, String>,
    report: &mut ValidationReport,
) {
    let p_name = &page.instrument;

    // 1. E-GML005: Unique labels (vertices + loop names) within page
    let mut vertex_set: BTreeSet<String> = BTreeSet::new();
    let mut loop_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut all_labels: BTreeSet<String> = BTreeSet::new();

    for v in &page.vertices {
        if !all_labels.insert(v.label.clone()) {
            report.push(Diagnostic::new(
                DiagCode::EGML005,
                format!("page {p_name}, line {}", v.line),
                format!("Duplicate label '@{}' in page {p_name}.", v.label),
            ));
        }
        vertex_set.insert(v.label.clone());
    }
    for (idx, l) in page.loops.iter().enumerate() {
        if !all_labels.insert(l.name.clone()) {
            report.push(Diagnostic::new(
                DiagCode::EGML005,
                format!("page {p_name}, line {}", l.line),
                format!("Duplicate loop label '@{}' in page {p_name}.", l.name),
            ));
        }
        loop_map.insert(l.name.clone(), idx);
    }

    // 2. E-GML003 & E-GML006: Valid edge references and page independence
    let mut in_degree: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out_edges: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for v in &page.vertices {
        in_degree.insert(v.label.as_str(), 0);
        out_edges.insert(v.label.as_str(), Vec::new());
    }

    for (e_idx, e) in page.edges.iter().enumerate() {
        for lbl in [&e.from, &e.to] {
            if !vertex_set.contains(lbl) {
                if let Some(other_page) = global_labels.get(lbl) {
                    if other_page != p_name {
                        report.push(Diagnostic::new(
                            DiagCode::EGML003,
                            format!("page {p_name}, line {}", e.line),
                            format!(
                                "Inter-page dependency from page {p_name} to label '@{lbl}' in page {other_page}."
                            ),
                        ));
                        continue;
                    }
                }
                report.push(Diagnostic::new(
                    DiagCode::EGML006,
                    format!("page {p_name}, line {}", e.line),
                    format!("Undefined label reference '@{lbl}' in page {p_name}."),
                ));
            }
        }
        if vertex_set.contains(&e.from) && vertex_set.contains(&e.to) {
            if let Some(deg) = in_degree.get_mut(e.to.as_str()) {
                *deg += 1;
            }
            if let Some(list) = out_edges.get_mut(e.from.as_str()) {
                list.push(e_idx);
            }
        }
    }

    // 3. E-GML004: Start vertex existence (in-degree == 0 or explicit @start)
    if !page.vertices.is_empty() {
        let zero_in: Vec<&str> = in_degree
            .iter()
            .filter(|entry| *entry.1 == 0)
            .map(|(&lbl, _)| lbl)
            .collect();
        let has_explicit_start = vertex_set.contains("start");
        if zero_in.is_empty() && !has_explicit_start {
            // Allow first vertex of first loop ONLY if entire page is a single pure cycle?
            // Spec Table 7 E-GML004 strictly requires an in-degree 0 start vertex (or @start).
            report.push(Diagnostic::new(
                DiagCode::EGML004,
                format!("page {p_name}, line {}", page.line),
                format!("No start vertex (in-degree 0) found in page {p_name}."),
            ));
        }
    }

    // 4. E-GML001: Strong connectivity of every loop (Tarjan's SCC algorithm)
    for l in &page.loops {
        if !is_loop_strongly_connected(page, &l.vertices) {
            report.push(Diagnostic::new(
                DiagCode::EGML001,
                format!("page {p_name}, line {}", l.line),
                format!("Loop '@{}' is not strongly connected.", l.name),
            ));
        }
    }

    // 5. E-GML002 & E-GML003/006: Isomorphism of transformed loops
    for l in &page.loops {
        if let Some(ref tgt_name) = l.transform_target {
            if let Some(&tgt_idx) = loop_map.get(tgt_name) {
                let tgt = &page.loops[tgt_idx];
                if !are_loops_isomorphic(page, &l.vertices, &tgt.vertices) {
                    report.push(Diagnostic::new(
                        DiagCode::EGML002,
                        format!("page {p_name}, line {}", l.line),
                        format!(
                            "Loops '@{}' and '@{}' are not isomorphic; transformation cannot be applied.",
                            l.name, tgt.name
                        ),
                    ));
                }
            } else if let Some(other_page) = global_labels.get(tgt_name) {
                report.push(Diagnostic::new(
                    DiagCode::EGML003,
                    format!("page {p_name}, line {}", l.line),
                    format!(
                        "Inter-page transform dependency from page {p_name} to loop '@{tgt_name}' in page {other_page}."
                    ),
                ));
            } else {
                report.push(Diagnostic::new(
                    DiagCode::EGML006,
                    format!("page {p_name}, line {}", l.line),
                    format!("Undefined transform target loop '@{tgt_name}' in page {p_name}."),
                ));
            }
        }
    }

    // 6. W-GML001: Dead vertex without continuation path
    for v in &page.vertices {
        if v.is_dead {
            let has_cont = out_edges
                .get(v.label.as_str())
                .is_some_and(|es| es.iter().any(|&ei| page.edges[ei].is_continue));
            if !has_cont {
                report.push(Diagnostic::new(
                    DiagCode::WGML001,
                    format!("page {p_name}, line {}", v.line),
                    format!("Dead vertex '@{}' has no continuation path (performer will halt).", v.label),
                ));
            }
        }
    }
}

/// Tarjan's Strongly Connected Components check on the subgraph induced by `loop_verts`.
fn is_loop_strongly_connected(page: &GmlPage, loop_verts: &[String]) -> bool {
    let n = loop_verts.len();
    if n == 0 {
        return false;
    }
    let idx_map: BTreeMap<&str, usize> = loop_verts
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut has_self_loop = false;

    for e in &page.edges {
        if let (Some(&u), Some(&v)) = (idx_map.get(e.from.as_str()), idx_map.get(e.to.as_str())) {
            adj[u].push(v);
            if u == v {
                has_self_loop = true;
            }
        }
    }

    if n == 1 {
        return has_self_loop;
    }

    struct TarjanState<'a> {
        adj: &'a [Vec<usize>],
        index: usize,
        indices: Vec<Option<usize>>,
        lowlink: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        scc_count: usize,
    }

    fn strongconnect(v: usize, st: &mut TarjanState<'_>) {
        st.indices[v] = Some(st.index);
        st.lowlink[v] = st.index;
        st.index += 1;
        st.stack.push(v);
        st.on_stack[v] = true;

        for &w in &st.adj[v] {
            if st.indices[w].is_none() {
                strongconnect(w, st);
                st.lowlink[v] = st.lowlink[v].min(st.lowlink[w]);
            } else if st.on_stack[w] {
                st.lowlink[v] = st.lowlink[v].min(st.indices[w].expect("visited"));
            }
        }

        if Some(st.lowlink[v]) == st.indices[v] {
            st.scc_count += 1;
            while let Some(w) = st.stack.pop() {
                st.on_stack[w] = false;
                if w == v {
                    break;
                }
            }
        }
    }

    let mut st = TarjanState {
        adj: &adj,
        index: 0,
        indices: vec![None; n],
        lowlink: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        scc_count: 0,
    };

    for v in 0..n {
        if st.indices[v].is_none() {
            strongconnect(v, &mut st);
        }
    }

    st.scc_count == 1
}

/// Section 4.8.6.4 Rule 4: Order-preserving isomorphism check on internal edges of two loops.
fn are_loops_isomorphic(page: &GmlPage, v1: &[String], v2: &[String]) -> bool {
    if v1.len() != v2.len() {
        return false;
    }
    let map1: BTreeMap<&str, usize> = v1.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let map2: BTreeMap<&str, usize> = v2.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();

    let mut sig1: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut sig2: BTreeSet<(usize, usize)> = BTreeSet::new();

    for e in &page.edges {
        if let (Some(&u), Some(&v)) = (map1.get(e.from.as_str()), map1.get(e.to.as_str())) {
            sig1.insert((u, v));
        }
        if let (Some(&u), Some(&v)) = (map2.get(e.from.as_str()), map2.get(e.to.as_str())) {
            sig2.insert((u, v));
        }
    }
    sig1 == sig2
}
