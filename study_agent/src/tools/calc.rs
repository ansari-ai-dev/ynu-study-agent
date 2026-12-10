//! Calculator tool with its OWN small parser (recursive descent) - no expression-evaluator crate.
//!
//! Grammar (lowest to highest precedence):
//!   expr    = term (('+' | '-') term)*
//!   term    = unary (('*' | '/') unary)*
//!   unary   = ('-' | '+') unary | power
//!   power   = postfix ('^' unary)?          -- right-associative: 2^3^2 = 2^9
//!   postfix = primary '%'*                  -- 12.5% means 12.5 / 100
//!   primary = number | '(' expr ')'
//! Each grammar rule is one method below, and each method calls the rule just above it in
//! precedence. That is what makes `2+3*4` come out as 14 and not 20.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::async_util::BoxFuture;
use crate::error::ToolError;
use crate::tools::TypedTool;

const MAX_LEN: usize = 200;

#[derive(Debug, Deserialize)]
pub struct CalcArgs {
    pub expression: String,
}

pub struct CalculatorTool;

impl TypedTool for CalculatorTool {
    type Args = CalcArgs;

    fn name(&self) -> &str {
        "calculate"
    }

    fn description(&self) -> &str {
        "Evaluate an arithmetic expression exactly and return the number. Supports + - * / ^, \
         parentheses and a percent sign (12.5% = 0.125). Use it for ANY calculation instead of \
         computing in your head. Numbers and operators only: no words, no units."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "expression": {
                    "type": "string",
                    "description": "Arithmetic expression, e.g. \"840 * 0.125\" or \"(3.5*4 + 2*3) / 6\""
                }
            },
            "required": ["expression"]
        })
    }

    fn run<'a>(&'a self, args: CalcArgs) -> BoxFuture<'a, Result<String, ToolError>> {
        Box::pin(async move {
            if args.expression.chars().count() > MAX_LEN {
                return Err(ToolError::Failed(format!("the expression is longer than {MAX_LEN} characters")));
            }
            evaluate(&args.expression)
                .map(format_number)
                .map_err(|reason| ToolError::Failed(format!("cannot evaluate `{}`: {reason}", args.expression)))
        })
    }
}

/// Evaluates an expression. Errors are plain sentences the model can read.
pub fn evaluate(input: &str) -> Result<f64, String> {
    let mut parser = Parser {
        chars: input.chars().filter(|c| !c.is_whitespace()).collect(),
        pos: 0,
    };
    if parser.chars.is_empty() {
        return Err("the expression is empty".to_string());
    }
    let value = parser.expr()?;
    if let Some(c) = parser.peek() {
        return Err(format!("unexpected character `{c}` (only numbers and + - * / ^ ( ) % are allowed)"));
    }
    if !value.is_finite() {
        return Err("the result is too large or not a number".to_string());
    }
    Ok(value)
}

/// 105.0 -> "105", 0.1+0.2 -> "0.3" (rounded to 10 decimals, trailing zeros removed).
pub fn format_number(x: f64) -> String {
    let text = format!("{x:.10}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match text {
        "" | "-" | "-0" => "0".to_string(),
        other => other.to_string(),
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn expr(&mut self) -> Result<f64, String> {
        let mut value = self.term()?;
        loop {
            match self.peek() {
                Some('+') => {
                    self.pos += 1;
                    value += self.term()?;
                }
                Some('-') => {
                    self.pos += 1;
                    value -= self.term()?;
                }
                _ => return Ok(value),
            }
        }
    }

    fn term(&mut self) -> Result<f64, String> {
        let mut value = self.unary()?;
        loop {
            match self.peek() {
                Some('*') => {
                    self.pos += 1;
                    value *= self.unary()?;
                }
                Some('/') => {
                    self.pos += 1;
                    let divisor = self.unary()?;
                    if divisor == 0.0 {
                        return Err("division by zero".to_string());
                    }
                    value /= divisor;
                }
                _ => return Ok(value),
            }
        }
    }

    fn unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some('-') => {
                self.pos += 1;
                Ok(-self.unary()?)
            }
            Some('+') => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<f64, String> {
        let base = self.postfix()?;
        if self.peek() == Some('^') {
            self.pos += 1;
            let exponent = self.unary()?;
            return Ok(base.powf(exponent));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<f64, String> {
        let mut value = self.primary()?;
        while self.peek() == Some('%') {
            self.pos += 1;
            value /= 100.0;
        }
        Ok(value)
    }

    fn primary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some('(') => {
                self.pos += 1;
                let value = self.expr()?;
                if self.peek() != Some(')') {
                    return Err("missing closing parenthesis `)`".to_string());
                }
                self.pos += 1;
                Ok(value)
            }
            Some(c) if c.is_ascii_digit() || c == '.' => self.number(),
            Some(c) => Err(format!("unexpected character `{c}` (only numbers and + - * / ^ ( ) % are allowed)")),
            None => Err("the expression ends too early (a number is missing)".to_string()),
        }
    }

    fn number(&mut self) -> Result<f64, String> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == '.') {
            self.pos += 1;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        text.parse::<f64>().map_err(|_| format!("`{text}` is not a valid number"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(s: &str) -> String {
        format_number(evaluate(s).unwrap())
    }

    #[test]
    fn basic_arithmetic_and_precedence() {
        assert_eq!(eval("2+3*4"), "14");
        assert_eq!(eval("(2+3)*4"), "20");
        assert_eq!(eval("10/4"), "2.5");
        assert_eq!(eval("840 * 0.125"), "105");
        assert_eq!(eval("0.1+0.2"), "0.3");
    }

    #[test]
    fn unary_power_and_percent() {
        assert_eq!(eval("-2^2"), "-4");
        assert_eq!(eval("2^3^2"), "512");
        assert_eq!(eval("12.5% * 840"), "105");
        assert_eq!(eval("--5"), "5");
        assert_eq!(eval("3*-2"), "-6");
    }

    #[test]
    fn errors_are_readable() {
        assert!(evaluate("1/0").unwrap_err().contains("division by zero"));
        assert!(evaluate("").is_err());
        assert!(evaluate("2+").unwrap_err().contains("ends too early"));
        assert!(evaluate("(1+2").unwrap_err().contains("closing parenthesis"));
        assert!(evaluate("12.5% of 840").unwrap_err().contains("unexpected character"));
        assert!(evaluate("1.2.3").unwrap_err().contains("not a valid number"));
        assert!(evaluate("9^9^9^9").is_err());
    }

    #[test]
    fn formatting() {
        assert_eq!(format_number(0.0), "0");
        assert_eq!(format_number(-0.0), "0");
        assert_eq!(format_number(100.0), "100");
        assert_eq!(format_number(-3.25), "-3.25");
    }
}
