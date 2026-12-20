//! Equations typed by the user for a load that changes with position ("load by
//! equation", file format 7), for example `0.1 + 0.02*z`.
//!
//! An equation is stored as its source text ([`crate::model::Magnitude::Equation`]) and
//! parsed when it is checked or used. Parsing never panics: every mistake gives an
//! [`ExprError`] with a plain-English message and the character position.
//!
//! # What can be typed
//! - numbers: `2`, `0.5`, `.5`, `1e-3`, `2.5E4`;
//! - position words: `x`, `y`, `z` (mm, along the global axes or those of a local
//!   coordinate system) and `r` (mm, the distance from that system's Z axis);
//! - `pi`;
//! - `+ - * / ^` and brackets; `-` and `+` in front of a value;
//! - functions `sin cos tan` (radians), `sqrt abs exp ln` (one value each) and `min max`
//!   (two or more values, separated by commas).
//!
//! Names are not case sensitive (`X` is `x`, `PI` is `pi`).
//!
//! # Order of operations
//! The usual school order: brackets, then `^`, then `*` and `/` (left to right), then
//! `+` and `-` (left to right). `^` groups from the right (`2^3^2` = `2^9` = 512) and
//! binds tighter than a leading minus (`-2^2` = -4), as in most spreadsheet-free maths
//! notation and in Python's `**`. A minus after `^` is allowed (`2^-1` = 0.5).
//!
//! Values are not checked while parsing: `sqrt(-1)` or `1/0` parse, and give a value
//! that is not a finite number when evaluated; [`Expr::eval_checked`] turns that into a
//! plain message.

use std::fmt;

/// The longest equation accepted (characters). Keeps parsing and evaluating cheap and
/// the expression tree shallow.
pub const MAX_LENGTH: usize = 500;

/// How deeply brackets, functions, signs and powers may nest.
const MAX_DEPTH: usize = 64;

/// A mistake in an equation, in plain English, with where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprError {
    /// What is wrong and how to fix it, e.g. "Unknown name 'q'. Use x, y, z or r.".
    pub message: String,
    /// Where it is: the number of characters before the mistake (0 = the first
    /// character). Equal to the text's character count for "ends too early".
    pub position: usize,
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ExprError {}

/// A position variable of an equation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Var {
    /// x (mm).
    X,
    /// y (mm).
    Y,
    /// z (mm).
    Z,
    /// r (mm): the distance from the Z axis.
    R,
}

/// A one-value function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func1 {
    /// Sine (radians).
    Sin,
    /// Cosine (radians).
    Cos,
    /// Tangent (radians).
    Tan,
    /// Square root.
    Sqrt,
    /// Absolute value.
    Abs,
    /// e to the power of the value.
    Exp,
    /// Natural logarithm.
    Ln,
}

impl Func1 {
    fn apply(self, v: f64) -> f64 {
        match self {
            Self::Sin => v.sin(),
            Self::Cos => v.cos(),
            Self::Tan => v.tan(),
            Self::Sqrt => v.sqrt(),
            Self::Abs => v.abs(),
            Self::Exp => v.exp(),
            Self::Ln => v.ln(),
        }
    }
}

/// A binary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// `+`.
    Add,
    /// `-`.
    Sub,
    /// `*`.
    Mul,
    /// `/`.
    Div,
    /// `^`.
    Pow,
}

/// A parsed equation.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A number.
    Num(f64),
    /// A position variable.
    Var(Var),
    /// `-a`.
    Neg(Box<Expr>),
    /// `a op b`.
    Bin(BinOp, Box<Expr>, Box<Expr>),
    /// `f(a)`.
    Call1(Func1, Box<Expr>),
    /// `min(a, b, ...)`.
    Min(Vec<Expr>),
    /// `max(a, b, ...)`.
    Max(Vec<Expr>),
}

/// The position an equation is evaluated at (mm), in the axes the equation uses.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vars {
    /// x (mm).
    pub x: f64,
    /// y (mm).
    pub y: f64,
    /// z (mm).
    pub z: f64,
    /// r (mm): distance from the Z axis, normally `sqrt(x² + y²)`.
    pub r: f64,
}

impl Vars {
    /// The variables of a point given in the equation's axes: r = sqrt(x² + y²).
    pub fn at(x: f64, y: f64, z: f64) -> Self {
        Self {
            x,
            y,
            z,
            r: x.hypot(y),
        }
    }
}

