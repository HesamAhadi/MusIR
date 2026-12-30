use musir_core::{
    dynamic_mark_to_velocity, parse_abs_pitch, DiagCode, Diagnostic, Rational,
};

use crate::ast::{Clef, Measure, Part, Score, Staff, TieSpec, Voice, VoiceItem, WsnlNote};

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokKind {
    Ident(String),
    Str(String),
    LBrace,
    RBrace,
    Eq,
    Semi,
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokKind,
    line: usize,
}

fn tokenize(src: &str) -> Result<Vec<Token>, Diagnostic> {
    let mut tokens = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut line = 1usize;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment //
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        match b {
            b'{' => {
                tokens.push(Token { kind: TokKind::LBrace, line });
                i += 1;
            }
            b'}' => {
                tokens.push(Token { kind: TokKind::RBrace, line });
                i += 1;
            }
            b'=' => {
                tokens.push(Token { kind: TokKind::Eq, line });
                i += 1;
            }
            b';' => {
                tokens.push(Token { kind: TokKind::Semi, line });
                i += 1;
            }
            b'"' => {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\n' {
                        return Err(Diagnostic::new(
                            DiagCode::EW001,
                            format!("line {line}"),
                            "Unterminated string literal in WSNL.",
                        ));
                    }
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(Diagnostic::new(
                        DiagCode::EW001,
                        format!("line {line}"),
                        "Unterminated string literal at EOF.",
                    ));
                }
                let s = String::from_utf8_lossy(&bytes[start..i]).to_string();
                i += 1; // closing quote
                tokens.push(Token { kind: TokKind::Str(s), line });
            }
            _ => {
                let start = i;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c.is_ascii_whitespace()
                        || matches!(c, b'{' | b'}' | b'=' | b';' | b'"')
                    {
                        break;
                    }
                    if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                        break;
                    }
                    i += 1;
                }
                let word = String::from_utf8_lossy(&bytes[start..i]).to_string();
                tokens.push(Token { kind: TokKind::Ident(word), line });
            }
        }
    }

    tokens.push(Token { kind: TokKind::Eof, line });
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn err(&self, code: DiagCode, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(code, format!("line {}", self.peek().line), msg)
    }

    fn expect_keyword(&mut self, kw: &str) -> Result<(), Diagnostic> {
        match &self.peek().kind {
            TokKind::Ident(s) if s.eq_ignore_ascii_case(kw) => {
                self.advance();
                Ok(())
            }
            other => Err(self.err(
                DiagCode::EW001,
                format!("Expected keyword '{kw}', found {other:?}."),
            )),
        }
    }

    fn expect_token(&mut self, expected: TokKind) -> Result<(), Diagnostic> {
        if self.peek().kind == expected {
            self.advance();
            Ok(())
        } else {
            Err(self.err(
                DiagCode::EW001,
                format!("Expected {expected:?}, found {:?}.", self.peek().kind),
            ))
        }
    }

    fn expect_value(&mut self) -> Result<String, Diagnostic> {
        if self.peek().kind == TokKind::Eq {
            self.advance();
        }
        match self.advance().kind {
            TokKind::Ident(s) | TokKind::Str(s) => Ok(s),
            other => Err(self.err(
                DiagCode::EW001,
                format!("Expected attribute value, found {other:?}."),
            )),
        }
    }

    fn parse_score(&mut self) -> Result<Score, Diagnostic> {
        self.expect_keyword("SCORE")?;
        let mut tempo_bpm = None;
        while let TokKind::Ident(k) = &self.peek().kind {
            if k.eq_ignore_ascii_case("TEMPO") {
                self.advance();
                let val = self.expect_value()?;
                let r = Rational::parse_str(&val).map_err(|e| {
                    self.err(DiagCode::EW001, format!("Invalid TEMPO '{val}': {e}"))
                })?;
                tempo_bpm = Some(r);
            } else {
                break;
            }
        }
        self.expect_token(TokKind::LBrace)?;
        let mut parts = Vec::new();
        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            parts.push(self.parse_part()?);
        }
        self.expect_token(TokKind::RBrace)?;
        Ok(Score { tempo_bpm, parts })
    }

    fn parse_part(&mut self) -> Result<Part, Diagnostic> {
        self.expect_keyword("PART")?;
        let name = self.expect_value()?;
        self.expect_token(TokKind::LBrace)?;
        let mut staves = Vec::new();
        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            staves.push(self.parse_staff()?);
        }
        self.expect_token(TokKind::RBrace)?;
        Ok(Part { name, staves })
    }

    fn parse_staff(&mut self) -> Result<Staff, Diagnostic> {
        self.expect_keyword("STAFF")?;
        let mut id = None;
        let mut clef = None;
        while let TokKind::Ident(attr) = &self.peek().kind {
            let key = attr.clone();
            self.advance();
            let val = self.expect_value()?;
            if key.eq_ignore_ascii_case("id") {
                id = Some(val);
            } else if key.eq_ignore_ascii_case("CLEF") {
                clef = Some(match val.as_str() {
                    "G" | "g" => Clef::G,
                    "F" | "f" => Clef::F,
                    "C" | "c" => Clef::C,
                    _ => {
                        return Err(self.err(
                            DiagCode::EW006,
                            format!("Unknown clef '{val}' (expected G, F, or C)."),
                        ));
                    }
                });
            } else {
                return Err(self.err(
                    DiagCode::EW001,
                    format!("Unknown STAFF attribute '{key}'."),
                ));
            }
        }
        let id = id.ok_or_else(|| self.err(DiagCode::EW001, "STAFF missing 'id' attribute."))?;
        let clef =
            clef.ok_or_else(|| self.err(DiagCode::EW006, "STAFF missing 'CLEF' attribute."))?;
        self.expect_token(TokKind::LBrace)?;
        let mut measures = Vec::new();
        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            measures.push(self.parse_measure()?);
        }
        self.expect_token(TokKind::RBrace)?;
        Ok(Staff { id, clef, measures })
    }

    fn parse_measure(&mut self) -> Result<Measure, Diagnostic> {
        self.expect_keyword("MEASURE")?;
        let mut id = None;
        let mut time_sig = None;
        let mut repeat = None;
        let mut volta = None;
        let mut jump = None;

        while let TokKind::Ident(attr) = &self.peek().kind {
            let key = attr.clone();
            self.advance();
            let val = self.expect_value()?;
            if key.eq_ignore_ascii_case("id") {
                id = Some(val);
            } else if key.eq_ignore_ascii_case("TIME") {
                let (ns, ds) = val.split_once('/').ok_or_else(|| {
                    self.err(
                        DiagCode::EW002,
                        format!("Invalid TIME signature '{val}' (expected N/D)."),
                    )
                })?;
                let num: i64 = ns
                    .parse()
                    .map_err(|_| self.err(DiagCode::EW002, "Invalid TIME numerator."))?;
                let den: i64 = ds
                    .parse()
                    .map_err(|_| self.err(DiagCode::EW002, "Invalid TIME denominator."))?;
                if num <= 0 || den <= 0 {
                    return Err(self.err(DiagCode::EW002, "TIME signature must be positive."));
                }
                time_sig = Some((num, den));
            } else if key.eq_ignore_ascii_case("REPEAT") {
                repeat = Some(val);
            } else if key.eq_ignore_ascii_case("VOLTA") {
                let v: u32 = val
                    .parse()
                    .map_err(|_| self.err(DiagCode::EW005, "Invalid VOLTA number."))?;
                volta = Some(v);
            } else if key.eq_ignore_ascii_case("JUMP") {
                jump = Some(val);
            } else if key.eq_ignore_ascii_case("KEY") {
                // Accepted metadata attribute (key signature)
            } else {
                return Err(self.err(
                    DiagCode::EW001,
                    format!("Unknown MEASURE attribute '{key}'."),
                ));
            }
        }

        let id = id.ok_or_else(|| self.err(DiagCode::EW001, "MEASURE missing 'id' attribute."))?;
        self.expect_token(TokKind::LBrace)?;
        let mut voices = Vec::new();
        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            voices.push(self.parse_voice()?);
        }
        self.expect_token(TokKind::RBrace)?;
        Ok(Measure {
            id,
            time_sig,
            repeat,
            volta,
            jump,
            voices,
        })
    }

    fn parse_voice(&mut self) -> Result<Voice, Diagnostic> {
        self.expect_keyword("VOICE")?;
        let mut id = None;
        while let TokKind::Ident(attr) = &self.peek().kind {
            let key = attr.clone();
            self.advance();
            let val = self.expect_value()?;
            if key.eq_ignore_ascii_case("id") {
                id = Some(val);
            }
        }
        let id = id.ok_or_else(|| self.err(DiagCode::EW001, "VOICE missing 'id' attribute."))?;
        self.expect_token(TokKind::LBrace)?;
        let mut items = Vec::new();
        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            items.push(self.parse_voice_item()?);
        }
        self.expect_token(TokKind::RBrace)?;
        Ok(Voice { id, items })
    }

    fn parse_voice_item(&mut self) -> Result<VoiceItem, Diagnostic> {
        match &self.peek().kind {
            TokKind::Ident(kw) if kw.eq_ignore_ascii_case("NOTE") => {
                Ok(VoiceItem::Note(self.parse_note()?))
            }
            TokKind::Ident(kw) if kw.eq_ignore_ascii_case("REST") => self.parse_rest(),
            TokKind::Ident(kw) if kw.eq_ignore_ascii_case("CHORD") => self.parse_chord(),
            other => Err(self.err(
                DiagCode::EW001,
                format!("Expected NOTE, REST, or CHORD inside VOICE, found {other:?}."),
            )),
        }
    }

    fn parse_note(&mut self) -> Result<WsnlNote, Diagnostic> {
        self.expect_keyword("NOTE")?;
        let mut pitch: Option<i32> = None;
        let mut duration: Option<Rational> = None;
        let mut tie: Option<TieSpec> = None;
        let mut articulation: Option<String> = None;
        let mut dynamic: Option<u8> = None;

        while let TokKind::Ident(attr) = &self.peek().kind {
            let key = attr.clone();
            if key.eq_ignore_ascii_case("NOTE")
                || key.eq_ignore_ascii_case("REST")
                || key.eq_ignore_ascii_case("CHORD")
            {
                break;
            }
            self.advance();
            let val = self.expect_value()?;
            if key.eq_ignore_ascii_case("PITCH") {
                pitch = Some(parse_abs_pitch(&val).ok_or_else(|| {
                    self.err(DiagCode::EW006, format!("Invalid PITCH '{val}'."))
                })?);
            } else if key.eq_ignore_ascii_case("DURATION") {
                duration = Some(Rational::parse_str(&val).map_err(|e| {
                    self.err(DiagCode::EG004, format!("Invalid DURATION '{val}': {e}"))
                })?);
            } else if key.eq_ignore_ascii_case("TIE") {
                tie = Some(match val.to_ascii_lowercase().as_str() {
                    "start" => TieSpec::Start,
                    "stop" => TieSpec::Stop,
                    "both" => TieSpec::Both,
                    _ => {
                        return Err(self.err(
                            DiagCode::EW004,
                            format!("Invalid TIE value '{val}' (expected start, stop, or both)."),
                        ));
                    }
                });
            } else if key.eq_ignore_ascii_case("ACCIDENTAL") {
                // Already encoded in PITCH; accepted for compatibility with CFG 4.11.2.1
            } else if key.eq_ignore_ascii_case("ARTICULATION") {
                articulation = Some(val);
            } else if key.eq_ignore_ascii_case("DYNAMIC") {
                let vel = dynamic_mark_to_velocity(&val)
                    .or_else(|| val.parse::<u8>().ok())
                    .ok_or_else(|| {
                        self.err(DiagCode::EG005, format!("Invalid DYNAMIC '{val}'."))
                    })?;
                dynamic = Some(vel);
            } else {
                return Err(self.err(
                    DiagCode::EW001,
                    format!("Unknown NOTE attribute '{key}'."),
                ));
            }
        }
        if self.peek().kind == TokKind::Semi {
            self.advance();
        }
        let pitch = pitch.ok_or_else(|| self.err(DiagCode::EW006, "NOTE missing PITCH."))?;
        let duration =
            duration.ok_or_else(|| self.err(DiagCode::EG004, "NOTE missing DURATION."))?;
        Ok(WsnlNote {
            pitch,
            duration,
            tie,
            articulation,
            dynamic,
        })
    }

    fn parse_rest(&mut self) -> Result<VoiceItem, Diagnostic> {
        self.expect_keyword("REST")?;
        let mut duration: Option<Rational> = None;
        while let TokKind::Ident(attr) = &self.peek().kind {
            if attr.eq_ignore_ascii_case("DURATION") {
                self.advance();
                let val = self.expect_value()?;
                duration = Some(Rational::parse_str(&val).map_err(|e| {
                    self.err(DiagCode::EG004, format!("Invalid REST DURATION '{val}': {e}"))
                })?);
            } else {
                break;
            }
        }
        if self.peek().kind == TokKind::Semi {
            self.advance();
        }
        let duration =
            duration.ok_or_else(|| self.err(DiagCode::EG004, "REST missing DURATION."))?;
        Ok(VoiceItem::Rest { duration })
    }

    fn parse_chord(&mut self) -> Result<VoiceItem, Diagnostic> {
        self.expect_keyword("CHORD")?;
        self.expect_token(TokKind::LBrace)?;
        let mut notes = Vec::new();
        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            notes.push(self.parse_note()?);
        }
        self.expect_token(TokKind::RBrace)?;
        if self.peek().kind == TokKind::Semi {
            self.advance();
        }
        if notes.is_empty() {
            return Err(self.err(DiagCode::EW001, "CHORD block cannot be empty."));
        }
        Ok(VoiceItem::Chord { notes })
    }
}

pub fn parse_wsnl(source: &str) -> Result<Score, Vec<Diagnostic>> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let tokens = tokenize(source).map_err(|d| vec![d])?;
    let mut parser = Parser { tokens, pos: 0 };
    parser.parse_score().map_err(|d| vec![d])
}
