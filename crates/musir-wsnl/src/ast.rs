use musir_core::Rational;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clef {
    G,
    F,
    C,
}

impl Clef {
    /// Standard notational pitch range (MIDI indices) for E-W006 check.
    pub const fn pitch_range(self) -> (i32, i32) {
        match self {
            Self::G => (48, 108), // C3..C8 (with ledger lines / 8va)
            Self::F => (21, 76),  // A0..E5
            Self::C => (36, 84),  // C2..C6
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::G => "G",
            Self::F => "F",
            Self::C => "C",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TieSpec {
    Start,
    Stop,
    Both,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsnlNote {
    pub pitch: i32,
    pub duration: Rational,
    pub tie: Option<TieSpec>,
    pub articulation: Option<String>,
    pub dynamic: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceItem {
    Note(WsnlNote),
    Rest { duration: Rational },
    Chord { notes: Vec<WsnlNote> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub id: String,
    pub items: Vec<VoiceItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measure {
    pub id: String,
    pub time_sig: Option<(i64, i64)>,
    pub repeat: Option<String>,
    pub volta: Option<u32>,
    pub jump: Option<String>,
    pub voices: Vec<Voice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staff {
    pub id: String,
    pub clef: Clef,
    pub measures: Vec<Measure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub staves: Vec<Staff>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Score {
    pub tempo_bpm: Option<Rational>,
    pub parts: Vec<Part>,
}