impl Expr {
    /// Parses an equation. See the module documentation for what can be typed.
    pub fn parse(text: &str) -> Result<Expr, ExprError> {
        let chars: Vec<char> = text.chars().collect();
        if chars.len() > MAX_LENGTH {
            return Err(ExprError {
                message: format!(
                    "The equation is too long ({} characters). Keep it under {MAX_LENGTH}.",
                    chars.len()
                ),
                position: MAX_LENGTH,
            });
        }
        let tokens = lex(&chars)?;
        if tokens.is_empty() {
            return Err(ExprError {
                message: "Type an equation, for example 0.1 + 0.02*z.".into(),
                position: 0,
            });
        }
        let mut p = Parser {
            tokens: &tokens,
            pos: 0,
            depth: 0,
            end: chars.len(),
        };
        let e = p.expr()?;
        if let Some(t) = p.peek() {
            return Err(match t.tok {
                Tok::RParen => err(t.at, "There is a ')' with no '(' before it."),
                Tok::Comma => err(
                    t.at,
                    "A comma is only used between the values of min or max.",
                ),
                _ => err(
                    t.at,
                    &format!(
                        "Something is missing before {}: an operator such as + or *.",
                        t.tok.describe()
                    ),
                ),
            });
        }
        Ok(e)
    }

    /// The value at `v`. Never panics; may be NaN or infinite (for example `sqrt(-1)`
    /// or `1/0`).
    pub fn eval(&self, v: &Vars) -> f64 {
        match self {
            Self::Num(n) => *n,
            Self::Var(Var::X) => v.x,
            Self::Var(Var::Y) => v.y,
            Self::Var(Var::Z) => v.z,
            Self::Var(Var::R) => v.r,
            Self::Neg(a) => -a.eval(v),
            Self::Bin(op, a, b) => {
                let (a, b) = (a.eval(v), b.eval(v));
                match op {
                    BinOp::Add => a + b,
                    BinOp::Sub => a - b,
                    BinOp::Mul => a * b,
                    BinOp::Div => a / b,
                    BinOp::Pow => a.powf(b),
                }
            }
            Self::Call1(f, a) => f.apply(a.eval(v)),
            Self::Min(args) => args.iter().map(|a| a.eval(v)).fold(f64::INFINITY, f64::min),
            Self::Max(args) => args
                .iter()
                .map(|a| a.eval(v))
                .fold(f64::NEG_INFINITY, f64::max),
        }
    }

    /// The value at `v`, or a plain message when it is not a finite number.
    pub fn eval_checked(&self, v: &Vars) -> Result<f64, String> {
        let value = self.eval(v);
        if value.is_finite() {
            Ok(value)
        } else {
            Err(format!(
                "The equation gives no number at x = {}, y = {}, z = {} mm (for example a \
                 square root of a negative number, or a division by zero).",
                short(v.x),
                short(v.y),
                short(v.z)
            ))
        }
    }

    /// True when the equation uses no position word (it is the same everywhere).
    pub fn is_constant(&self) -> bool {
        match self {
            Self::Num(_) => true,
            Self::Var(_) => false,
            Self::Neg(a) | Self::Call1(_, a) => a.is_constant(),
            Self::Bin(_, a, b) => a.is_constant() && b.is_constant(),
            Self::Min(args) | Self::Max(args) => args.iter().all(Expr::is_constant),
        }
    }

    /// True when the equation uses `var`.
    pub fn uses(&self, var: Var) -> bool {
        match self {
            Self::Num(_) => false,
            Self::Var(v) => *v == var,
            Self::Neg(a) | Self::Call1(_, a) => a.uses(var),
            Self::Bin(_, a, b) => a.uses(var) || b.uses(var),
            Self::Min(args) | Self::Max(args) => args.iter().any(|a| a.uses(var)),
        }
    }
}

/// A number with at most 6 significant digits, for messages.
fn short(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" {
        "0".into()
    } else {
        s.into()
    }
}

