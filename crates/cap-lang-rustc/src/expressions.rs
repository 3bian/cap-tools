// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::edition::Edition;
use crate::kind::Kind;
use crate::parser::Parser;
use crate::problem::Problem;
use cap_common::export::lower::{NOTE_LENGTH, origin_meta_at, read_note};

impl Parser {
    /// `expression = assignment ;`
    pub fn expression(&mut self) -> Result<(), Problem> {
        self.enter()?;
        self.open += 1;
        self.assignment()?;
        self.open -= 1;
        self.leave();
        Ok(())
    }

    /// `assignment = range , [ assignment_operator , assignment ] ;`
    pub fn assignment(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.range()?;
        if self.starts_assignment_operator() {
            let operator = self.assignment_operator()?;
            self.out.insert(mark, b"(set! ")?;
            if operator.is_empty() {
                self.write(b" ")?;
                self.enter()?;
                self.assignment()?;
                self.leave();
                return self.write(b")");
            }
            let place = mark + 6;
            let end = self.out.mark();
            self.write(b" (")?;
            self.write(operator)?;
            self.write(b" ")?;
            self.out.copy(place, end)?;
            self.write(b" ")?;
            self.enter()?;
            self.assignment()?;
            self.leave();
            self.write(b"))")?;
        }
        Ok(())
    }

