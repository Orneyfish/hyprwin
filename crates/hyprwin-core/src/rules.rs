//! Compiled window rule engine and stackless window-geometry expression evaluator.

use std::fmt;

use regex_lite::Regex;

use crate::geometry::PhysicalRect;

const MAX_EXPR_TOKENS: usize = 256;

/// Declarative window matching and property override specification.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowRuleInput {
    /// Regex matched against the window class name (`None` matches any class).
    pub class: Option<String>,
    /// Regex matched against the window title (`None` matches any title).
    pub title: Option<String>,
    /// Regex matched against the owning process name (`None` matches any process).
    pub process: Option<String>,
    /// Optional matcher requiring the window's current pinned state to match.
    pub match_pin: Option<bool>,
    /// Optional matcher requiring the window's current floating state to match.
    pub match_float: Option<bool>,
    /// Override pinned state when the rule matches.
    pub pin: Option<bool>,
    /// Override floating state when the rule matches.
    pub float: Option<bool>,
    /// Override window size as `(width_expr, height_expr)`.
    pub size: Option<(String, String)>,
    /// Override window position as `(x_expr, y_expr)`.
    pub move_pos: Option<(String, String)>,
    /// Override active/inactive border color expression.
    pub border_color: Option<String>,
    /// Center the window on the monitor work area.
    pub center: Option<bool>,
    /// Preserve aspect ratio during resize/placement.
    pub keep_aspect_ratio: Option<bool>,
    /// Allow tearing / immediate presentation for latency-sensitive windows.
    pub immediate: Option<bool>,
    /// Disable window drop shadow.
    pub no_shadow: Option<bool>,
    /// Disable background blur.
    pub no_blur: Option<bool>,
}

/// Snapshot of a window's properties evaluated against [`WindowRuleEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowQuery<'a> {
    pub class: &'a str,
    pub title: &'a str,
    pub process: &'a str,
    pub is_pinned: bool,
    pub is_floating: bool,
}

/// Merged rule overrides produced by evaluating all matching rules in order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EvaluatedWindowRule {
    pub pin: Option<bool>,
    pub float: Option<bool>,
    pub size: Option<(String, String)>,
    pub move_pos: Option<(String, String)>,
    pub border_color: Option<String>,
    pub center: Option<bool>,
    pub keep_aspect_ratio: Option<bool>,
    pub immediate: Option<bool>,
    pub no_shadow: Option<bool>,
    pub no_blur: Option<bool>,
}

/// Error returned when compiling [`WindowRuleInput`] regex matchers fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowRuleError {
    InvalidRegex {
        field: &'static str,
        pattern: String,
        message: String,
    },
}

impl fmt::Display for WindowRuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRegex {
                field,
                pattern,
                message,
            } => write!(
                f,
                "invalid window rule regex for `{field}` (`{pattern}`): {message}"
            ),
        }
    }
}

impl std::error::Error for WindowRuleError {}

#[derive(Debug, Clone)]
struct CompiledWindowRule {
    class: Option<Regex>,
    title: Option<Regex>,
    process: Option<Regex>,
    match_pin: Option<bool>,
    match_float: Option<bool>,
    pin: Option<bool>,
    float: Option<bool>,
    size: Option<(String, String)>,
    move_pos: Option<(String, String)>,
    border_color: Option<String>,
    center: Option<bool>,
    keep_aspect_ratio: Option<bool>,
    immediate: Option<bool>,
    no_shadow: Option<bool>,
    no_blur: Option<bool>,
}

impl CompiledWindowRule {
    fn compile(input: &WindowRuleInput) -> Result<Self, WindowRuleError> {
        Ok(Self {
            class: compile_opt_regex("class", input.class.as_deref())?,
            title: compile_opt_regex("title", input.title.as_deref())?,
            process: compile_opt_regex("process", input.process.as_deref())?,
            match_pin: input.match_pin,
            match_float: input.match_float,
            pin: input.pin,
            float: input.float,
            size: input.size.clone(),
            move_pos: input.move_pos.clone(),
            border_color: input.border_color.clone(),
            center: input.center,
            keep_aspect_ratio: input.keep_aspect_ratio,
            immediate: input.immediate,
            no_shadow: input.no_shadow,
            no_blur: input.no_blur,
        })
    }

    fn matches(&self, query: &WindowQuery<'_>) -> bool {
        self.class
            .as_ref()
            .is_none_or(|re| re.is_match(query.class))
            && self
                .title
                .as_ref()
                .is_none_or(|re| re.is_match(query.title))
            && self
                .process
                .as_ref()
                .is_none_or(|re| re.is_match(query.process))
            && self.match_pin.is_none_or(|p| p == query.is_pinned)
            && self.match_float.is_none_or(|f| f == query.is_floating)
    }