fn err(position: usize, message: &str) -> ExprError {
    ExprError {
        message: message.into(),
        position,
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Op(char),
    LParen,
    RParen,
    Comma,
}

impl Tok {
    fn describe(&self) -> String {
        match self {
            Self::Num(n) => format!("the number {}", short(*n)),
            Self::Name(n) => format!("'{n}'"),
            Self::Op(c) => format!("'{c}'"),
            Self::LParen => "'('".into(),
            Self::RParen => "')'".into(),
            Self::Comma => "','".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Token {
    tok: Tok,
    /// Character position of the token's first character.
    at: usize,
}

fn lex(chars: &[char]) -> Result<Vec<Token>, ExprError> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let at = i;
        if c.is_ascii_digit() || c == '.' {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|c| c.is_ascii_digit() || *c == '.')
            {
                i += 1;
            }
            // An exponent: e or E, an optional sign, then digits.
            if chars.get(i).is_some_and(|c| *c == 'e' || *c == 'E') {
                let mut j = i + 1;
                if chars.get(j).is_some_and(|c| *c == '+' || *c == '-') {
                    j += 1;
                }
                if chars.get(j).is_some_and(char::is_ascii_digit) {
                    while chars.get(j).is_some_and(char::is_ascii_digit) {
                        j += 1;
                    }
                    i = j;
                }
            }
            let text: String = chars.get(start..i).unwrap_or_default().iter().collect();
            let value = text.parse::<f64>().ok().filter(|v| v.is_finite());
            match value {
                Some(v) => out.push(Token {
                    tok: Tok::Num(v),
                    at,
                }),
                None => {
                    return Err(err(
                        at,
                        &format!("'{text}' is not a number. Write numbers like 2, 0.5 or 1e-3."),
                    ));
                }
            }
            continue;
        }
        if c.is_alphabetic() {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_')
            {
                i += 1;
            }
            let name: String = chars.get(start..i).unwrap_or_default().iter().collect();
            out.push(Token {
                tok: Tok::Name(name),
                at,
            });
            continue;
        }
        let tok = match c {
            '+' | '-' | '*' | '/' | '^' => Tok::Op(c),
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            ',' => Tok::Comma,
            _ => {
                return Err(err(
                    at,
                    &format!(
                        "'{c}' cannot be used in an equation. Use numbers, x, y, z, r, + - * / ^ and brackets."
                    ),
                ));
            }
        };
        out.push(Token { tok, at });
        i += 1;
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    depth: usize,
    /// Character count of the text (the position of "the end").
    end: usize,
}

const FUNCTIONS: &str = "sin, cos, tan, sqrt, abs, exp, ln, min or max";

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn peek_op(&self, ops: &[char]) -> Option<char> {
        match self.peek() {
            Some(Token {
                tok: Tok::Op(c), ..
            }) if ops.contains(c) => Some(*c),
            _ => None,
        }
    }

    fn enter(&mut self, at: usize) -> Result<(), ExprError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(err(
                at,
                "The equation has too many brackets, signs or powers inside each other.",
            ));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// The position just after the previous token, for "ends too early" messages.
    fn end_error(&self, after: &str) -> ExprError {
        err(
            self.end,
            &format!("The equation ends too early: add a value after {after}."),
        )
    }

    // expr := term (('+'|'-') term)*
    fn expr(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.term()?;
        while let Some(op) = self.peek_op(&['+', '-']) {
            self.pos += 1;
            let right = self.operand(op)?;
            let op = if op == '+' { BinOp::Add } else { BinOp::Sub };
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    /// The term after a `+` or `-`.
    fn operand(&mut self, op: char) -> Result<Expr, ExprError> {
        if self.peek().is_none() {
            return Err(self.end_error(&format!("'{op}'")));
        }
        self.term()
    }

    // term := unary (('*'|'/') unary)*
    fn term(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.unary()?;
        while let Some(op) = self.peek_op(&['*', '/']) {
            self.pos += 1;
            if self.peek().is_none() {
                return Err(self.end_error(&format!("'{op}'")));
            }
            let right = self.unary()?;
            let op = if op == '*' { BinOp::Mul } else { BinOp::Div };
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    // unary := ('-'|'+') unary | power
    fn unary(&mut self) -> Result<Expr, ExprError> {
        if let Some(op) = self.peek_op(&['-', '+']) {
            let at = self.peek().map_or(self.end, |t| t.at);
            self.pos += 1;
            if self.peek().is_none() {
                return Err(self.end_error(&format!("'{op}'")));
            }
            self.enter(at)?;
            let inner = self.unary();
            self.leave();
            let inner = inner?;
            return Ok(if op == '-' {
                Expr::Neg(Box::new(inner))
            } else {
                inner
            });
        }
        self.power()
    }

    // power := atom ('^' unary)?
    fn power(&mut self) -> Result<Expr, ExprError> {
        let base = self.atom()?;
        if self.peek_op(&['^']).is_some() {
            let at = self.peek().map_or(self.end, |t| t.at);
            self.pos += 1;
            if self.peek().is_none() {
                return Err(self.end_error("'^'"));
            }
            self.enter(at)?;
            let exp = self.unary();
            self.leave();
            return Ok(Expr::Bin(BinOp::Pow, Box::new(base), Box::new(exp?)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Expr, ExprError> {
        let Some(t) = self.next() else {
            return Err(err(self.end, "The equation ends too early: add a value."));
        };
        match t.tok {
            Tok::Num(n) => Ok(Expr::Num(n)),
            Tok::LParen => {
                self.enter(t.at)?;
                let inner = self.bracketed(t.at);
                self.leave();
                inner
            }
            Tok::Name(name) => self.name(&name, t.at),
            Tok::RParen => Err(err(
                t.at,
                "A value is missing before ')'. Brackets cannot be empty.",
            )),
            Tok::Comma => Err(err(t.at, "A value is missing before ','.")),
            Tok::Op(c) => Err(err(t.at, &format!("A value is missing before '{c}'."))),
        }
    }

    /// The rest of `( expr )` after the `(` at `open`.
    fn bracketed(&mut self, open: usize) -> Result<Expr, ExprError> {
        if self.peek().is_none() {
            return Err(err(open, "A bracket is not closed: add ')'."));
        }
        let e = self.expr()?;
        match self.next() {
            Some(Token {
                tok: Tok::RParen, ..
            }) => Ok(e),
            None => Err(err(open, "A bracket is not closed: add ')'.")),
            Some(t) => Err(match t.tok {
                Tok::Comma => err(
                    t.at,
                    "A comma is only used between the values of min or max.",
                ),
                _ => err(
                    t.at,
                    &format!(
                        "Something is missing before {}: an operator such as + or *.",
                        t.tok.describe()
                    ),
                ),
            }),
        }
    }

    fn name(&mut self, name: &str, at: usize) -> Result<Expr, ExprError> {
        let lower = name.to_lowercase();
        let has_bracket = matches!(
            self.peek(),
            Some(Token {
                tok: Tok::LParen,
                ..
            })
        );
        let var = match lower.as_str() {
            "x" => Some(Expr::Var(Var::X)),
            "y" => Some(Expr::Var(Var::Y)),
            "z" => Some(Expr::Var(Var::Z)),
            "r" => Some(Expr::Var(Var::R)),
            "pi" => Some(Expr::Num(std::f64::consts::PI)),
            _ => None,
        };
        if let Some(v) = var {
            if has_bracket {
                return Err(err(
                    at,
                    &format!("'{name}' is a value, not a function: put * between it and '('."),
                ));
            }
            return Ok(v);
        }
        let f1 = match lower.as_str() {
            "sin" => Some(Func1::Sin),
            "cos" => Some(Func1::Cos),
            "tan" => Some(Func1::Tan),
            "sqrt" => Some(Func1::Sqrt),
            "abs" => Some(Func1::Abs),
            "exp" => Some(Func1::Exp),
            "ln" => Some(Func1::Ln),
            _ => None,
        };
        let is_minmax = lower == "min" || lower == "max";
        if f1.is_none() && !is_minmax {
            return Err(err(
                at,
                &if has_bracket {
                    format!("Unknown function '{name}'. Use {FUNCTIONS}.")
                } else {
                    format!("Unknown name '{name}'. Use x, y, z or r.")
                },
            ));
        }
        if !has_bracket {
            return Err(err(
                at,
                &format!("{lower} needs its value in brackets, like {lower}(x)."),
            ));
        }
        self.pos += 1; // the '('
        self.enter(at)?;
        let args = self.arguments(at);
        self.leave();
        let args = args?;
        match (f1, args.len()) {
            (Some(f), 1) => {
                let mut args = args;
                let a = args.pop().map_or(Expr::Num(f64::NAN), |a| a);
                Ok(Expr::Call1(f, Box::new(a)))
            }
            (Some(_), _) => Err(err(
                at,
                &format!("{lower} takes one value, like {lower}(x)."),
            )),
            (None, n) if n < 2 => Err(err(
                at,
                &format!("{lower} needs two or more values, like {lower}(x, 5)."),
            )),
            (None, _) if lower == "min" => Ok(Expr::Min(args)),
            (None, _) => Ok(Expr::Max(args)),
        }
    }

    /// The values of a function call after its `(`, up to and including `)`.
    fn arguments(&mut self, at: usize) -> Result<Vec<Expr>, ExprError> {
        let mut args = Vec::new();
        loop {
            if self.peek().is_none() {
                return Err(err(at, "A bracket is not closed: add ')'."));
            }
            args.push(self.expr()?);
            match self.next() {
                Some(Token {
                    tok: Tok::Comma, ..
                }) => continue,
                Some(Token {
                    tok: Tok::RParen, ..
                }) => return Ok(args),
                None => return Err(err(at, "A bracket is not closed: add ')'.")),
                Some(t) => {
                    return Err(err(
                        t.at,
                        &format!(
                            "Something is missing before {}: an operator such as + or *.",
                            t.tok.describe()
                        ),
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn val(text: &str) -> f64 {
        Expr::parse(text).unwrap().eval(&Vars::at(1.0, 2.0, 3.0))
    }

    fn error(text: &str) -> ExprError {
        Expr::parse(text).unwrap_err()
    }

    #[test]
    fn numbers_and_precedence() {
        assert_eq!(val("2"), 2.0);
        assert_eq!(val(".5"), 0.5);
        assert_eq!(val("5."), 5.0);
        assert_eq!(val("1e-3"), 1e-3);
        assert_eq!(val("2.5E4"), 2.5e4);
        assert_eq!(val("1+2*3"), 7.0);
        assert_eq!(val("(1+2)*3"), 9.0);
        assert_eq!(val("10-4-3"), 3.0);
        assert_eq!(val("12/3/2"), 2.0);
        assert_eq!(val("2^3^2"), 512.0);
        assert_eq!(val("-2^2"), -4.0);
        assert_eq!(val("(-2)^2"), 4.0);
        assert_eq!(val("2^-1"), 0.5);
        assert_eq!(val("--3"), 3.0);
        assert_eq!(val("+3"), 3.0);
        assert_eq!(val("2*-3"), -6.0);
        assert_eq!(val("1 - -1"), 2.0);
    }

    #[test]
    fn variables_functions_and_pi() {
        assert_eq!(val("x"), 1.0);
        assert_eq!(val("y + z"), 5.0);
        assert_eq!(val("X*Y*Z"), 6.0);
        assert!((val("r") - 5f64.sqrt()).abs() < 1e-15);
        assert!((val("0.1 + 0.02*z") - 0.16).abs() < 1e-15);
        assert_eq!(val("pi"), std::f64::consts::PI);
        assert!(val("sin(pi)").abs() < 1e-15);
        assert_eq!(val("cos(0)"), 1.0);
        assert!((val("tan(pi/4)") - 1.0).abs() < 1e-15);
        assert_eq!(val("sqrt(16)"), 4.0);
        assert_eq!(val("abs(-3)"), 3.0);
        assert_eq!(val("exp(0)"), 1.0);
        assert_eq!(val("ln(exp(2))"), 2.0);
        assert_eq!(val("min(3, x, 2)"), 1.0);
        assert_eq!(val("max(3, z*2, 2)"), 6.0);
        assert_eq!(val("Sqrt(4)"), 2.0);
        assert!(Expr::parse("1 + 2*pi").unwrap().is_constant());
        assert!(!Expr::parse("1 + r").unwrap().is_constant());
        assert!(Expr::parse("max(1, r)").unwrap().uses(Var::R));
        assert!(!Expr::parse("max(1, r)").unwrap().uses(Var::Z));
    }

    #[test]
    fn plain_messages_with_positions() {
        let e = error("0.1 + q");
        assert_eq!(e.message, "Unknown name 'q'. Use x, y, z or r.");
        assert_eq!(e.position, 6);
        let e = error("foo(2)");
        assert_eq!(
            e.message,
            "Unknown function 'foo'. Use sin, cos, tan, sqrt, abs, exp, ln, min or max."
        );
        assert_eq!(
            error("").message,
            "Type an equation, for example 0.1 + 0.02*z."
        );
        assert_eq!(error("   ").position, 0);
        let e = error("1 +");
        assert_eq!(
            e.message,
            "The equation ends too early: add a value after '+'."
        );
        assert_eq!(e.position, 3);
        let e = error("(1 + 2");
        assert_eq!(e.message, "A bracket is not closed: add ')'.");
        assert_eq!(e.position, 0);
        let e = error("1 + 2)");
        assert_eq!(e.message, "There is a ')' with no '(' before it.");
        assert_eq!(e.position, 5);
        let e = error("2x");
        assert_eq!(
            e.message,
            "Something is missing before 'x': an operator such as + or *."
        );
        assert_eq!(e.position, 1);
        assert_eq!(
            error("sin x").message,
            "sin needs its value in brackets, like sin(x)."
        );
        assert_eq!(
            error("sin(1, 2)").message,
            "sin takes one value, like sin(x)."
        );
        assert_eq!(
            error("max(1)").message,
            "max needs two or more values, like max(x, 5)."
        );
        assert_eq!(
            error("x(2)").message,
            "'x' is a value, not a function: put * between it and '('."
        );
        let e = error("2 # 3");
        assert_eq!(e.position, 2);
        assert!(e.message.starts_with("'#' cannot be used"));
        assert_eq!(
            error("1..2").message,
            "'1..2' is not a number. Write numbers like 2, 0.5 or 1e-3."
        );
        assert_eq!(
            error("()").message,
            "A value is missing before ')'. Brackets cannot be empty."
        );
        assert_eq!(error("*2").message, "A value is missing before '*'.");
        assert_eq!(
            error("1,2").message,
            "A comma is only used between the values of min or max."
        );
        // Positions count characters, not bytes.
        assert_eq!(error("µ + q").position, 0);
        assert_eq!(error("1 + µ").position, 4);
        // Too long and too deep are refused, never overflow the stack.
        assert!(error(&"1+".repeat(300)).message.contains("too long"));
        let deep = format!("{}1{}", "(".repeat(100), ")".repeat(100));
        assert!(error(&deep).message.contains("too many brackets"));
        assert!(error(&"-".repeat(200)).message.len() > 5);
        assert!(
            error(&format!("2{}", "^2".repeat(100)))
                .message
                .contains("too many")
        );
    }

    #[test]
    fn values_that_are_not_numbers_are_reported_at_evaluation() {
        let e = Expr::parse("sqrt(x - 5)").unwrap();
        assert!(e.eval(&Vars::at(1.0, 0.0, 0.0)).is_nan());
        let msg = e.eval_checked(&Vars::at(1.0, 0.5, -2.0)).unwrap_err();
        assert!(msg.contains("x = 1, y = 0.5, z = -2 mm"), "{msg}");
        assert_eq!(e.eval_checked(&Vars::at(9.0, 0.0, 0.0)), Ok(2.0));
        assert!(
            Expr::parse("1/x")
                .unwrap()
                .eval_checked(&Vars::default())
                .is_err()
        );
    }

    /// 10 000 random strings from the characters an equation uses (and a few others)
    /// never make the parser or the evaluator panic, and every error points inside the
    /// text (or just after it).
    #[test]
    fn random_strings_never_panic() {
        let alphabet: Vec<char> = "0123456789.eE+-*/^()(),, xyzrpisncoqtablmxdµ#\t"
            .chars()
            .collect();
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            // xorshift64* (Vigna, "An experimental exploration of Marsaglia's xorshift
            // generators, scrambled", 2016); quality does not matter here.
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };
        let mut parsed = 0;
        for _ in 0..10_000 {
            let len = (next() % 40) as usize;
            let s: String = (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            match Expr::parse(&s) {
                Ok(e) => {
                    parsed += 1;
                    let _ = e.eval(&Vars::at(1.5, -2.0, 0.25));
                    let _ = e.eval_checked(&Vars::default());
                }
                Err(e) => {
                    assert!(e.position <= s.chars().count(), "{s:?}: {e:?}");
                    assert!(!e.message.is_empty());
                }
            }
        }
        // Some random strings are valid equations, so both paths were exercised.
        assert!(parsed > 0);
    }
}
