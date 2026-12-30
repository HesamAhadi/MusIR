use std::collections::BTreeSet;

use crate::ir::{EventNote, MusicalSet};
use crate::rational::Rational;

/// Perceptual relative velocity relation (Chapter 2, Def. 48).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DynamicRel {
    Less,
    Greater,
    Approx,
}

impl DynamicRel {
    pub fn compare(v_a: u8, v_b: u8, jnd_epsilon_v: u8) -> Self {
        let diff = i16::from(v_b) - i16::from(v_a);
        let eps = i16::from(jnd_epsilon_v);
        if diff > eps {
            Self::Less
        } else if -diff > eps {
            Self::Greater
        } else {
            Self::Approx
        }
    }
}

/// The Four Structural Invariants of Layer 1 Identity (Chapter 4.3.1 & Chapter 5.1.2.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkeletonInvariants {
    pub cardinality: usize,
    pub pitch_intervals: Vec<i32>,
    pub duration_ratios: Vec<Rational>,
    pub dynamic_contour: Vec<DynamicRel>,
}

/// Parameters for canonical structural skeleton extraction (Chapter 5, Def. 5.1.1).
#[derive(Debug, Clone, Copy)]
pub struct SkeletonConfig {
    pub cell_width: Rational,
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
    pub velocity_jnd: u8,
}

impl Default for SkeletonConfig {
    fn default() -> Self {
        Self {
            cell_width: Rational::ONE,
            alpha: 0.5,
            beta: 0.3,
            gamma: 0.2,
            velocity_jnd: 5,
        }
    }
}

/// Extract structural skeleton SK(M) via per-cell salience weight W(n) (Def. 5.1.1).
pub fn extract_skeleton(m_set: &MusicalSet, cfg: &SkeletonConfig) -> Vec<EventNote> {
    if m_set.notes.is_empty() || !cfg.cell_width.is_positive() {
        return Vec::new();
    }
    let ordered = m_set.norm_song();
    let t_start = ordered[0].onset;
    let t_end = ordered.iter().map(|ev| ev.onset).max().unwrap_or(t_start);

    let mut cells: Vec<Vec<&EventNote>> = Vec::new();
    let mut cur_start = t_start;
    let mut idx = 0usize;

    while cur_start <= t_end && idx < ordered.len() {
        let cur_end = cur_start + cfg.cell_width;
        let mut cell = Vec::new();
        while idx < ordered.len() && ordered[idx].onset < cur_end {
            cell.push(ordered[idx]);
            idx += 1;
        }
        if !cell.is_empty() {
            cells.push(cell);
        }
        cur_start = cur_end;
    }

    let mut skeleton = Vec::with_capacity(cells.len());
    for cell in cells {
        let mean_pitch =
            cell.iter().map(|ev| f64::from(ev.pitch)).sum::<f64>() / (cell.len() as f64);
        let pitch_classes: BTreeSet<i32> = cell.iter().map(|ev| ev.pitch.rem_euclid(12)).collect();
        let inv_card = 1.0 / (pitch_classes.len().max(1) as f64);

        let mut best_ev = cell[0];
        let mut best_w = f64::NEG_INFINITY;

        for &ev in &cell {
            let v_term = f64::from(ev.velocity) / 127.0;
            let c_term = ((f64::from(ev.pitch) - mean_pitch).abs() / 12.0).min(1.0);
            let w = cfg.alpha * v_term + cfg.beta * c_term + cfg.gamma * inv_card;
            if w > best_w {
                best_w = w;
                best_ev = ev;
            }
        }
        skeleton.push(best_ev.clone());
    }

    skeleton
}

/// Compute the 4 structural invariants from an ordered sequence of notes.
pub fn compute_invariants(
    ev_slice: &[EventNote],
    set_context: Option<&MusicalSet>,
    velocity_jnd: u8,
) -> SkeletonInvariants {
    let m = ev_slice.len();
    if m <= 1 {
        return SkeletonInvariants {
            cardinality: m,
            pitch_intervals: Vec::new(),
            duration_ratios: Vec::new(),
            dynamic_contour: Vec::new(),
        };
    }

    let mut pitch_intervals = Vec::with_capacity(m - 1);
    let mut duration_ratios = Vec::with_capacity(m - 1);
    let mut dynamic_contour = Vec::with_capacity(m - 1);

    for pair in ev_slice.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        pitch_intervals.push(b.pitch - a.pitch);

        let da = set_context.map_or(a.duration, |s| s.effective_duration(a));
        let db = set_context.map_or(b.duration, |s| s.effective_duration(b));
        duration_ratios.push(db / da);

        dynamic_contour.push(DynamicRel::compare(a.velocity, b.velocity, velocity_jnd));
    }

    SkeletonInvariants {
        cardinality: m,
        pitch_intervals,
        duration_ratios,
        dynamic_contour,
    }
}