    /// `assignment_operator = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" ;`
    pub fn assignment_operator(&mut self) -> Result<&'static [u8], Problem> {
        let form: &'static [u8] = if self.at(b"=") {
            b""
        } else if self.at(b"+=") {
            b"add.trap"
        } else if self.at(b"-=") {
            b"sub.trap"
        } else if self.at(b"*=") {
            b"mul.trap"
        } else if self.at(b"/=") {
            b"div.trap"
        } else if self.at(b"%=") {
            b"rem.trap"
        } else if self.at(b"&=") {
            b"and"
        } else if self.at(b"|=") {
            b"or"
        } else if self.at(b"^=") {
            b"xor"
        } else if self.at(b"<<=") {
            b"shl.trap"
        } else if self.at(b">>=") {
            b"shr.trap"
        } else {
            return Err(self.expected(&[b"an assignment operator"]));
        };
        self.take()?;
        Ok(form)
    }

    /// `range = ".." , [ logical_or ] | "..=" , logical_or | logical_or , [ ".." , [ logical_or ] | "..=" , logical_or ] ;`
    pub fn range(&mut self) -> Result<(), Problem> {
        if self.at(b"..") {
            self.take()?;
            if self.starts_expression() {
                self.write(b"(range-to ")?;
                self.logical_or()?;
                return self.write(b")");
            }
            return self.write(b"(range-full)");
        }
        if self.at(b"..=") {
            self.take()?;
            self.write(b"(range-to-inclusive ")?;
            self.logical_or()?;
            return self.write(b")");
        }
        let mark = self.out.mark();
        self.logical_or()?;
        if self.at(b"..") {
            self.take()?;
            if self.starts_expression() {
                self.out.insert(mark, b"(range ")?;
                self.write(b" ")?;
                self.logical_or()?;
            } else {
                self.out.insert(mark, b"(range-from ")?;
            }
            self.write(b")")?;
        } else if self.at(b"..=") {
            self.take()?;
            self.out.insert(mark, b"(range-inclusive ")?;
            self.write(b" ")?;
            self.logical_or()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `logical_or = logical_and , { "||" , logical_and } ;`
    pub fn logical_or(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.logical_and()?;
        while self.at(b"||") {
            if self.in_condition && self.chained_let {
                return Err(self.fail(&[b"a `let` chain cannot use `||`"]));
            }
            self.take()?;
            self.out.insert(mark, b"(if ")?;
            self.write(b" true ")?;
            self.logical_and()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `logical_and = conjunct , { "&&" , conjunct } ;`
    pub fn logical_and(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.conjunct()?;
        while self.at(b"&&") {
            self.take()?;
            self.out.insert(mark, b"(if ")?;
            self.write(b" ")?;
            self.conjunct()?;
            if self.chained_let && self.edition == Edition::Rust2021 {
                return Err(self.fail(&[b"a `let` chain needs edition 2024"]));
            }
            self.write(b" false)")?;
        }
        Ok(())
    }

    /// `comparison = bit_or , [ comparison_operator , bit_or ] ;`
    pub fn comparison(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.bit_or()?;
        if self.starts_comparison_operator() {
            let form = self.comparison_operator()?;
            self.out.insert(mark, form)?;
            self.write(b" ")?;
            self.bit_or()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `comparison_operator = "==" | "!=" | "<" | ">" | "<=" | ">=" ;`
    pub fn comparison_operator(&mut self) -> Result<&'static [u8], Problem> {
        let form: &'static [u8] = if self.at(b"==") {
            b"(eq "
        } else if self.at(b"!=") {
            b"(ne "
        } else if self.at(b"<") {
            b"(lt "
        } else if self.at(b">") {
            b"(gt "
        } else if self.at(b"<=") {
            b"(le "
        } else if self.at(b">=") {
            b"(ge "
        } else {
            return Err(self.expected(&[b"a comparison"]));
        };
        self.take()?;
        Ok(form)
    }

    /// `bit_or = bit_xor , { "|" , bit_xor } ;`
    pub fn bit_or(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.bit_xor()?;
        while self.at(b"|") {
            self.take()?;
            self.out.insert(mark, b"(or ")?;
            self.write(b" ")?;
            self.bit_xor()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `bit_xor = bit_and , { "^" , bit_and } ;`
    pub fn bit_xor(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.bit_and()?;
        while self.at(b"^") {
            self.take()?;
            self.out.insert(mark, b"(xor ")?;
            self.write(b" ")?;
            self.bit_and()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `bit_and = shift , { "&" , shift } ;`
    pub fn bit_and(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.shift()?;
        while self.at(b"&") {
            self.take()?;
            self.out.insert(mark, b"(and ")?;
            self.write(b" ")?;
            self.shift()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `shift = additive , { ( "<<" | ">>" ) , additive } ;`
    pub fn shift(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.additive()?;
        while self.at(b"<<") || self.at(b">>") {
            let form: &[u8] = if self.at(b"<<") {
                b"(shl.trap "
            } else {
                b"(shr.trap "
            };
            self.take()?;
            self.out.insert(mark, form)?;
            self.write(b" ")?;
            self.additive()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `additive = multiplicative , { ( "+" | "-" ) , multiplicative } ;`
    pub fn additive(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.multiplicative()?;
        while self.at(b"+") || self.at(b"-") {
            let form: &[u8] = if self.at(b"+") {
                b"(add.trap "
            } else {
                b"(sub.trap "
            };
            self.take()?;
            self.out.insert(mark, form)?;
            self.write(b" ")?;
            self.multiplicative()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `multiplicative = cast , { ( "*" | "/" | "%" ) , cast } ;`
    pub fn multiplicative(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.cast()?;
        while self.at(b"*") || self.at(b"/") || self.at(b"%") {
            let form: &[u8] = if self.at(b"*") {
                b"(mul.trap "
            } else if self.at(b"/") {
                b"(div.trap "
            } else {
                b"(rem.trap "
            };
            self.take()?;
            self.out.insert(mark, form)?;
            self.write(b" ")?;
            self.cast()?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `cast = unary , { "as" , type_expression } ;`
    pub fn cast(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.unary()?;
        while self.at(b"as") {
            self.take()?;
            self.out.insert(mark, b"(cast ")?;
            let end = self.out.mark();
            self.type_expression()?;
            self.write(b" ")?;
            self.out.rotate(mark + 6, end);
            self.write(b")")?;
        }
        Ok(())
    }

    /// `unary = ( "-" | "!" | "*" | "&" , [ "mut" | "raw" , ( "const" | "mut" ) ] | "&&" , [ "mut" ] ) , unary | postfix ;`
    pub fn unary(&mut self) -> Result<(), Problem> {
        if self.at(b"-") {
            self.take()?;
            let mark = self.out.mark();
            self.enter()?;
            self.unary()?;
            self.leave();
            if let Some(off) = self.number_sign_offset(mark) {
                return self.out.insert(mark + off, b"-");
            }
            self.out.insert(mark, b"(sub.trap 0 ")?;
            self.write(b")")
        } else if self.at(b"!") {
            self.take()?;
            self.write(b"(not ")?;
            self.enter()?;
            self.unary()?;
            self.leave();
            self.write(b")")
        } else if self.at(b"*") {
            self.take()?;
            self.write(b"(deref ")?;
            self.enter()?;
            self.unary()?;
            self.leave();
            self.write(b")")
        } else if self.at(b"&") {
            self.take()?;
            if self.kind() == Kind::Identifier && self.lexer.text() == b"raw" {
                self.take()?;
                if self.at(b"const") || self.at(b"mut") {
                    self.take()?;
                    self.write(b"(addr-of ")?;
                } else {
                    self.raw_segment = true;
                    self.write(b"(borrow ")?;
                }
            } else if self.at(b"mut") {
                self.take()?;
                self.write(b"(borrow-mut ")?;
            } else {
                self.write(b"(borrow ")?;
            }
            self.enter()?;
            self.unary()?;
            self.leave();
            self.write(b")")
        } else if self.at(b"&&") {
            self.take()?;
            if self.at(b"mut") {
                self.take()?;
                self.write(b"(borrow (borrow-mut ")?;
            } else {
                self.write(b"(borrow (borrow ")?;
            }
            self.enter()?;
            self.unary()?;
            self.leave();
            self.write(b"))")
        } else {
            self.postfix()
        }
    }

    /// `postfix = primary , { "?" | "." , member | "(" , [ arguments ] , ")" | "[" , expression , "]" } ;`
    pub fn postfix(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.primary()?;
        loop {
            if self.at(b"?") {
                self.take()?;
                self.out.insert(mark, b"(? ")?;
                self.write(b")")?;
            } else if self.at(b".") {
                self.take()?;
                self.member(mark)?;
            } else if self.at(b"(") {
                self.take()?;
                let callee = self.out.since(mark);
                if let Some(p) = callee.strip_suffix(b".from")
                    && PRIMITIVES.contains(&p)
                {
                    let mut t = [0u8; 16];
                    t[..p.len()].copy_from_slice(p);
                    let n = p.len();
                    self.out.truncate(mark);
                    self.write(b"cast ")?;
                    self.write(&t[..n])?;
                }
                self.out.insert(mark, b"(")?;
                let no_struct = self.no_struct;
                let in_condition = self.in_condition;
                self.no_struct = false;
                self.in_condition = false;
                if self.starts_expression() {
                    self.write(b" ")?;
                    self.arguments()?;
                }
                self.expect(b")")?;
                self.no_struct = no_struct;
                self.in_condition = in_condition;
                self.write(b")")?;
            } else if self.at(b"[") {
                self.take()?;
                self.out.insert(mark, b"(index ")?;
                self.write(b" ")?;
                let no_struct = self.no_struct;
                let in_condition = self.in_condition;
                self.no_struct = false;
                self.in_condition = false;
                self.expression()?;
                self.expect(b"]")?;
                self.no_struct = no_struct;
                self.in_condition = in_condition;
                self.write(b")")?;
            } else {
                return Ok(());
            }
        }
    }

    /// `member = identifier , [ "(" , [ arguments ] , ")" ] | integer ;`
    pub fn member(&mut self, mark: u64) -> Result<(), Problem> {
        if self.at(b"await") {
            self.take()?;
            self.out.insert(mark, b"(await ")?;
            return self.write(b")");
        }
        if self.kind() == Kind::Number {
            let index = self.lexer.token.value;
            self.take()?;
            self.out.insert(mark, b"(field ")?;
            self.write(b" ")?;
            self.write_number(index)?;
            return self.write(b")");
        }
        self.name()?;
        if self.at(b"::") {
            self.take()?;
            let tmark = self.out.mark();
            let saved = self.saved;
            let sl = self.saved_length;
            let inst = self.generics.instance;
            self.generic_arguments()?;
            self.generics.instance = inst;
            self.saved = saved;
            self.saved_length = sl;
            self.out.truncate(tmark);
        }
        if self.at(b"(") {
            self.outside_method();
            self.take()?;
            let n = self.saved_length as u64;
            self.out.insert(mark, b"(.")?;
            self.out
                .insert(mark + 2, &self.saved[..self.saved_length])?;
            self.out.insert(mark + 2 + n, b" ")?;
            let no_struct = self.no_struct;
            let in_condition = self.in_condition;
            self.no_struct = false;
            self.in_condition = false;
            if self.starts_expression() {
                self.write(b" ")?;
                self.arguments()?;
            }
            self.expect(b")")?;
            self.no_struct = no_struct;
            self.in_condition = in_condition;
            return self.write(b")");
        }
        self.out.insert(mark, b"(field ")?;
        self.write(b" ")?;
        self.write_saved()?;
        self.write(b")")
    }

    /// `arguments = expression , [ "," , [ arguments ] ] ;`
    pub fn arguments(&mut self) -> Result<(u32, bool), Problem> {
        self.expression()?;
        if self.at(b",") {
            self.take()?;
            if self.starts_expression() {
                self.write(b" ")?;
                self.link()?;
                let (count, trailing) = self.arguments()?;
                self.unlink();
                return Ok((count + 1, trailing));
            }
            return Ok((1, true));
        }
        Ok((1, false))
    }

    /// `primary = literal | path_expression | "(" , [ arguments ] , ")" | "[" , [ elements ] , "]" | block_expression | "return" , [ expression ] | "break" , [ expression ] | "continue" ;`
    pub fn primary(&mut self) -> Result<(), Problem> {
        let mut meta = [0u8; NOTE_LENGTH];
        let mut n = 0;
        let at = self.lexer.note_at;
        if self.lexer.note_length > 0
            && self.at(b"(")
            && let Some((from, head)) = read_note(&self.lexer.note[..self.lexer.note_length])
        {
            n = origin_meta_at(from, head, at.offset, self.lexer.note_end, &mut meta);
        }
        if n > 0 {
            self.lexer.note_length = 0;
        } else {
            self.lexer.stray();
        }
        let mark = self.out.mark();
        self.primary_form()?;
        let form = self.out.since(mark);
        if n > 0 && !form.is_empty() && form[0] == b'(' {
            self.out.insert(mark, &meta[..n])?;
        } else if n > 0 {
            self.lexer.stray_at(at);
        }
        Ok(())
    }

    /// `elements = expression , [ ";" , expression | "," , [ arguments ] ] ;`
    pub fn elements(&mut self, mark: u64) -> Result<(), Problem> {
        self.expression()?;
        let mut count = 1;
        if self.at(b";") {
            self.take()?;
            let end = self.out.mark();
            self.expression()?;
            self.write(b" ")?;
            self.out.rotate(mark, end);
            self.out.insert(mark, b"(repeat ")?;
            return self.write(b")");
        }
        if self.at(b",") {
            self.take()?;
            if self.starts_expression() {
                self.write(b" ")?;
                let (more, _) = self.arguments()?;
                count += more;
            }
        }
        let end = self.out.mark();
        self.write(b"(make (array _ ")?;
        self.write_number(count as u128)?;
        self.write(b") ")?;
        self.out.rotate(mark, end);
        self.write(b")")
    }

    /// `literal = integer | string | byte_string | character | byte | "true" | "false" ;`
    pub fn literal(&mut self) -> Result<(), Problem> {
        if self.starts_literal() {
            return self.write_literal();
        }
        Err(self.expected(&[b"a literal"]))
    }

    /// `path_expression = "asm" , "!" , asm_arguments | path , [ "!" , "(" , [ arguments ] , ")" | "{" , [ field_values ] , "}" ] ;`
    pub fn path_expression(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.path()?;
        if self.at(b"!") {
            self.macro_call_expression(mark)
        } else if self.at(b"{") && !self.no_struct {
            self.take()?;
            self.out.insert(mark, b"(make ")?;
            self.write(b" {")?;
            if self.kind() == Kind::Identifier || self.at(b"..") {
                self.field_values()?;
            }
            self.expect(b"}")?;
            self.write(b"})")
        } else {
            Ok(())
        }
    }

    /// `asm_arguments = "(" , asm_argument , { "," , asm_argument } , [ "," ] , ")" ;`
    pub fn asm_arguments(&mut self) -> Result<(), Problem> {
        self.expect(b"(")?;
        self.asm_argument()?;
        while self.at(b",") {
            self.take()?;
            if self.at(b")") {
                break;
            }
            self.asm_argument()?;
        }
        self.expect(b")")?;
        self.write(b")")
    }

    /// `asm_argument = string | [ identifier , "=" ] , ( identifier | "in" | "const" ) , asm_operand ;`
    pub fn asm_argument(&mut self) -> Result<(), Problem> {
        self.write(b" ")?;
        if self.kind() == Kind::Text {
            return self.write_literal();
        }
        let mark = self.out.mark();
        self.write(b"(")?;
        let mut named = false;
        let mut k = 0;
        while k < 2 {
            if self.at(b"in") || self.at(b"const") {
                let word: &[u8] = if self.at(b"in") { b"in" } else { b"const" };
                self.write(word)?;
                self.take()?;
            } else {
                self.name()?;
                self.write_saved()?;
            }
            if k == 0 && self.at(b"=") {
                self.take()?;
                self.out.insert(mark + 1, b"= ")?;
                self.write(b" (")?;
                named = true;
                k += 1;
            } else {
                k = 2;
            }
        }
        self.asm_operand()?;
        self.write(if named { b"))" } else { b")" })
    }

    /// `asm_operand = "(" , [ ( identifier | string ) , { "," , ( identifier | string ) } ] , ")" , [ "_" | expression ] , [ "=>" , ( "_" | expression ) ] | expression ;`
    pub fn asm_operand(&mut self) -> Result<(), Problem> {
        self.write(b" ")?;
        if !self.at(b"(") {
            return self.expression();
        }
        self.take()?;
        self.write(b"(")?;
        let mut first = true;
        while !self.at(b")") {
            if !first {
                self.expect(b",")?;
                if self.at(b")") {
                    break;
                }
                self.write(b" ")?;
            }
            first = false;
            if self.kind() == Kind::Text {
                self.write_literal()?;
            } else {
                self.name()?;
                self.write_saved()?;
            }
        }
        self.take()?;
        self.write(b")")?;
        let mut k = 0;
        while k < 2 {
            if self.at(b"_") {
                self.take()?;
                self.write(b" _")?;
            } else if self.starts_expression() {
                self.write(b" ")?;
                self.expression()?;
            } else if k == 1 {
                return Err(self.expected(&[b"`_` or an expression after `=>`"]));
            }
            if k == 0 && self.at(b"=>") {
                self.take()?;
                k = 1;
            } else {
                k = 2;
            }
        }
        Ok(())
    }

    /// `field_values = field_value , [ "," , [ field_values ] ] ;`
    pub fn field_values(&mut self) -> Result<(), Problem> {
        if self.at(b"..") {
            self.take()?;
            self.write(b":.. ")?;
            return self.expression();
        }
        self.field_value()?;
        if self.at(b",") {
            self.take()?;
            if self.kind() == Kind::Identifier || self.at(b"..") {
                self.write(b", ")?;
                self.link()?;
                self.field_values()?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `field_value = identifier , [ ":" , expression ] ;`
    pub fn field_value(&mut self) -> Result<(), Problem> {
        self.name()?;
        self.write(b":")?;
        self.write_saved()?;
        self.write(b" ")?;
        if self.at(b":") {
            self.take()?;
            self.expression()
        } else {
            self.write_saved()
        }
    }

    /// `block_expression = block | if_expression | while_expression | loop_expression | match_expression | unsafe_block ;`
    pub fn block_expression(&mut self) -> Result<(), Problem> {
        self.open += 1;
        if self.at(b"{") {
            self.block(true)?;
        } else if self.at(b"if") {
            self.if_expression()?;
        } else if self.at(b"while") {
            self.while_expression()?;
        } else if self.at(b"for") {
            self.for_expression()?;
        } else if self.at(b"loop") {
            self.loop_expression()?;
        } else if self.at(b"match") {
            self.match_expression()?;
        } else if self.at(b"unsafe") {
            self.unsafe_block()?;
        } else if self.at(b"async") {
            self.async_expression()?;
        } else if self.at(b"gen") {
            self.gen_expression()?;
        } else {
            return Err(self.expected(&[b"a block"]));
        }
        self.open -= 1;
        Ok(())
    }

    /// `if_expression = "if" , condition , block , [ "else" , ( block | if_expression ) ] ;`
    pub fn if_expression(&mut self) -> Result<(), Problem> {
        self.expect(b"if")?;
        self.write(b"(if ")?;
        self.condition()?;
        self.write(b" ")?;
        self.block(true)?;
        if self.at(b"else") {
            self.take()?;
            self.write(b" ")?;
            if self.at(b"if") {
                self.enter()?;
                self.if_expression()?;
                self.leave();
            } else {
                self.block(true)?;
            }
        }
        self.write(b")")
    }

    /// `condition = expression ;`
    pub fn condition(&mut self) -> Result<(), Problem> {
        let no_struct = self.no_struct;
        let in_condition = self.in_condition;
        let chained_let = self.chained_let;
        self.no_struct = true;
        self.in_condition = true;
        self.chained_let = false;
        self.expression()?;
        self.no_struct = no_struct;
        self.in_condition = in_condition;
        self.chained_let = chained_let;
        Ok(())
    }

    /// `conjunct = comparison | "let" , pattern , "=" , comparison ;`
    pub fn conjunct(&mut self) -> Result<(), Problem> {
        if self.at(b"let") {
            if !self.in_condition {
                return Err(
                    self.fail(&[b"`let` is an expression only in an `if` or `while` condition"])
                );
            }
            self.take()?;
            self.chained_let = true;
            self.write(b"(let? ")?;
            self.pattern()?;
            self.write(b" ")?;
            self.expect(b"=")?;
            self.comparison()?;
            self.write(b")")
        } else {
            self.comparison()
        }
    }

    /// `while_expression = "while" , condition , block ;`
    pub fn while_expression(&mut self) -> Result<(), Problem> {
        self.expect(b"while")?;
        self.write(b"(while ")?;
        self.condition()?;
        self.block(false)?;
        self.write(b")")
    }

    /// `loop_expression = "loop" , block ;`
    pub fn loop_expression(&mut self) -> Result<(), Problem> {
        self.expect(b"loop")?;
        self.write(b"(loop")?;
        self.block(false)?;
        self.write(b")")
    }

    /// `match_expression = "match" , expression , "{" , [ match_arms ] , "}" ;`
    pub fn match_expression(&mut self) -> Result<(), Problem> {
        self.expect(b"match")?;
        self.write(b"(match ")?;
        let no_struct = self.no_struct;
        let in_condition = self.in_condition;
        self.no_struct = true;
        self.expression()?;
        self.expect(b"{")?;
        self.no_struct = false;
        self.in_condition = false;
        self.indent += 1;
        if self.starts_pattern() {
            self.match_arms()?;
        }
        self.indent -= 1;
        self.expect(b"}")?;
        self.no_struct = no_struct;
        self.in_condition = in_condition;
        self.write(b")")
    }

    /// `match_arms = pattern , [ "if" , expression ] , "=>" , ( block_expression , [ "," ] , [ match_arms ] | expression , [ "," , [ match_arms ] ] ) ;`
    pub fn match_arms(&mut self) -> Result<(), Problem> {
        self.out.line(self.indent)?;
        self.write(b"[")?;
        self.pattern()?;
        if self.at(b"if") {
            self.take()?;
            self.write(b" :if ")?;
            self.expression()?;
        }
        self.expect(b"=>")?;
        self.write(b" ")?;
        if self.starts_block_expression() {
            self.block_expression()?;
            self.write(b"]")?;
            if self.at(b",") {
                self.take()?;
            }
            if self.starts_pattern() {
                self.link()?;
                self.match_arms()?;
                self.unlink();
            }
        } else {
            self.expression()?;
            self.write(b"]")?;
            if self.at(b",") {
                self.take()?;
                if self.starts_pattern() {
                    self.link()?;
                    self.match_arms()?;
                    self.unlink();
                }
            }
        }
        Ok(())
    }

    /// `unsafe_block = "unsafe" , block ;`
    pub fn unsafe_block(&mut self) -> Result<(), Problem> {
        self.expect(b"unsafe")?;
        self.write(b"(unsafe {:safety \"an unsafe block in the Rust source\"}")?;
        self.block(false)?;
        self.write(b")")
    }
}

const PRIMITIVES: [&[u8]; 14] = [
    b"i8", b"i16", b"i32", b"i64", b"i128", b"isize", b"u8", b"u16", b"u32", b"u64", b"u128",
    b"usize", b"f32", b"f64",
];