    fn apply_to(&self, out: &mut EvaluatedWindowRule) {
        if let Some(pin) = self.pin {
            out.pin = Some(pin);
        }
        if let Some(float) = self.float {
            out.float = Some(float);
        }
        if let Some(size) = &self.size {
            out.size = Some(size.clone());
        }
        if let Some(move_pos) = &self.move_pos {
            out.move_pos = Some(move_pos.clone());
        }
        if let Some(border_color) = &self.border_color {
            out.border_color = Some(border_color.clone());
        }
        if let Some(center) = self.center {
            out.center = Some(center);
        }
        if let Some(keep_aspect_ratio) = self.keep_aspect_ratio {
            out.keep_aspect_ratio = Some(keep_aspect_ratio);
        }
        if let Some(immediate) = self.immediate {
            out.immediate = Some(immediate);
        }
        if let Some(no_shadow) = self.no_shadow {
            out.no_shadow = Some(no_shadow);
        }
        if let Some(no_blur) = self.no_blur {
            out.no_blur = Some(no_blur);
        }
    }
}

fn compile_opt_regex(
    field: &'static str,
    pattern: Option<&str>,
) -> Result<Option<Regex>, WindowRuleError> {
    let Some(raw) = pattern else {
        return Ok(None);
    };
    Regex::new(raw)
        .map(Some)
        .map_err(|err| WindowRuleError::InvalidRegex {
            field,
            pattern: raw.to_string(),
            message: err.to_string(),
        })
}

/// Pre-compiled window rule engine evaluating windows without re-compiling regexes per event.
#[derive(Debug, Clone, Default)]
pub struct WindowRuleEngine {
    rules: Vec<CompiledWindowRule>,
}

impl WindowRuleEngine {
    /// Compiles all regex matchers in `inputs` once up front.
    ///
    /// # Errors
    /// Returns [`WindowRuleError::InvalidRegex`] if any rule contains an invalid regex pattern.
    pub fn compile(inputs: &[WindowRuleInput]) -> Result<Self, WindowRuleError> {
        let mut rules = Vec::with_capacity(inputs.len());
        for input in inputs {
            rules.push(CompiledWindowRule::compile(input)?);
        }
        Ok(Self { rules })
    }

    /// Number of compiled rules in this engine.
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// Returns `true` if no rules are registered.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Evaluates all compiled rules in order against `query`, merging matching overrides.
    pub fn evaluate(&self, query: &WindowQuery<'_>) -> EvaluatedWindowRule {
        let mut out = EvaluatedWindowRule::default();
        for rule in &self.rules {
            if rule.matches(query) {
                rule.apply_to(&mut out);
            }
        }
        out
    }
}

/// Variables available to [`eval_geom_expr`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GeomVars {
    pub monitor_w: i32,
    pub monitor_h: i32,
    pub window_w: i32,
    pub window_h: i32,
}

impl GeomVars {
    /// Constructs geometry expression variables explicitly.
    pub const fn new(monitor_w: i32, monitor_h: i32, window_w: i32, window_h: i32) -> Self {
        Self {
            monitor_w,
            monitor_h,
            window_w,
            window_h,
        }
    }

    /// Constructs geometry variables from monitor and window [`PhysicalRect`] dimensions,
    /// saturating `u32` dimensions that exceed `i32::MAX`.
    pub fn from_rects(monitor: PhysicalRect, window: PhysicalRect) -> Self {
        Self {
            monitor_w: i32::try_from(monitor.width).unwrap_or(i32::MAX),
            monitor_h: i32::try_from(monitor.height).unwrap_or(i32::MAX),
            window_w: i32::try_from(window.width).unwrap_or(i32::MAX),
            window_h: i32::try_from(window.height).unwrap_or(i32::MAX),
        }
    }
}

/// Error returned when parsing or evaluating a window geometry expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeomExprError {
    EmptyExpression,
    UnexpectedChar(char),
    InvalidNumber(String),
    UnknownVariable(String),
    UnmatchedParen,
    InvalidSyntax(&'static str),
    DivisionByZero,
    NumericOverflow,
    TokenLimitExceeded,
}

