use musir_core::Rational;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PitchSpec {
    Abs(i32),
    Rel(i32),
    Rest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurSpec {
    Abs(Rational),
    Scale(Rational),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchItem {
    pub voice_id: usize,
    pub pitches: Vec<PitchSpec>,
    pub duration: Option<DurSpec>,
    pub velocity: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MllStmt {
    NodeDecl {
        name: String,
        line: usize,
    },
    SingleNote {
        voice_id: Option<usize>,
        pitch: PitchSpec,
        duration: Option<DurSpec>,
        velocity: Option<u8>,
        line: usize,
    },
    Branch {
        node: Option<String>,
        items: Vec<BranchItem>,
        line: usize,
    },
    GotoNote {
        node: String,
        voice_id: usize,
        pitch: PitchSpec,
        duration: Option<DurSpec>,
        velocity: Option<u8>,
        line: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MllProgram {
    pub bpm: Option<Rational>,
    pub instrument: Option<String>,
    pub relative_mode: bool,
    pub statements: Vec<MllStmt>,
}

/// Style presets for voice assignment weights (Chapter 4, Table 4.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VoicePreset {
    Baroque,
    Classical,
    Romantic,
}

impl VoicePreset {
    /// Returns (lambda_1 time, lambda_2 pitch, lambda_3 velocity, lambda_4 keyboard).
    pub const fn weights(self) -> (f64, f64, f64, f64) {
        match self {
            Self::Baroque => (0.2, 0.5, 0.1, 0.2),
            Self::Classical => (0.4, 0.3, 0.2, 0.1),
            Self::Romantic => (0.3, 0.3, 0.1, 0.3),
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "baroque" | "fugue" => Some(Self::Baroque),
            "classical" | "mozart" => Some(Self::Classical),
            "romantic" | "dense" => Some(Self::Romantic),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MllEncodeConfig {
    pub preset: VoicePreset,
    pub max_voices: usize,
    pub relative: bool,
    pub t_max_beats: f64,
    pub p_max_semitones: f64,
    pub is_keyboard: bool,
}

impl Default for MllEncodeConfig {
    fn default() -> Self {
        Self {
            preset: VoicePreset::Baroque,
            max_voices: 8,
            relative: false,
            t_max_beats: 8.0,
            p_max_semitones: 12.0,
            is_keyboard: true,
        }
    }
}
