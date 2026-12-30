use musir_core::Rational;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GmlPitch {
    Abs(i32),
    Rel(i32),
    Rest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GmlDur {
    Abs(Rational),
    Scale(Rational),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Sequential,   // ->
    Simultaneous, // =>
    Conditional,  // -->
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmlVertex {
    pub label: String,
    pub pitch: GmlPitch,
    pub duration: GmlDur,
    pub velocity: u8,
    pub is_dead: bool,
    pub loop_id: Option<usize>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmlEdge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    pub weight: Option<Rational>,
    pub is_continue: bool,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmlLoop {
    pub name: String,
    pub vertices: Vec<String>,
    pub repeat: u32,
    pub transform_target: Option<String>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmlPage {
    pub instrument: String,
    pub vertices: Vec<GmlVertex>,
    pub edges: Vec<GmlEdge>,
    pub loops: Vec<GmlLoop>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmlScore {
    pub bpm: Option<Rational>,
    pub pages: Vec<GmlPage>,
}

/// Summary of an automatically discovered simple or transformed loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredLoop {
    pub instrument: String,
    pub voice_index: usize,
    pub label: String,
    pub motif_len: usize,
    pub repeat_count: u32,
    pub transform_to: Option<String>,
    pub pitch_shift: Option<i32>,
    pub duration_scale: Option<Rational>,
    pub velocity_shift: Option<i16>,
}

#[derive(Debug, Clone, Default)]
pub struct LoopDiscoveryReport {
    pub original_notes: usize,
    pub graph_vertices: usize,
    pub loops: Vec<DiscoveredLoop>,
}

impl LoopDiscoveryReport {
    pub fn compression_ratio(&self) -> f64 {
        if self.graph_vertices == 0 {
            1.0
        } else {
            (self.original_notes as f64) / (self.graph_vertices as f64)
        }
    }
}
