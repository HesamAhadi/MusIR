use musir_core::{
    dynamic_mark_to_velocity, parse_abs_pitch, DiagCode, Diagnostic, Rational,
};

use crate::ast::{Cell, SbmlBlock, SbmlInstrument, SbmlProgram, SbmlRow};

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokKind {
    Ident(String),
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Colon,
    Comma,
    Semi,
    Hash,
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokKind,
    line: usize,
}

fn tokenize(src: &str) -> Vec<Token> {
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
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        match b {
            b'{' => { tokens.push(Token { kind: TokKind::LBrace, line }); i += 1; }
            b'}' => { tokens.push(Token { kind: TokKind::RBrace, line }); i += 1; }
            b'(' => { tokens.push(Token { kind: TokKind::LParen, line }); i += 1; }
            b')' => { tokens.push(Token { kind: TokKind::RParen, line }); i += 1; }
            b'[' => { tokens.push(Token { kind: TokKind::LBracket, line }); i += 1; }
            b']' => { tokens.push(Token { kind: TokKind::RBracket, line }); i += 1; }
            b':' => { tokens.push(Token { kind: TokKind::Colon, line }); i += 1; }
            b',' => { tokens.push(Token { kind: TokKind::Comma, line }); i += 1; }
            b';' => { tokens.push(Token { kind: TokKind::Semi, line }); i += 1; }
            b'#' => { tokens.push(Token { kind: TokKind::Hash, line }); i += 1; }
            _ => {
                let start = i;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c.is_ascii_whitespace()
                        || matches!(c, b'{' | b'}' | b'(' | b')' | b'[' | b']' | b':' | b',' | b';')
                    {
                        break;
                    }
                    // Allow '#' inside pitch labels like C#4, F#5 (when not at start of token)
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
    tokens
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

    fn expect(&mut self, expected: TokKind, code: DiagCode) -> Result<(), Diagnostic> {
        if self.peek().kind == expected {
            self.advance();
            Ok(())
        } else {
            Err(self.err(
                code,
                format!("Expected {expected:?}, found {:?}.", self.peek().kind),
            ))
        }
    }

    fn expect_ident(&mut self, code: DiagCode) -> Result<String, Diagnostic> {
        match self.advance().kind {
            TokKind::Ident(s) => Ok(s),
            other => Err(self.err(code, format!("Expected identifier/literal, found {other:?}."))),
        }
    }

    fn parse_program(&mut self) -> Result<SbmlProgram, Vec<Diagnostic>> {
        let mut errors = Vec::new();
        let mut tempo_count = 0usize;
        let mut bw_count = 0usize;
        let mut quantum: Option<Rational> = None;
        let mut block_width: Option<usize> = None;
        let mut bpm: Option<Rational> = None;
        let mut release_separation = true;
        let mut instruments = Vec::new();

        while self.peek().kind != TokKind::Eof {
            let kw = match &self.peek().kind {
                TokKind::Ident(s) => s.clone(),
                other => {
                    errors.push(self.err(
                        DiagCode::ES008,
                        format!("Unexpected token {other:?} at top level."),
                    ));
                    break;
                }
            };

            if kw.eq_ignore_ascii_case("TEMPO") {
                self.advance();
                tempo_count += 1;
                match self.expect_ident(DiagCode::ES008) {
                    Ok(val) => match Rational::parse_str(&val) {
                        Ok(r) if r.is_positive() => quantum = Some(r),
                        _ => errors.push(self.err(
                            DiagCode::EG004,
                            format!("Invalid TEMPO quantum '{val}'."),
                        )),
                    },
                    Err(d) => errors.push(d),
                }
                if self.peek().kind == TokKind::Semi {
                    self.advance();
                }
            } else if kw.eq_ignore_ascii_case("BLOCK_WIDTH") {
                self.advance();
                bw_count += 1;
                match self.expect_ident(DiagCode::ES008) {
                    Ok(val) => match val.parse::<usize>() {
                        Ok(w) if w > 0 => block_width = Some(w),
                        _ => errors.push(self.err(
                            DiagCode::ES008,
                            format!("Invalid BLOCK_WIDTH '{val}'."),
                        )),
                    },
                    Err(d) => errors.push(d),
                }
                if self.peek().kind == TokKind::Semi {
                    self.advance();
                }
            } else if kw.eq_ignore_ascii_case("BPM") {
                self.advance();
                if let Ok(val) = self.expect_ident(DiagCode::ES008) {
                    if let Ok(r) = Rational::parse_str(&val) {
                        bpm = Some(r);
                    }
                }
                if self.peek().kind == TokKind::Semi {
                    self.advance();
                }
            } else if kw.eq_ignore_ascii_case("RELEASE_SEPARATION") {
                self.advance();
                if let Ok(val) = self.expect_ident(DiagCode::ES004) {
                    release_separation = !matches!(
                        val.to_ascii_lowercase().as_str(),
                        "off" | "false" | "0"
                    );
                }
                if self.peek().kind == TokKind::Semi {
                    self.advance();
                }
            } else if kw.eq_ignore_ascii_case("INSTRUMENT") {
                match self.parse_instrument() {
                    Ok(inst) => instruments.push(inst),
                    Err(d) => {
                        errors.push(d);
                        break;
                    }
                }
            } else {
                errors.push(self.err(
                    DiagCode::ES008,
                    format!("Unknown top-level keyword '{kw}'."),
                ));
                break;
            }
        }

        if tempo_count != 1 {
            errors.push(Diagnostic::new(
                DiagCode::ES008,
                "global",
                format!("TEMPO declaration must appear exactly once (found {tempo_count})."),
            ));
        }
        if bw_count != 1 {
            errors.push(Diagnostic::new(
                DiagCode::ES008,
                "global",
                format!("BLOCK_WIDTH declaration must appear exactly once (found {bw_count})."),
            ));
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(SbmlProgram {
            quantum: quantum.expect("checked"),
            block_width: block_width.expect("checked"),
            bpm,
            release_separation,
            instruments,
        })
    }

    fn parse_instrument(&mut self) -> Result<SbmlInstrument, Diagnostic> {
        self.advance(); // INSTRUMENT
        let name = self.expect_ident(DiagCode::ES005)?;
        self.expect(TokKind::LBrace, DiagCode::ES005)?;
        let mut blocks = Vec::new();
        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            blocks.push(self.parse_block()?);
        }
        self.expect(TokKind::RBrace, DiagCode::ES005)?;
        Ok(SbmlInstrument { name, blocks })
    }

    fn parse_block(&mut self) -> Result<SbmlBlock, Diagnostic> {
        let kw = self.expect_ident(DiagCode::ES007)?;
        if !kw.eq_ignore_ascii_case("BLOCK") {
            return Err(self.err(DiagCode::ES007, format!("Expected BLOCK, found '{kw}'.")));
        }
        self.expect(TokKind::Hash, DiagCode::ES007)?;
        let idx_str = self.expect_ident(DiagCode::ES007)?;
        let index: u32 = idx_str
            .parse()
            .map_err(|_| self.err(DiagCode::ES007, format!("Invalid block index '#{idx_str}'.")))?;
        self.expect(TokKind::LBrace, DiagCode::ES007)?;
        let mut rows = Vec::new();
        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            rows.push(self.parse_row()?);
        }
        self.expect(TokKind::RBrace, DiagCode::ES007)?;
        Ok(SbmlBlock { index, rows })
    }

    fn parse_row(&mut self) -> Result<SbmlRow, Diagnostic> {
        let key_label = self.expect_ident(DiagCode::ES005)?;
        let pitch = if key_label.eq_ignore_ascii_case("rest") {
            None
        } else if let Ok(midi_num) = key_label.parse::<i32>() {
            Some(midi_num)
        } else if let Some(p) = parse_abs_pitch(&key_label) {
            Some(p)
        } else {
            return Err(self.err(
                DiagCode::EG001,
                format!("Invalid SBML key label '{key_label}'."),
            ));
        };
        self.expect(TokKind::Colon, DiagCode::ES006)?;

        let mut cells = Vec::new();
        loop {
            cells.push(self.parse_cell()?);
            if self.peek().kind == TokKind::Comma {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(TokKind::Semi, DiagCode::ES006)?;
        Ok(SbmlRow {
            pitch,
            key_label,
            cells,
        })
    }

    fn parse_cell(&mut self) -> Result<Cell, Diagnostic> {
        match &self.peek().kind {
            TokKind::LBracket => {
                self.advance();
                self.expect(TokKind::RBracket, DiagCode::ES006)?;
                Ok(Cell::Silent)
            }
            TokKind::Ident(s) if s.eq_ignore_ascii_case("silence") => {
                self.advance();
                Ok(Cell::Silent)
            }
            TokKind::LParen => {
                self.advance();
                let x_str = self.expect_ident(DiagCode::ES001)?;
                let remaining: u32 = x_str.parse().map_err(|_| {
                    self.err(DiagCode::ES001, format!("Invalid countdown value '{x_str}'."))
                })?;
                if remaining == 0 {
                    return Err(self.err(DiagCode::ES001, "Countdown value x must be >= 1."));
                }
                self.expect(TokKind::Comma, DiagCode::ES001)?;
                let flag_str = self.expect_ident(DiagCode::ES001)?;
                let is_attack = match flag_str.as_str() {
                    "1" => true,
                    "0" => false,
                    _ => {
                        return Err(self.err(
                            DiagCode::ES001,
                            format!("Invalid attack flag '{flag_str}' (expected 0 or 1)."),
                        ));
                    }
                };
                self.expect(TokKind::RParen, DiagCode::ES001)?;

                // Optional velocity suffix [v] or [mf] (Section 4.6.8.7)
                let mut velocity: u8 = 80;
                if self.peek().kind == TokKind::LBracket {
                    self.advance();
                    let v_str = self.expect_ident(DiagCode::EG005)?;
                    velocity = v_str
                        .parse::<u8>()
                        .ok()
                        .or_else(|| dynamic_mark_to_velocity(&v_str))
                        .ok_or_else(|| {
                            self.err(DiagCode::EG005, format!("Invalid cell velocity '{v_str}'."))
                        })?;
                    self.expect(TokKind::RBracket, DiagCode::EG005)?;
                }

                Ok(Cell::Active {
                    remaining,
                    is_attack,
                    velocity,
                })
            }
            other => Err(self.err(
                DiagCode::ES006,
                format!("Expected cell '(x,a)', '[]', or 'silence', found {other:?}."),
            )),
        }
    }
}

pub fn parse_sbml(source: &str) -> Result<SbmlProgram, Vec<Diagnostic>> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let tokens = tokenize(source);
    let mut parser = Parser { tokens, pos: 0 };
    parser.parse_program()
}
