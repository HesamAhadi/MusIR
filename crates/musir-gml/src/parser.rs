use musir_core::{
    dynamic_mark_to_velocity, parse_abs_pitch, DiagCode, Diagnostic, Rational,
};

use crate::ast::{
    EdgeKind, GmlDur, GmlEdge, GmlLoop, GmlPage, GmlPitch, GmlScore, GmlVertex,
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokKind {
    Ident(String),
    Label(String),
    LBrace,
    RBrace,
    LParen,
    RParen,
    Colon,
    Comma,
    Semi,
    ArrowSeq,  // ->
    ArrowSim,  // =>
    ArrowCond, // -->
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
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'-' && i + 2 < bytes.len() && bytes[i + 1] == b'-' && bytes[i + 2] == b'>' {
            tokens.push(Token { kind: TokKind::ArrowCond, line });
            i += 3;
            continue;
        }
        if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'>' {
            tokens.push(Token { kind: TokKind::ArrowSeq, line });
            i += 2;
            continue;
        }
        if b == b'=' && i + 1 < bytes.len() && bytes[i + 1] == b'>' {
            tokens.push(Token { kind: TokKind::ArrowSim, line });
            i += 2;
            continue;
        }

        match b {
            b'{' => { tokens.push(Token { kind: TokKind::LBrace, line }); i += 1; }
            b'}' => { tokens.push(Token { kind: TokKind::RBrace, line }); i += 1; }
            b'(' => { tokens.push(Token { kind: TokKind::LParen, line }); i += 1; }
            b')' => { tokens.push(Token { kind: TokKind::RParen, line }); i += 1; }
            b':' => { tokens.push(Token { kind: TokKind::Colon, line }); i += 1; }
            b',' => { tokens.push(Token { kind: TokKind::Comma, line }); i += 1; }
            b';' => { tokens.push(Token { kind: TokKind::Semi, line }); i += 1; }
            b'@' => {
                i += 1;
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
                {
                    i += 1;
                }
                if i == start {
                    return Err(Diagnostic::new(
                        DiagCode::EGML006,
                        format!("line {line}"),
                        "Empty label after '@'.",
                    ));
                }
                let name = String::from_utf8_lossy(&bytes[start..i]).to_string();
                tokens.push(Token { kind: TokKind::Label(name), line });
            }
            _ => {
                let start = i;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c.is_ascii_whitespace()
                        || matches!(c, b'{' | b'}' | b'(' | b')' | b':' | b',' | b';' | b'@')
                    {
                        break;
                    }
                    if (c == b'-' && i + 1 < bytes.len() && (bytes[i + 1] == b'>' || (bytes[i + 1] == b'-' && i + 2 < bytes.len() && bytes[i + 2] == b'>')))
                        || (c == b'=' && i + 1 < bytes.len() && bytes[i + 1] == b'>')
                        || (c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/')
                    {
                        break;
                    }
                    i += 1;
                }
                if i == start {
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
    anon_loop_counter: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> Token {
        let t = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        t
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
            other => Err(self.err(code, format!("Expected identifier, found {other:?}."))),
        }
    }

    fn expect_label(&mut self, code: DiagCode) -> Result<String, Diagnostic> {
        match self.advance().kind {
            TokKind::Label(s) => Ok(s),
            other => Err(self.err(code, format!("Expected @label, found {other:?}."))),
        }
    }

    fn parse_score(&mut self) -> Result<GmlScore, Vec<Diagnostic>> {
        let mut bpm = None;
        let mut pages = Vec::new();
        while self.peek().kind != TokKind::Eof {
            match &self.peek().kind {
                TokKind::Ident(s) if s.eq_ignore_ascii_case("BPM") => {
                    self.advance();
                    let v = self.expect_ident(DiagCode::WG002).map_err(|d| vec![d])?;
                    let r = Rational::parse_str(&v).map_err(|e| {
                        vec![self.err(DiagCode::WG002, format!("Invalid BPM '{v}': {e}"))]
                    })?;
                    bpm = Some(r);
                    if self.peek().kind == TokKind::Semi {
                        self.advance();
                    }
                }
                TokKind::Ident(s) if s.eq_ignore_ascii_case("page") => {
                    pages.push(self.parse_page().map_err(|d| vec![d])?);
                }
                other => {
                    return Err(vec![self.err(
                        DiagCode::EGML004,
                        format!("Expected 'page' or 'BPM', found {other:?}."),
                    )]);
                }
            }
        }
        Ok(GmlScore { bpm, pages })
    }

    fn parse_page(&mut self) -> Result<GmlPage, Diagnostic> {
        let line = self.peek().line;
        self.advance(); // 'page'
        let instrument = self.expect_ident(DiagCode::EGML004)?;
        self.expect(TokKind::LBrace, DiagCode::EGML004)?;

        let mut page = GmlPage {
            instrument,
            vertices: Vec::new(),
            edges: Vec::new(),
            loops: Vec::new(),
            line,
        };

        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            self.parse_statement(&mut page, None)?;
        }
        self.expect(TokKind::RBrace, DiagCode::EGML004)?;
        Ok(page)
    }

    fn parse_statement(
        &mut self,
        page: &mut GmlPage,
        current_loop: Option<usize>,
    ) -> Result<(), Diagnostic> {
        match self.peek().kind.clone() {
            TokKind::Ident(kw) if kw.eq_ignore_ascii_case("loop") => {
                self.parse_loop(page)?;
            }
            TokKind::Label(lbl) => {
                let line = self.peek().line;
                self.advance();
                match self.peek().kind.clone() {
                    TokKind::Colon => {
                        self.advance();
                        let v = self.parse_vertex_body(lbl, current_loop, line)?;
                        if let Some(lid) = current_loop {
                            page.loops[lid].vertices.push(v.label.clone());
                        }
                        page.vertices.push(v);
                    }
                    TokKind::ArrowSeq | TokKind::ArrowCond => {
                        let kind = if self.advance().kind == TokKind::ArrowSeq {
                            EdgeKind::Sequential
                        } else {
                            EdgeKind::Conditional
                        };
                        let to = self.expect_label(DiagCode::EGML006)?;
                        let weight = self.parse_optional_weight()?;
                        if self.peek().kind == TokKind::Semi {
                            self.advance();
                        }
                        page.edges.push(GmlEdge {
                            from: lbl,
                            to,
                            kind,
                            weight,
                            is_continue: false,
                            line,
                        });
                    }
                    TokKind::ArrowSim => {
                        self.advance();
                        if self.peek().kind == TokKind::LParen {
                            // BranchDecl syntactic sugar: @u => (@v1, @v2, ...);
                            self.advance();
                            loop {
                                let tgt = self.expect_label(DiagCode::EGML006)?;
                                page.edges.push(GmlEdge {
                                    from: lbl.clone(),
                                    to: tgt,
                                    kind: EdgeKind::Simultaneous,
                                    weight: Some(Rational::ZERO),
                                    is_continue: false,
                                    line,
                                });
                                if self.peek().kind == TokKind::Comma {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                            self.expect(TokKind::RParen, DiagCode::EGML006)?;
                        } else {
                            let to = self.expect_label(DiagCode::EGML006)?;
                            let weight = self.parse_optional_weight()?.or(Some(Rational::ZERO));
                            page.edges.push(GmlEdge {
                                from: lbl,
                                to,
                                kind: EdgeKind::Simultaneous,
                                weight,
                                is_continue: false,
                                line,
                            });
                        }
                        if self.peek().kind == TokKind::Semi {
                            self.advance();
                        }
                    }
                    TokKind::Ident(kw) if kw.eq_ignore_ascii_case("continue") => {
                        self.advance();
                        let to = self.expect_label(DiagCode::EGML006)?;
                        let weight = self.parse_optional_weight()?;
                        if self.peek().kind == TokKind::Semi {
                            self.advance();
                        }
                        page.edges.push(GmlEdge {
                            from: lbl,
                            to,
                            kind: EdgeKind::Sequential,
                            weight,
                            is_continue: true,
                            line,
                        });
                    }
                    other => {
                        return Err(self.err(
                            DiagCode::EGML006,
                            format!("Unexpected token {other:?} after label '@{lbl}'."),
                        ));
                    }
                }
            }
            other => {
                return Err(self.err(
                    DiagCode::EGML006,
                    format!("Expected vertex/edge/loop statement, found {other:?}."),
                ));
            }
        }
        Ok(())
    }

    fn parse_vertex_body(
        &mut self,
        label: String,
        loop_id: Option<usize>,
        line: usize,
    ) -> Result<GmlVertex, Diagnostic> {
        let p_str = self.expect_ident(DiagCode::EG001)?;
        let pitch = if p_str.eq_ignore_ascii_case("rest") {
            GmlPitch::Rest
        } else if (p_str.starts_with('+') || p_str.starts_with('-')) && p_str.len() > 1 {
            let d: i32 = p_str.parse().map_err(|_| {
                self.err(DiagCode::EG001, format!("Invalid relative pitch '{p_str}'."))
            })?;
            GmlPitch::Rel(d)
        } else if let Some(abs_p) = parse_abs_pitch(&p_str) {
            GmlPitch::Abs(abs_p)
        } else if let Ok(m) = p_str.parse::<i32>() {
            GmlPitch::Abs(m)
        } else {
            return Err(self.err(DiagCode::EG001, format!("Invalid GML pitch '{p_str}'.")));
        };

        let d_str = self.expect_ident(DiagCode::EG004)?;
        let duration = if let Some(sc) = d_str.strip_prefix('*') {
            let r = Rational::parse_str(sc).map_err(|e| {
                self.err(DiagCode::EG004, format!("Invalid GML duration scale '{d_str}': {e}"))
            })?;
            GmlDur::Scale(r)
        } else {
            let r = Rational::parse_str(&d_str).map_err(|e| {
                self.err(DiagCode::EG004, format!("Invalid GML duration '{d_str}': {e}"))
            })?;
            if !r.is_positive() {
                return Err(self.err(DiagCode::EG004, "GML vertex duration must be positive."));
            }
            GmlDur::Abs(r)
        };

        let mut velocity: u8 = 80; // Default mf (Section 4.8.6.5)
        let mut is_dead = false;

        while let TokKind::Ident(opt) = &self.peek().kind {
            let word = opt.clone();
            if word.eq_ignore_ascii_case("dead") {
                self.advance();
                is_dead = true;
            } else if let Some(v) = dynamic_mark_to_velocity(&word) {
                self.advance();
                velocity = v;
            } else if let Ok(v) = word.parse::<u8>() {
                if v > 127 {
                    return Err(self.err(DiagCode::EG005, format!("Velocity {v} exceeds 127.")));
                }
                self.advance();
                velocity = v;
            } else {
                break;
            }
        }

        if self.peek().kind == TokKind::Semi {
            self.advance();
        }

        Ok(GmlVertex {
            label,
            pitch,
            duration,
            velocity,
            is_dead,
            loop_id,
            line,
        })
    }

    fn parse_optional_weight(&mut self) -> Result<Option<Rational>, Diagnostic> {
        if let TokKind::Ident(w_str) = &self.peek().kind {
            if let Ok(r) = Rational::parse_str(w_str) {
                if !r.is_non_negative() {
                    return Err(self.err(DiagCode::EG004, "Edge weight must be non-negative."));
                }
                self.advance();
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    fn parse_loop(&mut self, page: &mut GmlPage) -> Result<(), Diagnostic> {
        let line = self.peek().line;
        self.advance(); // 'loop'
        let name = if let TokKind::Label(lbl) = self.peek().kind.clone() {
            self.advance();
            lbl
        } else {
            self.anon_loop_counter += 1;
            format!("__loop_{}", self.anon_loop_counter)
        };

        self.expect(TokKind::LBrace, DiagCode::EGML001)?;
        let loop_idx = page.loops.len();
        page.loops.push(GmlLoop {
            name,
            vertices: Vec::new(),
            repeat: 1,
            transform_target: None,
            line,
        });

        while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
            self.parse_statement(page, Some(loop_idx))?;
        }
        self.expect(TokKind::RBrace, DiagCode::EGML001)?;

        let rep_kw = self.expect_ident(DiagCode::EGML001)?;
        if !rep_kw.eq_ignore_ascii_case("repeat") {
            return Err(self.err(
                DiagCode::EGML001,
                format!("Expected 'repeat' after loop body, found '{rep_kw}'."),
            ));
        }

        let count_str = self.expect_ident(DiagCode::EGML001)?;
        let repeat: u32 = count_str.parse().map_err(|_| {
            self.err(DiagCode::EGML001, format!("Invalid repeat count '{count_str}'."))
        })?;
        page.loops[loop_idx].repeat = repeat;

        // Optional 'times' keyword (Section 4.8.6.5)
        if let TokKind::Ident(kw) = &self.peek().kind {
            if kw.eq_ignore_ascii_case("times") {
                self.advance();
            }
        }

        // Optional 'transform @target' clause
        if let TokKind::Ident(kw) = &self.peek().kind {
            if kw.eq_ignore_ascii_case("transform") {
                self.advance();
                let tgt = self.expect_label(DiagCode::EGML002)?;
                page.loops[loop_idx].transform_target = Some(tgt);
            }
        }

        if self.peek().kind == TokKind::Semi {
            self.advance();
        }
        Ok(())
    }
}

pub fn parse_gml(source: &str) -> Result<GmlScore, Vec<Diagnostic>> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let tokens = tokenize(source).map_err(|d| vec![d])?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        anon_loop_counter: 0,
    };
    parser.parse_score()
}
