use std::collections::BTreeMap;
use std::fmt::Write;

use musir_core::format_abs_pitch;

use crate::ast::{EdgeKind, GmlDur, GmlPitch, GmlScore};

/// Export a GML score to Graphviz DOT format with clustered loops and styled transform edges.
pub fn render_dot(score: &GmlScore) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "digraph GML {{");
    let _ = writeln!(out, "  rankdir=LR;");
    let _ = writeln!(out, "  bgcolor=\"#0f1117\";");
    let _ = writeln!(
        out,
        "  node [shape=box, style=\"rounded,filled\", fontname=\"Consolas\", fontsize=10, color=\"#3b82f6\", fillcolor=\"#1e293b\", fontcolor=\"#f8fafc\"];"
    );
    let _ = writeln!(
        out,
        "  edge [fontname=\"Consolas\", fontsize=9, color=\"#94a3b8\", fontcolor=\"#cbd5e1\"];"
    );

    for (pi, page) in score.pages.iter().enumerate() {
        let _ = writeln!(out, "  subgraph cluster_page_{pi} {{");
        let _ = writeln!(out, "    label=\"Page: {}\";", page.instrument);
        let _ = writeln!(out, "    fontcolor=\"#e2e8f0\"; color=\"#475569\"; style=rounded;");

        // Vertices outside loops
        for v in &page.vertices {
            if v.loop_id.is_none() {
                write_dot_node(&mut out, pi, v);
            }
        }

        // Loop subgraphs
        for (li, lp) in page.loops.iter().enumerate() {
            let _ = writeln!(out, "    subgraph cluster_p{pi}_loop_{li} {{");
            let _ = writeln!(
                out,
                "      label=\"loop @{} (x{})\"; fontcolor=\"#38bdf8\"; color=\"#0ea5e9\"; style=\"dashed,rounded\";",
                lp.name, lp.repeat
            );
            for v in &page.vertices {
                if v.loop_id == Some(li) {
                    write_dot_node(&mut out, pi, v);
                }
            }
            let _ = writeln!(out, "    }}");
        }

        // Edges
        for e in &page.edges {
            let style = match e.kind {
                EdgeKind::Simultaneous => "style=bold, color=\"#a855f7\"",
                EdgeKind::Conditional => "style=dotted, color=\"#f59e0b\"",
                EdgeKind::Sequential if e.is_continue => "style=dashed, color=\"#ef4444\"",
                EdgeKind::Sequential => "color=\"#94a3b8\"",
            };
            let lbl = e.weight.map_or_else(String::new, |w| format!("label=\"{w}\", "));
            let _ = writeln!(
                out,
                "    p{pi}_{} -> p{pi}_{} [{lbl}{style}];",
                e.from, e.to
            );
        }

        // Transform edges between loops
        let loop_first: BTreeMap<&str, &str> = page
            .loops
            .iter()
            .filter_map(|l| l.vertices.first().map(|v| (l.name.as_str(), v.as_str())))
            .collect();
        for lp in &page.loops {
            if let (Some(ref tgt), Some(src_v)) = (&lp.transform_target, lp.vertices.last()) {
                if let Some(&tgt_v) = loop_first.get(tgt.as_str()) {
                    let _ = writeln!(
                        out,
                        "    p{pi}_{src_v} -> p{pi}_{tgt_v} [label=\"transform\", style=dashed, penwidth=2, color=\"#22c55e\", fontcolor=\"#4ade80\"];"
                    );
                }
            }
        }

        let _ = writeln!(out, "  }}");
    }

    let _ = writeln!(out, "}}");
    out
}

fn write_dot_node(out: &mut String, pi: usize, v: &crate::ast::GmlVertex) {
    let p_str = match v.pitch {
        GmlPitch::Abs(p) => format_abs_pitch(p),
        GmlPitch::Rel(d) => format!("{d:+}"),
        GmlPitch::Rest => "rest".to_string(),
    };
    let d_str = match v.duration {
        GmlDur::Abs(r) => r.to_string(),
        GmlDur::Scale(r) => format!("*{r}"),
    };
    let extra = if v.label == "start" {
        ", fillcolor=\"#14532d\", color=\"#22c55e\""
    } else if v.is_dead {
        ", fillcolor=\"#7f1d1d\", color=\"#ef4444\""
    } else {
        ""
    };
    let _ = writeln!(
        out,
        "      p{pi}_{} [label=\"@{}\\n{p_str} ({d_str})\"{extra}];",
        v.label, v.label
    );
}

