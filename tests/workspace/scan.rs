// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ident,
    Lifetime,
    Literal,
    Punct,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
    pub space_before: bool,
}

impl Token {
    pub fn is(&self, kind: Kind, text: &str) -> bool {
        self.kind == kind && self.text == text
    }

    pub fn punct(&self, text: &str) -> bool {
        self.is(Kind::Punct, text)
    }

    pub fn ident(&self, text: &str) -> bool {
        self.is(Kind::Ident, text)
    }
}

fn ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

pub fn tokens(source: &str) -> Vec<Token> {
    let s: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 1;
    let mut space = true;
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() {
            if c == '\n' {
                line += 1;
            }
            space = true;
            i += 1;
            continue;
        }
        if c == '/' && s.get(i + 1) == Some(&'/') {
            while i < s.len() && s[i] != '\n' {
                i += 1;
            }
            space = true;
            continue;
        }
        if c == '/' && s.get(i + 1) == Some(&'*') {
            let mut depth = 0;
            while i < s.len() {
                if s[i] == '/' && s.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if s[i] == '*' && s.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if s[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
            space = true;
            continue;
        }
        let start_line = line;
        let mut push = |kind: Kind, text: String, space: &mut bool| {
            out.push(Token {
                kind,
                text,
                line: start_line,
                space_before: *space,
            });
            *space = false;
        };
        let raw_at = if c == 'r' {
            Some(i + 1)
        } else if c == 'b' && s.get(i + 1) == Some(&'r') {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_at {
            let mut hashes = 0;
            while s.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if s.get(j) == Some(&'"') {
                j += 1;
                loop {
                    if j >= s.len() {
                        break;
                    }
                    if s[j] == '\n' {
                        line += 1;
                    }
                    if s[j] == '"' {
                        let mut k = 0;
                        while k < hashes && s.get(j + 1 + k) == Some(&'#') {
                            k += 1;
                        }
                        if k == hashes {
                            j += 1 + hashes;
                            break;
                        }
                    }
                    j += 1;
                }
                push(Kind::Literal, String::from("\"raw\""), &mut space);
                i = j;
                continue;
            }
            if c == 'r' && hashes == 1 && s.get(j).is_some_and(|&d| ident_start(d)) {
                let begin = j;
                while j < s.len() && ident_continue(s[j]) {
                    j += 1;
                }
                push(Kind::Ident, s[begin..j].iter().collect(), &mut space);
                i = j;
                continue;
            }
        }
        if c == '"' || ((c == 'b' || c == 'c') && s.get(i + 1) == Some(&'"')) {
            let mut j = if c == '"' { i + 1 } else { i + 2 };
            while j < s.len() && s[j] != '"' {
                if s[j] == '\\' {
                    j += 1;
                }
                if j < s.len() && s[j] == '\n' {
                    line += 1;
                }
                j += 1;
            }
            push(Kind::Literal, String::from("\"string\""), &mut space);
            i = j + 1;
            continue;
        }
        if c == 'b' && s.get(i + 1) == Some(&'\'') {
            let mut j = i + 2;
            while j < s.len() && s[j] != '\'' {
                if s[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            push(Kind::Literal, String::from("'c'"), &mut space);
            i = j + 1;
            continue;
        }
        if c == '\'' {
            if s.get(i + 1) == Some(&'\\') {
                let mut j = i + 2;
                while j < s.len() && s[j] != '\'' {
                    j += 1;
                }
                push(Kind::Literal, String::from("'c'"), &mut space);
                i = j + 1;
                continue;
            }
            if s.get(i + 2) == Some(&'\'') {
                push(Kind::Literal, String::from("'c'"), &mut space);
                i += 3;
                continue;
            }
            let mut j = i + 1;
            while j < s.len() && ident_continue(s[j]) {
                j += 1;
            }
            push(Kind::Lifetime, s[i..j].iter().collect(), &mut space);
            i = j;
            continue;
        }
        if ident_start(c) {
            let mut j = i;
            while j < s.len() && ident_continue(s[j]) {
                j += 1;
            }
            push(Kind::Ident, s[i..j].iter().collect(), &mut space);
            i = j;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            while j < s.len()
                && (ident_continue(s[j])
                    || (s[j] == '.' && s.get(j + 1).is_some_and(|d| d.is_ascii_digit())))
            {
                j += 1;
            }
            push(Kind::Literal, s[i..j].iter().collect(), &mut space);
            i = j;
            continue;
        }
        push(Kind::Punct, c.to_string(), &mut space);
        i += 1;
    }
    out
}
