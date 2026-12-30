use crate::rational::Rational;

/// Instrument specification (Axioms 2 & 7, Chapter 3.2, Chapter 4.11.6).
#[derive(Debug, Clone, PartialEq)]
pub struct Instrument {
    pub name: String,
    pub midi_program: u8,
    pub min_key: i32,
    pub max_key: i32,
    pub comfortable_min: i32,
    pub comfortable_max: i32,
    pub frequency_tolerance_cents: f64,
    /// True for sustained/immortal instruments (organ, synth, strings); false for mortal/decaying.
    pub is_immortal: bool,
    /// Optional physical maximum decay duration (beats) for mortal notes (Chapter 1, Def. 3).
    pub max_decay: Option<Rational>,
    /// Whether instantaneous re-attack without a silent quantum is permitted (SBML-LDE Def. 4.6.4).
    pub instant_reattack: bool,
}

impl Instrument {
    pub fn contains_key(&self, pitch: i32) -> bool {
        pitch >= self.min_key && pitch <= self.max_key
    }

    pub fn is_comfortable(&self, pitch: i32) -> bool {
        pitch >= self.comfortable_min && pitch <= self.comfortable_max
    }

    /// Standard 12-TET nominal frequency for a MIDI pitch index given A4 reference.
    pub fn nominal_frequency_hz(&self, pitch: i32, a4_hz: f64) -> f64 {
        a4_hz * 2.0_f64.powf(f64::from(pitch - 69) / 12.0)
    }

    /// Effective duration accounting for mortal vs immortal instruments (Chapter 1, Def. 3).
    pub fn effective_duration(&self, written: Rational) -> Rational {
        if self.is_immortal {
            written
        } else if let Some(max_d) = self.max_decay {
            written.min(max_d)
        } else {
            written
        }
    }

    /// Default Acoustic Grand Piano (MIDI program 0, 88 keys A0=21..C8=108).
    pub fn piano() -> Self {
        Self {
            name: "Piano".to_string(),
            midi_program: 0,
            min_key: 21,
            max_key: 108,
            comfortable_min: 36,
            comfortable_max: 96,
            frequency_tolerance_cents: 1.0,
            is_immortal: false,
            max_decay: Some(Rational::from_int(32)),
            instant_reattack: false,
        }
    }

    /// Classical / Spanish Guitar (MIDI program 25, E2=40..E6=88).
    pub fn guitar() -> Self {
        Self {
            name: "Guitar".to_string(),
            midi_program: 25,
            min_key: 40,
            max_key: 88,
            comfortable_min: 40,
            comfortable_max: 76,
            frequency_tolerance_cents: 50.0,
            is_immortal: false,
            max_decay: Some(Rational::from_int(16)),
            instant_reattack: false,
        }
    }

    /// Orchestral Harp (MIDI program 47, C1=24..G7=103).
    pub fn harp() -> Self {
        Self {
            name: "Harp".to_string(),
            midi_program: 47,
            min_key: 24,
            max_key: 103,
            comfortable_min: 36,
            comfortable_max: 96,
            frequency_tolerance_cents: 5.0,
            is_immortal: false,
            max_decay: Some(Rational::from_int(24)),
            instant_reattack: false,
        }
    }

    /// Church Pipe Organ (MIDI program 20, C2=36..C7=96, immortal).
    pub fn organ_church() -> Self {
        Self {
            name: "OrganChurch".to_string(),
            midi_program: 20,
            min_key: 36,
            max_key: 96,
            comfortable_min: 36,
            comfortable_max: 96,
            frequency_tolerance_cents: 2.0,
            is_immortal: true,
            max_decay: None,
            instant_reattack: false,
        }
    }

    /// Rock Organ (MIDI program 19, C2=36..C7=96, immortal).
    pub fn organ_rock() -> Self {
        Self {
            name: "OrganRock".to_string(),
            midi_program: 19,
            min_key: 36,
            max_key: 96,
            comfortable_min: 36,
            comfortable_max: 96,
            frequency_tolerance_cents: 2.0,
            is_immortal: true,
            max_decay: None,
            instant_reattack: true,
        }
    }

    /// Generic full-MIDI synthesizer (0..=127, immortal, instant re-attack).
    pub fn generic_midi(name: impl Into<String>, midi_program: u8) -> Self {
        Self {
            name: name.into(),
            midi_program,
            min_key: 0,
            max_key: 127,
            comfortable_min: 21,
            comfortable_max: 108,
            frequency_tolerance_cents: 5.0,
            is_immortal: true,
            max_decay: None,
            instant_reattack: true,
        }
    }
}

/// Convert dynamic mark text (pp..ff) to default MIDI velocity (Chapter 4, Table 3).
pub fn dynamic_mark_to_velocity(mark: &str) -> Option<u8> {
    match mark {
        "ppp" => Some(20),
        "pp" => Some(33),
        "p" => Some(49),
        "mp" => Some(64),
        "mf" => Some(80),
        "f" => Some(96),
        "ff" => Some(112),
        "fff" => Some(124),
        _ => None,
    }
}

/// Parse absolute pitch string (e.g., "C4", "F#5", "Eb3", "Cn4") to MIDI pitch index.
pub fn parse_abs_pitch(s: &str) -> Option<i32> {
    let bytes = s.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let base = match bytes[0] {
        b'C' | b'c' => 0,
        b'D' | b'd' => 2,
        b'E' | b'e' => 4,
        b'F' | b'f' => 5,
        b'G' | b'g' => 7,
        b'A' | b'a' => 9,
        b'B' | b'b' => 11,
        _ => return None,
    };
    let (acc, oct_str) = match bytes[1] {
        b'#' => (1, &s[2..]),
        b'b' => (-1, &s[2..]),
        b'n' => (0, &s[2..]),
        _ => (0, &s[1..]),
    };
    let octave: i32 = oct_str.parse().ok()?;
    Some((octave + 1) * 12 + base + acc)
}

/// Format MIDI pitch index to canonical sharp pitch label (e.g., 60 -> "C4").
pub fn format_abs_pitch(pitch: i32) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let pc = pitch.rem_euclid(12) as usize;
    let octave = pitch.div_euclid(12) - 1;
    format!("{}{}", NAMES[pc], octave)
}