/// Exact Musical Isomorphism (Chapter 4.3.2, Definition 4.6).
pub fn is_musically_isomorphic(a: &SkeletonInvariants, b: &SkeletonInvariants) -> bool {
    a.cardinality == b.cardinality
        && a.pitch_intervals == b.pitch_intervals
        && a.duration_ratios == b.duration_ratios
        && a.dynamic_contour == b.dynamic_contour
}

/// Configuration for Cognitive Edit Distance d_cog (Chapter 4, Remark 4.R.1).
#[derive(Debug, Clone, Copy)]
pub struct CogDistConfig {
    pub w_pitch: f64,
    pub w_duration: f64,
    pub w_velocity: f64,
    pub ins_cost_pitch: f64,
    pub ins_cost_duration: f64,
    pub ins_cost_velocity: f64,
    pub strict_cardinality: bool,
}

impl Default for CogDistConfig {
    fn default() -> Self {
        Self {
            w_pitch: 0.5,
            w_duration: 0.35,
            w_velocity: 0.15,
            ins_cost_pitch: 12.0,
            ins_cost_duration: 2.0,
            ins_cost_velocity: 1.0,
            strict_cardinality: false,
        }
    }
}

/// Compute Cognitive Edit Distance d_cog(S1, S2) (Chapter 4, Remark 4.R.1).
/// Uses O(N) fast-path for isomorphic inputs and exact common prefix/suffix trimming.
pub fn cognitive_edit_distance(
    a: &SkeletonInvariants,
    b: &SkeletonInvariants,
    cfg: &CogDistConfig,
) -> f64 {
    if cfg.strict_cardinality && a.cardinality != b.cardinality {
        return f64::INFINITY;
    }
    if is_musically_isomorphic(a, b) {
        return 0.0;
    }

    let dp = weighted_edit_distance(
        &a.pitch_intervals,
        &b.pitch_intervals,
        cfg.ins_cost_pitch,
        |u, v| f64::from((u - v).abs()),
    );

    let dd = weighted_edit_distance(
        &a.duration_ratios,
        &b.duration_ratios,
        cfg.ins_cost_duration,
        |u, v| (u.to_f64().log2() - v.to_f64().log2()).abs(),
    );

    let dv = if a.dynamic_contour.len() == b.dynamic_contour.len() {
        a.dynamic_contour
            .iter()
            .zip(&b.dynamic_contour)
            .filter(|(x, y)| x != y)
            .count() as f64
    } else {
        weighted_edit_distance(
            &a.dynamic_contour,
            &b.dynamic_contour,
            cfg.ins_cost_velocity,
            |u, v| if u == v { 0.0 } else { 1.0 },
        )
    };

    cfg.w_pitch * dp + cfg.w_duration * dd + cfg.w_velocity * dv
}

fn weighted_edit_distance<T: PartialEq, F>(a: &[T], b: &[T], ins_cost: f64, sub_cost: F) -> f64
where
    F: Fn(&T, &T) -> f64,
{
    // Exact O(N) common prefix & suffix stripping (valid for any non-negative sub_cost with sub_cost(x,x) == 0)
    let min_len = a.len().min(b.len());
    let mut prefix = 0usize;
    while prefix < min_len && a[prefix] == b[prefix] {
        prefix += 1;
    }
    if prefix == a.len() && prefix == b.len() {
        return 0.0;
    }

    let mut a_end = a.len();
    let mut b_end = b.len();
    while a_end > prefix && b_end > prefix && a[a_end - 1] == b[b_end - 1] {
        a_end -= 1;
        b_end -= 1;
    }

    let sa = &a[prefix..a_end];
    let sb = &b[prefix..b_end];
    let n = sa.len();
    let m = sb.len();
    if n == 0 {
        return (m as f64) * ins_cost;
    }
    if m == 0 {
        return (n as f64) * ins_cost;
    }

    let mut prev: Vec<f64> = (0..=m).map(|j| (j as f64) * ins_cost).collect();
    let mut curr = vec![0.0; m + 1];

    for i in 1..=n {
        curr[0] = (i as f64) * ins_cost;
        for j in 1..=m {
            let del = prev[j] + ins_cost;
            let ins = curr[j - 1] + ins_cost;
            let sub = prev[j - 1] + sub_cost(&sa[i - 1], &sb[j - 1]);
            curr[j] = del.min(ins).min(sub);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[m]
}
