use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalculationError {
    EmptyExpression,
    InvalidExpression,
    DivisionByZero,
    NonFiniteResult,
}

impl fmt::Display for CalculationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::EmptyExpression => "expression is empty",
            Self::InvalidExpression => "expression is invalid",
            Self::DivisionByZero => "division by zero",
            Self::NonFiniteResult => "result is not finite",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for CalculationError {}

pub fn evaluate(expression: &str) -> Result<f64, CalculationError> {
    if expression.trim().is_empty() {
        return Err(CalculationError::EmptyExpression);
    }
    if expression.len() > 256 {
        return Err(CalculationError::InvalidExpression);
    }

    let mut parser = Parser {
        input: expression.as_bytes(),
        position: 0,
    };
    let value = parser.parse_expression()?;
    parser.skip_whitespace();
    if parser.position != parser.input.len() {
        return Err(CalculationError::InvalidExpression);
    }
    ensure_finite(value)
}

pub fn format_result(value: f64) -> String {
    if value.abs() >= 1e15 || (value != 0.0 && value.abs() < 1e-12) {
        return value.to_string();
    }

    let formatted = format!("{value:.12}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

struct Parser<'a> {
    input: &'a [u8],
    position: usize,
}

impl Parser<'_> {
    fn parse_expression(&mut self) -> Result<f64, CalculationError> {
        let mut value = self.parse_term()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'+') => {
                    self.position += 1;
                    value += self.parse_term()?;
                }
                Some(b'-') => {
                    self.position += 1;
                    value -= self.parse_term()?;
                }
                _ => return ensure_finite(value),
            }
            ensure_finite(value)?;
        }
    }

    fn parse_term(&mut self) -> Result<f64, CalculationError> {
        let mut value = self.parse_unary()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'*') => {
                    self.position += 1;
                    value *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.position += 1;
                    let divisor = self.parse_unary()?;
                    if divisor == 0.0 {
                        return Err(CalculationError::DivisionByZero);
                    }
                    value /= divisor;
                }
                Some(b'%') => {
                    self.position += 1;
                    let divisor = self.parse_unary()?;
                    if divisor == 0.0 {
                        return Err(CalculationError::DivisionByZero);
                    }
                    value %= divisor;
                }
                _ => return ensure_finite(value),
            }
            ensure_finite(value)?;
        }
    }

    fn parse_unary(&mut self) -> Result<f64, CalculationError> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'+') => {
                self.position += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.position += 1;
                ensure_finite(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<f64, CalculationError> {
        self.skip_whitespace();
        if self.peek() == Some(b'(') {
            self.position += 1;
            let value = self.parse_expression()?;
            self.skip_whitespace();
            if self.peek() != Some(b')') {
                return Err(CalculationError::InvalidExpression);
            }
            self.position += 1;
            return Ok(value);
        }

        self.parse_number()
    }

    fn parse_number(&mut self) -> Result<f64, CalculationError> {
        let start = self.position;
        let mut digits = 0;

        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.position += 1;
            digits += 1;
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.position += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return Err(CalculationError::InvalidExpression);
        }

        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            let exponent_start = self.position;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.position += 1;
            }
            if self.position == exponent_start {
                return Err(CalculationError::InvalidExpression);
            }
        }

        let number = std::str::from_utf8(&self.input[start..self.position])
            .map_err(|_| CalculationError::InvalidExpression)?
            .parse::<f64>()
            .map_err(|_| CalculationError::InvalidExpression)?;
        ensure_finite(number)
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.position += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.position).copied()
    }
}

fn ensure_finite(value: f64) -> Result<f64, CalculationError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(CalculationError::NonFiniteResult)
    }
}

#[cfg(test)]
mod tests {
    use super::{evaluate, format_result, CalculationError};

    #[test]
    fn evaluates_operator_precedence_and_parentheses() {
        assert_eq!(evaluate("2 + 3 * (4 - 1)"), Ok(11.0));
    }

    #[test]
    fn evaluates_unary_signs_and_exponents() {
        assert_eq!(evaluate("-2.5 * +4 + 1e1"), Ok(0.0));
    }

    #[test]
    fn rejects_incomplete_and_trailing_input() {
        assert_eq!(evaluate("2 +"), Err(CalculationError::InvalidExpression));
        assert_eq!(
            evaluate("2 + 2 xyz"),
            Err(CalculationError::InvalidExpression)
        );
    }

    #[test]
    fn rejects_division_by_zero_and_non_finite_results() {
        assert_eq!(
            evaluate("10 / (3 - 3)"),
            Err(CalculationError::DivisionByZero)
        );
        assert_eq!(
            evaluate("1e308 * 1e308"),
            Err(CalculationError::NonFiniteResult)
        );
    }

    #[test]
    fn formats_decimal_results_without_float_noise() {
        assert_eq!(format_result(evaluate("0.1 + 0.2").unwrap()), "0.3");
        assert_eq!(format_result(-0.0), "0");
    }
}
