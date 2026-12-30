use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    Error,
    Warning,
}

/// Complete standardized diagnostic codes from MTOM Chapter 4, Appendix I.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagCode {
    // General (All languages)
    EG001, // Key existence (Axiom 2)
    EG002, // Physical Non-Interference (Axiom 5)
    EG003, // Pitch audibility (Axiom 4)
    EG004, // Positive duration
    EG005, // Velocity range [0, 127]
    EG006, // Structural non-contradiction (duplicate p,i,ts)
    WG001, // Extreme pitch outside comfortable tessitura
    WG002, // Implausible tempo outside [20, 300] BPM

    // SBML-LDE
    ES001, // Countdown consistency
    ES002, // Attack uniqueness
    ES003, // No spurious continuations
    ES004, // Release separation
    ES005, // Row cardinality
    ES006, // Column cardinality
    ES007, // Block consecutivity
    ES008, // Tempo / BLOCK_WIDTH uniqueness

    // MLL
    EM001, // Node consistency / temporal order
    EM002, // Voice duration sum
    EM003, // Tie consistency
    EM004, // Voice identifier uniqueness
    EM005, // Monophony violation
    WM001, // Large melodic leap

    // GML
    EGML001, // Loop not strongly connected
    EGML002, // Transformed loops not isomorphic
    EGML003, // Inter-page dependency (page independence violation)
    EGML004, // Missing start vertex (in-degree 0)
    EGML005, // Duplicate label in page
    EGML006, // Undefined label reference
    WGML001, // Dead vertex without continuation

    // WSNL
    EW001, // Duplicate identifier
    EW002, // Missing initial time signature
    EW003, // Voice duration sum mismatch in measure
    EW004, // Unmatched tie
    EW005, // Jump target label not found
    EW006, // Pitch outside clef range
    WW001, // Missing dynamic marking (defaulting to mf)
}

impl DiagCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EG001 => "E-G001",
            Self::EG002 => "E-G002",
            Self::EG003 => "E-G003",
            Self::EG004 => "E-G004",
            Self::EG005 => "E-G005",
            Self::EG006 => "E-G006",
            Self::WG001 => "W-G001",
            Self::WG002 => "W-G002",
            Self::ES001 => "E-S001",
            Self::ES002 => "E-S002",
            Self::ES003 => "E-S003",
            Self::ES004 => "E-S004",
            Self::ES005 => "E-S005",
            Self::ES006 => "E-S006",
            Self::ES007 => "E-S007",
            Self::ES008 => "E-S008",
            Self::EM001 => "E-M001",
            Self::EM002 => "E-M002",
            Self::EM003 => "E-M003",
            Self::EM004 => "E-M004",
            Self::EM005 => "E-M005",
            Self::WM001 => "W-M001",
            Self::EGML001 => "E-GML001",
            Self::EGML002 => "E-GML002",
            Self::EGML003 => "E-GML003",
            Self::EGML004 => "E-GML004",
            Self::EGML005 => "E-GML005",
            Self::EGML006 => "E-GML006",
            Self::WGML001 => "W-GML001",
            Self::EW001 => "E-W001",
            Self::EW002 => "E-W002",
            Self::EW003 => "E-W003",
            Self::EW004 => "E-W004",
            Self::EW005 => "E-W005",
            Self::EW006 => "E-W006",
            Self::WW001 => "W-W001",
        }
    }

    pub const fn severity(self) -> Severity {
        match self {
            Self::WG001 | Self::WG002 | Self::WM001 | Self::WGML001 | Self::WW001 => {
                Severity::Warning
            }
            _ => Severity::Error,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: DiagCode,
    pub location: String,
    pub message: String,
    pub recovered: bool,
}

impl Diagnostic {
    pub fn new(
        code: DiagCode,
        location: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            location: location.into(),
            message: message.into(),
            recovered: false,
        }
    }

    pub fn recovered(mut self) -> Self {
        self.recovered = true;
        self
    }

    pub const fn is_error(&self) -> bool {
        matches!(self.code.severity(), Severity::Error)
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.recovered {
            write!(f, "[{}-R] {}: {}", self.code.as_str(), self.location, self.message)
        } else {
            write!(f, "[{}] {}: {}", self.code.as_str(), self.location, self.message)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ValidationReport {
    pub diagnostics: Vec<Diagnostic>,
}

impl ValidationReport {
    pub fn push(&mut self, diag: Diagnostic) {
        self.diagnostics.push(diag);
    }

    pub fn is_valid(&self) -> bool {
        !self.diagnostics.iter().any(Diagnostic::is_error)
    }

    pub fn error_count(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.is_error()).count()
    }

    pub fn warning_count(&self) -> usize {
        self.diagnostics.iter().filter(|d| !d.is_error()).count()
    }
}
