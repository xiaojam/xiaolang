use crate::token::{Span, Token, TokenKind};

pub struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    pub fn tokenize(&mut self) -> Result<Vec<Token>, String> {
        let mut tokens = Vec::new();
        while !self.is_at_end() {
            self.skip_whitespace_and_comments()?;
            if self.is_at_end() {
                break;
            }
            tokens.push(self.next_token()?);
        }
        tokens.push(Token {
            kind: TokenKind::Eof,
            lexeme: String::new(),
            span: Span {
                line: self.line,
                col: self.col,
            },
        });
        Ok(tokens)
    }

    fn is_at_end(&self) -> bool {
        self.pos >= self.chars.len()
    }

    fn peek(&self) -> char {
        self.chars.get(self.pos).copied().unwrap_or('\0')
    }

    fn peek_next(&self) -> char {
        self.chars.get(self.pos + 1).copied().unwrap_or('\0')
    }

    fn advance(&mut self) -> char {
        let ch = self.peek();
        self.pos += 1;
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        ch
    }

    fn match_char(&mut self, expected: char) -> bool {
        if self.peek() == expected {
            self.advance();
            true
        } else {
            false
        }
    }

    fn skip_whitespace_and_comments(&mut self) -> Result<(), String> {
        loop {
            while !self.is_at_end() && self.peek().is_whitespace() {
                self.advance();
            }
            if self.peek() == '/' && self.peek_next() == '/' {
                while !self.is_at_end() && self.peek() != '\n' {
                    self.advance();
                }
            } else if self.peek() == '/' && self.peek_next() == '*' {
                let start_line = self.line;
                let start_col = self.col;
                self.advance();
                self.advance();
                let mut closed = false;
                while !self.is_at_end() {
                    if self.peek() == '*' && self.peek_next() == '/' {
                        self.advance();
                        self.advance();
                        closed = true;
                        break;
                    }
                    self.advance();
                }
                if !closed {
                    return Err(format!(
                        "On line {} (column {}): I found a multi-line comment '/*' that was never closed with '*/'.",
                        start_line, start_col
                    ));
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    fn next_token(&mut self) -> Result<Token, String> {
        let start_line = self.line;
        let start_col = self.col;
        let ch = self.advance();

        let make_tok = |kind: TokenKind, lexeme: &str| Token {
            kind,
            lexeme: lexeme.to_string(),
            span: Span {
                line: start_line,
                col: start_col,
            },
        };

        let tok = match ch {
            '(' => make_tok(TokenKind::LeftParen, "("),
            ')' => make_tok(TokenKind::RightParen, ")"),
            '{' => make_tok(TokenKind::LeftBrace, "{"),
            '}' => make_tok(TokenKind::RightBrace, "}"),
            '[' => make_tok(TokenKind::LeftBracket, "["),
            ']' => make_tok(TokenKind::RightBracket, "]"),
            ',' => make_tok(TokenKind::Comma, ","),
            '.' => make_tok(TokenKind::Dot, "."),
            ';' => make_tok(TokenKind::Semicolon, ";"),
            ':' => make_tok(TokenKind::Colon, ":"),
            '@' => make_tok(TokenKind::At, "@"),
            '%' => make_tok(TokenKind::Percent, "%"),
            '+' => {
                if self.match_char('=') {
                    make_tok(TokenKind::PlusEqual, "+=")
                } else {
                    make_tok(TokenKind::Plus, "+")
                }
            }
            '-' => {
                if self.match_char('>') {
                    make_tok(TokenKind::Arrow, "->")
                } else if self.match_char('=') {
                    make_tok(TokenKind::MinusEqual, "-=")
                } else {
                    make_tok(TokenKind::Minus, "-")
                }
            }
            '*' => {
                if self.match_char('=') {
                    make_tok(TokenKind::StarEqual, "*=")
                } else {
                    make_tok(TokenKind::Star, "*")
                }
            }
            '/' => {
                if self.match_char('=') {
                    make_tok(TokenKind::SlashEqual, "/=")
                } else {
                    make_tok(TokenKind::Slash, "/")
                }
            }
            '?' => {
                if self.match_char('.') {
                    make_tok(TokenKind::QuestionDot, "?.")
                } else if self.match_char('?') {
                    make_tok(TokenKind::QuestionQuestion, "??")
                } else {
                    make_tok(TokenKind::Question, "?")
                }
            }
            '!' => {
                if self.match_char('=') {
                    make_tok(TokenKind::BangEqual, "!=")
                } else {
                    make_tok(TokenKind::Bang, "!")
                }
            }
            '=' => {
                if self.match_char('=') {
                    make_tok(TokenKind::EqualEqual, "==")
                } else if self.match_char('>') {
                    make_tok(TokenKind::FatArrow, "=>")
                } else {
                    make_tok(TokenKind::Equal, "=")
                }
            }
            '>' => {
                if self.match_char('=') {
                    make_tok(TokenKind::GreaterEqual, ">=")
                } else {
                    make_tok(TokenKind::Greater, ">")
                }
            }
            '<' => {
                if self.match_char('=') {
                    make_tok(TokenKind::LessEqual, "<=")
                } else {
                    make_tok(TokenKind::Less, "<")
                }
            }
            '&' if self.match_char('&') => make_tok(TokenKind::AndAnd, "&&"),
            '|' if self.match_char('|') => make_tok(TokenKind::OrOr, "||"),
            '"' | '\'' => return self.read_string(ch, start_line, start_col),
            c if c.is_ascii_digit() => return self.read_number(c, start_line, start_col),
            c if c.is_ascii_alphabetic() || c == '_' => {
                return Ok(self.read_identifier(c, start_line, start_col))
            }
            other => {
                return Err(format!(
                    "On line {} (column {}): I did not expect the character '{}'.",
                    start_line, start_col, other
                ))
            }
        };

        Ok(tok)
    }

    fn read_string(
        &mut self,
        quote: char,
        start_line: usize,
        start_col: usize,
    ) -> Result<Token, String> {
        let mut out = String::new();
        while !self.is_at_end() && self.peek() != quote {
            let c = self.advance();
            if c == '\\' {
                if self.is_at_end() {
                    break;
                }
                let esc = self.advance();
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    '$' => {
                        out.push('\\');
                        out.push('$');
                    }
                    other => out.push(other),
                }
            } else {
                out.push(c);
            }
        }
        if self.is_at_end() {
            return Err(format!(
                "On line {} (column {}): This text starts with {} but is missing its closing {}.",
                start_line, start_col, quote, quote
            ));
        }
        self.advance();
        Ok(Token {
            kind: TokenKind::String(out.clone()),
            lexeme: out,
            span: Span {
                line: start_line,
                col: start_col,
            },
        })
    }

    fn read_number(
        &mut self,
        first: char,
        start_line: usize,
        start_col: usize,
    ) -> Result<Token, String> {
        let mut num = String::new();
        num.push(first);
        let mut is_float = false;

        while !self.is_at_end() {
            let c = self.peek();
            if c.is_ascii_digit() {
                num.push(self.advance());
            } else if c == '.' && !is_float && self.peek_next().is_ascii_digit() {
                is_float = true;
                num.push(self.advance());
            } else {
                break;
            }
        }

        if is_float {
            let val: f64 = num.parse().map_err(|_| {
                format!(
                    "On line {} (column {}): '{}' is not a valid decimal number.",
                    start_line, start_col, num
                )
            })?;
            Ok(Token {
                kind: TokenKind::Float(val),
                lexeme: num,
                span: Span {
                    line: start_line,
                    col: start_col,
                },
            })
        } else {
            let val: i64 = num.parse().map_err(|_| {
                format!(
                    "On line {} (column {}): '{}' is not a valid whole number.",
                    start_line, start_col, num
                )
            })?;
            Ok(Token {
                kind: TokenKind::Int(val),
                lexeme: num,
                span: Span {
                    line: start_line,
                    col: start_col,
                },
            })
        }
    }

    fn read_identifier(&mut self, first: char, start_line: usize, start_col: usize) -> Token {
        let mut text = String::new();
        text.push(first);
        while !self.is_at_end() && (self.peek().is_ascii_alphanumeric() || self.peek() == '_') {
            text.push(self.advance());
        }

        let kind = match text.as_str() {
            "set" => TokenKind::Set,
            "fixed" => TokenKind::Fixed,
            "function" => TokenKind::Function,
            "class" => TokenKind::Class,
            "enum" => TokenKind::Enum,
            "extends" => TokenKind::Extends,
            "abstract" => TokenKind::Abstract,
            "static" | "shared" => TokenKind::Static,
            "override" => TokenKind::Override,
            "interface" => TokenKind::Interface,
            "implements" => TokenKind::Implements,
            "public" => TokenKind::Public,
            "private" => TokenKind::Private,
            "protected" => TokenKind::Protected,
            "make" => TokenKind::Make,
            "this" => TokenKind::This,
            "super" => TokenKind::Super,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "repeat" => TokenKind::Repeat,
            "to" => TokenKind::To,
            "in" => TokenKind::In,
            "is" => TokenKind::Is,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "match" => TokenKind::Match,
            "return" => TokenKind::Return,
            "show" => TokenKind::Show,
            "true" | "yes" => TokenKind::True,
            "false" | "no" => TokenKind::False,
            "null" | "nil" => TokenKind::Null,
            "try" => TokenKind::Try,
            "catch" => TokenKind::Catch,
            "finally" => TokenKind::Finally,
            "throw" => TokenKind::Throw,
            "import" => TokenKind::Import,
            "from" => TokenKind::From,
            "export" => TokenKind::Export,
            "spawn" => TokenKind::Spawn,
            "background" => TokenKind::Background,
            "sleep" => TokenKind::Sleep,
            "wait" => TokenKind::Wait,
            "repository" => TokenKind::Repository,
            "dto" => TokenKind::Dto,
            "mapper" => TokenKind::Mapper,
            "maybe" => TokenKind::Maybe,
            "or" => TokenKind::Or,
            "many" => TokenKind::Many,
            "cleanup" => TokenKind::Cleanup,
            "alias" => TokenKind::Alias,
            "extend" => TokenKind::Extend,
            _ => TokenKind::Identifier(text.clone()),
        };

        Token {
            kind,
            lexeme: text,
            span: Span {
                line: start_line,
                col: start_col,
            },
        }
    }
}