/// Standalone zero-dependency dark-theme SVG diagram renderer for GML graphs.
pub fn render_svg(score: &GmlScore) -> String {
    let node_w = 108.0_f64;
    let node_h = 46.0_f64;
    let x_step = 148.0_f64;
    let page_h = 190.0_f64;
    let margin = 40.0_f64;

    let max_verts = score
        .pages
        .iter()
        .map(|p| p.vertices.len())
        .max()
        .unwrap_or(1)
        .max(1);
    let width = (margin * 2.0 + (max_verts as f64) * x_step).max(640.0);
    let height = (margin * 2.0 + (score.pages.len().max(1) as f64) * page_h + 40.0).max(260.0);

    let mut out = String::new();
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{height:.0}\" viewBox=\"0 0 {width:.0} {height:.0}\">"
    );
    let _ = writeln!(out, "  <defs>");
    let _ = writeln!(
        out,
        "    <marker id=\"arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"#94a3b8\"/></marker>"
    );
    let _ = writeln!(
        out,
        "    <marker id=\"arrow-green\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"#22c55e\"/></marker>"
    );
    let _ = writeln!(
        out,
        "    <marker id=\"arrow-cyan\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"#38bdf8\"/></marker>"
    );
    let _ = writeln!(out, "  </defs>");
    let _ = writeln!(
        out,
        "  <rect width=\"100%\" height=\"100%\" fill=\"#0b1120\"/>"
    );
    let _ = writeln!(
        out,
        "  <text x=\"24\" y=\"30\" fill=\"#f8fafc\" font-family=\"Consolas,monospace\" font-size=\"15\" font-weight=\"bold\">MusIR Graphical Music Language (GML) Topology</text>"
    );

    for (pi, page) in score.pages.iter().enumerate() {
        let base_y = 65.0 + (pi as f64) * page_h;
        let _ = writeln!(
            out,
            "  <text x=\"24\" y=\"{:.0}\" fill=\"#cbd5e1\" font-family=\"Consolas,monospace\" font-size=\"12\">Page: {} ({} vertices, {} loops)</text>",
            base_y - 10.0,
            page.instrument,
            page.vertices.len(),
            page.loops.len()
        );

        let mut coords: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
        for (vi, v) in page.vertices.iter().enumerate() {
            let x = margin + (vi as f64) * x_step;
            let y = base_y + 38.0;
            coords.insert(v.label.as_str(), (x, y));
        }

        // Draw loop bounding boxes
        for lp in &page.loops {
            let xs: Vec<f64> = lp
                .vertices
                .iter()
                .filter_map(|lbl| coords.get(lbl.as_str()).map(|(x, _)| *x))
                .collect();
            if let (Some(&min_x), Some(&max_x)) = (
                xs.iter().min_by(|a, b| a.total_cmp(b)),
                xs.iter().max_by(|a, b| a.total_cmp(b)),
            ) {
                let bx = min_x - 12.0;
                let by = base_y + 10.0;
                let bw = (max_x - min_x) + node_w + 24.0;
                let bh = node_h + 62.0;
                let _ = writeln!(
                    out,
                    "  <rect x=\"{bx:.1}\" y=\"{by:.1}\" width=\"{bw:.1}\" height=\"{bh:.1}\" rx=\"10\" fill=\"#0c4a6e\" fill-opacity=\"0.22\" stroke=\"#38bdf8\" stroke-width=\"1.5\" stroke-dasharray=\"6,4\"/>"
                );
                let _ = writeln!(
                    out,
                    "  <text x=\"{:.1}\" y=\"{:.1}\" fill=\"#38bdf8\" font-family=\"Consolas,monospace\" font-size=\"11\">loop @{} (repeat {})</text>",
                    bx + 8.0,
                    by + 16.0,
                    lp.name,
                    lp.repeat
                );
            }
        }

        // Draw edges
        for e in &page.edges {
            let (Some(&(x1, y1)), Some(&(x2, y2))) = (
                coords.get(e.from.as_str()),
                coords.get(e.to.as_str()),
            ) else {
                continue;
            };
            let w_lbl = e.weight.map_or_else(String::new, |w| w.to_string());
            if x2 > x1 {
                let sx = x1 + node_w;
                let sy = y1 + node_h / 2.0;
                let ex = x2 - 2.0;
                let ey = y2 + node_h / 2.0;
                let stroke = if matches!(e.kind, EdgeKind::Simultaneous) {
                    "#a855f7"
                } else {
                    "#94a3b8"
                };
                if (x2 - x1) > x_step * 1.1 {
                    let mid_x = (sx + ex) / 2.0;
                    let arc_y = sy - 34.0;
                    let _ = writeln!(
                        out,
                        "  <path d=\"M {sx:.1} {sy:.1} Q {mid_x:.1} {arc_y:.1} {ex:.1} {ey:.1}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1.5\" marker-end=\"url(#arrow)\"/>"
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "  <line x1=\"{sx:.1}\" y1=\"{sy:.1}\" x2=\"{ex:.1}\" y2=\"{ey:.1}\" stroke=\"{stroke}\" stroke-width=\"1.5\" marker-end=\"url(#arrow)\"/>"
                    );
                    if !w_lbl.is_empty() {
                        let _ = writeln!(
                            out,
                            "  <text x=\"{:.1}\" y=\"{:.1}\" fill=\"#94a3b8\" font-family=\"Consolas,monospace\" font-size=\"9\" text-anchor=\"middle\">{w_lbl}</text>",
                            (sx + ex) / 2.0,
                            sy - 6.0
                        );
                    }
                }
            } else {
                // Back-edge (loop cycle arc underneath)
                let sx = x1 + node_w / 2.0;
                let sy = y1 + node_h;
                let ex = x2 + node_w / 2.0;
                let ey = y2 + node_h;
                let mid_x = (sx + ex) / 2.0;
                let arc_y = sy + 36.0;
                let _ = writeln!(
                    out,
                    "  <path d=\"M {sx:.1} {sy:.1} Q {mid_x:.1} {arc_y:.1} {ex:.1} {ey:.1}\" fill=\"none\" stroke=\"#38bdf8\" stroke-width=\"1.8\" marker-end=\"url(#arrow-cyan)\"/>"
                );
            }
        }

        // Draw transform edges
        for lp in &page.loops {
            if let (Some(ref tgt_name), Some(src_lbl)) = (&lp.transform_target, lp.vertices.last()) {
                if let Some(tgt_lp) = page.loops.iter().find(|l| &l.name == tgt_name) {
                    if let (Some(tgt_lbl), Some(&(x1, y1))) =
                        (tgt_lp.vertices.first(), coords.get(src_lbl.as_str()))
                    {
                        if let Some(&(x2, y2)) = coords.get(tgt_lbl.as_str()) {
                            let sx = x1 + node_w;
                            let sy = y1 + node_h / 2.0;
                            let ex = x2 - 2.0;
                            let ey = y2 + node_h / 2.0;
                            let _ = writeln!(
                                out,
                                "  <line x1=\"{sx:.1}\" y1=\"{sy:.1}\" x2=\"{ex:.1}\" y2=\"{ey:.1}\" stroke=\"#22c55e\" stroke-width=\"2.2\" stroke-dasharray=\"5,3\" marker-end=\"url(#arrow-green)\"/>"
                            );
                            let _ = writeln!(
                                out,
                                "  <text x=\"{:.1}\" y=\"{:.1}\" fill=\"#4ade80\" font-family=\"Consolas,monospace\" font-size=\"9\" text-anchor=\"middle\">transform</text>",
                                (sx + ex) / 2.0,
                                sy - 8.0
                            );
                        }
                    }
                }
            }
        }

        // Draw vertex nodes
        for v in &page.vertices {
            let &(x, y) = coords.get(v.label.as_str()).expect("coord");
            let (fill, stroke) = if v.label == "start" {
                ("#14532d", "#22c55e")
            } else if v.is_dead {
                ("#7f1d1d", "#ef4444")
            } else {
                ("#1e293b", "#60a5fa")
            };
            let p_str = match v.pitch {
                GmlPitch::Abs(p) => format_abs_pitch(p),
                GmlPitch::Rel(d) => format!("{d:+}"),
                GmlPitch::Rest => "rest".to_string(),
            };
            let d_str = match v.duration {
                GmlDur::Abs(r) => r.to_string(),
                GmlDur::Scale(r) => format!("*{r}"),
            };
            let _ = writeln!(
                out,
                "  <rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{node_w:.1}\" height=\"{node_h:.1}\" rx=\"8\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1.6\"/>"
            );
            let _ = writeln!(
                out,
                "  <text x=\"{:.1}\" y=\"{:.1}\" fill=\"#f8fafc\" font-family=\"Consolas,monospace\" font-size=\"10\" font-weight=\"bold\" text-anchor=\"middle\">@{}</text>",
                x + node_w / 2.0,
                y + 18.0,
                v.label
            );
            let _ = writeln!(
                out,
                "  <text x=\"{:.1}\" y=\"{:.1}\" fill=\"#cbd5e1\" font-family=\"Consolas,monospace\" font-size=\"10\" text-anchor=\"middle\">{p_str} ({d_str})</text>",
                x + node_w / 2.0,
                y + 35.0
            );
        }
    }

    let _ = writeln!(out, "</svg>");
    out
}