impl fmt::Display for GeomExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyExpression => f.write_str("empty geometry expression"),
            Self::UnexpectedChar(ch) => write!(f, "unexpected character `{ch}` in expression"),
            Self::InvalidNumber(raw) => write!(f, "invalid numeric literal `{raw}`"),
            Self::UnknownVariable(name) => write!(f, "unknown geometry variable `{name}`"),
            Self::UnmatchedParen => f.write_str("unmatched parenthesis in geometry expression"),
            Self::InvalidSyntax(msg) => write!(f, "invalid expression syntax: {msg}"),
            Self::DivisionByZero => f.write_str("division by zero in geometry expression"),
            Self::NumericOverflow => f.write_str("numeric overflow in geometry expression"),
            Self::TokenLimitExceeded => f.write_str("geometry expression exceeds token limit"),
        }
    }
}

impl std::error::Error for GeomExprError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    LParen,
    Add,
    Sub,
    Mul,
    Div,
    UnaryNeg,
}

impl Op {
    const fn precedence(self) -> u8 {
        match self {
            Self::LParen => 0,
            Self::Add | Self::Sub => 1,
            Self::Mul | Self::Div => 2,
            Self::UnaryNeg => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Number(f64),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
}

fn tokenize_geom_expr(expr: &str, vars: GeomVars) -> Result<Vec<Token>, GeomExprError> {
    let bytes = expr.as_bytes();
    let mut tokens = Vec::new();
    let mut idx = 0;

    while let Some(&b) = bytes.get(idx) {
        if b.is_ascii_whitespace() {
            idx += 1;
            continue;
        }
        if tokens.len() >= MAX_EXPR_TOKENS {
            return Err(GeomExprError::TokenLimitExceeded);
        }
        match b {
            b'+' => {
                tokens.push(Token::Plus);
                idx += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                idx += 1;
            }
            b'*' => {
                tokens.push(Token::Star);
                idx += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                idx += 1;
            }
            b'(' => {
                tokens.push(Token::LParen);
                idx += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                idx += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = idx;
                let mut dot_count = 0_usize;
                while let Some(&ch) = bytes.get(idx) {
                    if ch.is_ascii_digit() {
                        idx += 1;
                    } else if ch == b'.' {
                        dot_count += 1;
                        idx += 1;
                    } else {
                        break;
                    }
                }
                let raw = expr
                    .get(start..idx)
                    .ok_or(GeomExprError::InvalidSyntax("invalid UTF-8 slice"))?;
                if dot_count > 1 || raw == "." {
                    return Err(GeomExprError::InvalidNumber(raw.to_string()));
                }
                let value = raw
                    .parse::<f64>()
                    .map_err(|_| GeomExprError::InvalidNumber(raw.to_string()))?;
                if !value.is_finite() {
                    return Err(GeomExprError::InvalidNumber(raw.to_string()));
                }
                tokens.push(Token::Number(value));
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let start = idx;
                idx += 1;
                while let Some(&ch) = bytes.get(idx) {
                    if ch.is_ascii_alphanumeric() || ch == b'_' {
                        idx += 1;
                    } else {
                        break;
                    }
                }
                let ident = expr
                    .get(start..idx)
                    .ok_or(GeomExprError::InvalidSyntax("invalid identifier slice"))?;
                let val = match ident {
                    "monitor_w" => f64::from(vars.monitor_w),
                    "monitor_h" => f64::from(vars.monitor_h),
                    "window_w" => f64::from(vars.window_w),
                    "window_h" => f64::from(vars.window_h),
                    other => return Err(GeomExprError::UnknownVariable(other.to_string())),
                };
                tokens.push(Token::Number(val));
            }
            _ => {
                let ch = expr[idx..]
                    .chars()
                    .next()
                    .ok_or(GeomExprError::InvalidSyntax("unexpected end of input"))?;
                return Err(GeomExprError::UnexpectedChar(ch));
            }
        }
    }

    Ok(tokens)
}

fn apply_op(op: Op, values: &mut Vec<f64>) -> Result<(), GeomExprError> {
    match op {
        Op::UnaryNeg => {
            let val = values.pop().ok_or(GeomExprError::InvalidSyntax(
                "missing operand for unary minus",
            ))?;
            values.push(-val);
        }
        Op::Add | Op::Sub | Op::Mul | Op::Div => {
            let rhs = values
                .pop()
                .ok_or(GeomExprError::InvalidSyntax("missing right operand"))?;
            let lhs = values
                .pop()
                .ok_or(GeomExprError::InvalidSyntax("missing left operand"))?;
            let res = match op {
                Op::Add => lhs + rhs,
                Op::Sub => lhs - rhs,
                Op::Mul => lhs * rhs,
                Op::Div => {
                    if rhs == 0.0 {
                        return Err(GeomExprError::DivisionByZero);
                    }
                    lhs / rhs
                }
                Op::LParen | Op::UnaryNeg => unreachable!(),
            };
            if !res.is_finite() {
                return Err(GeomExprError::NumericOverflow);
            }
            values.push(res);
        }
        Op::LParen => return Err(GeomExprError::UnmatchedParen),
    }
    Ok(())
}

/// Evaluates an arithmetic geometry expression such as `"(monitor_w*0.25)"` or
/// `"(monitor_h-window_h)/2"` using a stackless iterative Shunting-Yard evaluator.
///
/// Supports numeric literals, `monitor_w`, `monitor_h`, `window_w`, `window_h`,
/// binary `+`, `-`, `*`, `/`, unary `-`, and parentheses.
///
/// # Errors
/// Returns [`GeomExprError`] on empty/malformed expressions, unknown variables,
/// unmatched parentheses, division by zero, token limit overflow, or `i32` overflow.
pub fn eval_geom_expr(expr: &str, vars: GeomVars) -> Result<i32, GeomExprError> {
    let tokens = tokenize_geom_expr(expr, vars)?;
    if tokens.is_empty() {
        return Err(GeomExprError::EmptyExpression);
    }

    let mut values: Vec<f64> = Vec::with_capacity(tokens.len());
    let mut ops: Vec<Op> = Vec::with_capacity(tokens.len());
    let mut expect_operand = true;

    for token in tokens {
        if expect_operand {
            match token {
                Token::Number(val) => {
                    values.push(val);
                    expect_operand = false;
                }
                Token::Minus => {
                    ops.push(Op::UnaryNeg);
                }
                Token::LParen => {
                    ops.push(Op::LParen);
                }
                Token::Plus | Token::Star | Token::Slash | Token::RParen => {
                    return Err(GeomExprError::InvalidSyntax("expected operand"));
                }
            }
        } else {
            match token {
                Token::Plus | Token::Minus | Token::Star | Token::Slash => {
                    let cur = match token {
                        Token::Plus => Op::Add,
                        Token::Minus => Op::Sub,
                        Token::Star => Op::Mul,
                        Token::Slash => Op::Div,
                        _ => unreachable!(),
                    };
                    while let Some(&top) = ops.last() {
                        if top != Op::LParen && top.precedence() >= cur.precedence() {
                            ops.pop();
                            apply_op(top, &mut values)?;
                        } else {
                            break;
                        }
                    }
                    ops.push(cur);
                    expect_operand = true;
                }
                Token::RParen => {
                    let mut found_lparen = false;
                    while let Some(top) = ops.pop() {
                        if top == Op::LParen {
                            found_lparen = true;
                            break;
                        }
                        apply_op(top, &mut values)?;
                    }
                    if !found_lparen {
                        return Err(GeomExprError::UnmatchedParen);
                    }
                }
                Token::Number(_) | Token::LParen => {
                    return Err(GeomExprError::InvalidSyntax("expected operator"));
                }
            }
        }
    }

    if expect_operand {
        return Err(GeomExprError::InvalidSyntax("trailing operator"));
    }

    while let Some(op) = ops.pop() {
        if op == Op::LParen {
            return Err(GeomExprError::UnmatchedParen);
        }
        apply_op(op, &mut values)?;
    }

    if values.len() != 1 {
        return Err(GeomExprError::InvalidSyntax("malformed expression"));
    }

    let rounded = values
        .pop()
        .ok_or(GeomExprError::InvalidSyntax("missing final value"))?
        .round();
    if !rounded.is_finite() || rounded < f64::from(i32::MIN) || rounded > f64::from(i32::MAX) {
        return Err(GeomExprError::NumericOverflow);
    }

    #[allow(clippy::cast_possible_truncation)]
    Ok(rounded as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_pip_and_rog_docking_expressions() -> Result<(), GeomExprError> {
        let vars = GeomVars::new(1920, 1200, 420, 600);
        assert_eq!(eval_geom_expr("(monitor_w*0.25)", vars)?, 480);
        assert_eq!(eval_geom_expr("(monitor_h*0.25)", vars)?, 300);
        assert_eq!(eval_geom_expr("(monitor_w*0.73)", vars)?, 1402);
        assert_eq!(eval_geom_expr("(monitor_h*0.72)", vars)?, 864);
        assert_eq!(eval_geom_expr("(monitor_h-window_h)/2", vars)?, 300);
        assert_eq!(eval_geom_expr("-(monitor_h-window_h)/2", vars)?, -300);
        assert_eq!(eval_geom_expr("10 + -3 * 2", vars)?, 4);
        assert_eq!(eval_geom_expr("--42", vars)?, 42);
        Ok(())
    }

    #[test]
    fn rejects_invalid_and_div_by_zero_expressions() {
        let vars = GeomVars::new(1920, 1080, 500, 400);
        assert_eq!(
            eval_geom_expr("", vars),
            Err(GeomExprError::EmptyExpression)
        );
        assert_eq!(
            eval_geom_expr("monitor_w / 0", vars),
            Err(GeomExprError::DivisionByZero)
        );
        assert_eq!(
            eval_geom_expr("100 / (50 - 50)", vars),
            Err(GeomExprError::DivisionByZero)
        );
        assert_eq!(
            eval_geom_expr("(monitor_w * 0.25", vars),
            Err(GeomExprError::UnmatchedParen)
        );
        assert_eq!(
            eval_geom_expr("monitor_w * 0.25)", vars),
            Err(GeomExprError::UnmatchedParen)
        );
        assert_eq!(
            eval_geom_expr("unknown_var + 1", vars),
            Err(GeomExprError::UnknownVariable("unknown_var".to_string()))
        );
        assert!(matches!(
            eval_geom_expr("()", vars),
            Err(GeomExprError::InvalidSyntax(_))
        ));
        assert!(matches!(
            eval_geom_expr("1.2.3", vars),
            Err(GeomExprError::InvalidNumber(_))
        ));
    }

    #[test]
    fn compiles_and_evaluates_window_rules_correctly() -> Result<(), WindowRuleError> {
        let rules = vec![
            WindowRuleInput {
                match_pin: Some(true),
                border_color: Some("rgba(fbba73AA) rgba(fbba7377)".to_string()),
                ..Default::default()
            },
            WindowRuleInput {
                title: Some(r"^([Pp]icture[-\s]?[Ii]n[-\s]?[Pp]icture)(.*)$".to_string()),
                float: Some(true),
                pin: Some(true),
                keep_aspect_ratio: Some(true),
                size: Some((
                    "(monitor_w*0.25)".to_string(),
                    "(monitor_h*0.25)".to_string(),
                )),
                move_pos: Some((
                    "(monitor_w*0.73)".to_string(),
                    "(monitor_h*0.72)".to_string(),
                )),
                ..Default::default()
            },
            WindowRuleInput {
                match_float: Some(false),
                no_shadow: Some(true),
                ..Default::default()
            },
            WindowRuleInput {
                process: Some(r"(?i)^ArmouryCrate\.exe$".to_string()),
                float: Some(true),
                center: Some(false),
                move_pos: Some((
                    "(monitor_w-window_w-16)".to_string(),
                    "(monitor_h-window_h)/2".to_string(),
                )),
                ..Default::default()
            },
        ];

        let engine = WindowRuleEngine::compile(&rules)?;
        assert_eq!(engine.len(), 4);

        let pip = engine.evaluate(&WindowQuery {
            class: "MozillaWindowClass",
            title: "Picture-in-Picture",
            process: "firefox.exe",
            is_pinned: false,
            is_floating: false,
        });
        assert_eq!(pip.float, Some(true));
        assert_eq!(pip.pin, Some(true));
        assert_eq!(pip.keep_aspect_ratio, Some(true));
        assert_eq!(pip.no_shadow, Some(true));
        assert_eq!(
            pip.size,
            Some((
                "(monitor_w*0.25)".to_string(),
                "(monitor_h*0.25)".to_string()
            ))
        );

        let pinned_pip = engine.evaluate(&WindowQuery {
            class: "MozillaWindowClass",
            title: "Picture in Picture",
            process: "firefox.exe",
            is_pinned: true,
            is_floating: true,
        });
        assert_eq!(
            pinned_pip.border_color.as_deref(),
            Some("rgba(fbba73AA) rgba(fbba7377)")
        );
        assert_eq!(pinned_pip.no_shadow, None);

        let rog = engine.evaluate(&WindowQuery {
            class: "HwndWrapper",
            title: "ROG Companion",
            process: "ArmouryCrate.exe",
            is_pinned: false,
            is_floating: true,
        });
        assert_eq!(rog.float, Some(true));
        assert_eq!(
            rog.move_pos,
            Some((
                "(monitor_w-window_w-16)".to_string(),
                "(monitor_h-window_h)/2".to_string()
            ))
        );
        Ok(())
    }

    #[test]
    fn rejects_invalid_regex_at_compile_time() {
        let bad = vec![WindowRuleInput {
            title: Some("[unclosed".to_string()),
            ..Default::default()
        }];
        assert!(matches!(
            WindowRuleEngine::compile(&bad),
            Err(WindowRuleError::InvalidRegex { field: "title", .. })
        ));
    }
}
