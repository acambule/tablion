//! Conditions for bindings (`"when": "sidebarFocus"`), as in VS Code: names, `!`, `&&`, `||` and
//! parentheses. A binding applies only if its condition holds in the current [`Context`].

use std::collections::BTreeSet;
use std::fmt;

/// The areas of which at most one receives the keys at any time. Two conditions with different
/// areas never overlap.
pub const FOCUS_AREAS: &[&str] = &["sidebarFocus", "documentFocus", "panelFocus"];

/// What currently holds: the names that are "true".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context(BTreeSet<String>);

impl Context {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a true name.
    pub fn with(mut self, name: &str) -> Self {
        self.0.insert(name.to_owned());
        self
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.contains(name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Expr {
    Name(String),
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
}

/// A condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct When {
    expr: Expr,
    text: String,
}

struct Parser<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.chars.peek().is_some_and(|c| c.is_whitespace()) {
            self.chars.next();
        }
    }

    fn eat(&mut self, s: &str) -> bool {
        self.skip();
        let mut probe = self.chars.clone();
        for c in s.chars() {
            if probe.next() != Some(c) {
                return false;
            }
        }
        self.chars = probe;
        true
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut left = self.and()?;
        while self.eat("||") {
            left = Expr::Or(Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut left = self.unary()?;
        while self.eat("&&") {
            left = Expr::And(Box::new(left), Box::new(self.unary()?));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if self.eat("(") {
            let inner = self.or()?;
            if !self.eat(")") {
                return Err("\")\" is missing".to_owned());
            }
            return Ok(inner);
        }
        self.skip();
        let mut name = String::new();
        while let Some(&c) = self.chars.peek() {
            if c.is_alphanumeric() || c == '_' || c == '.' {
                name.push(c);
                self.chars.next();
            } else {
                break;
            }
        }
        if name.is_empty() {
            return Err(match self.chars.peek() {
                Some(c) => format!("unexpected character \"{c}\""),
                None => "a name is missing".to_owned(),
            });
        }
        Ok(Expr::Name(name))
    }
}

impl When {
    pub fn parse(text: &str) -> Result<When, String> {
        let mut p = Parser {
            chars: text.chars().peekable(),
        };
        let expr = p.or().map_err(|e| format!("condition \"{text}\": {e}"))?;
        p.skip();
        if let Some(c) = p.chars.peek() {
            return Err(format!(
                "condition \"{text}\": unexpected character \"{c}\""
            ));
        }
        Ok(When {
            expr,
            text: text.trim().to_owned(),
        })
    }

    /// The text as it appears in the file.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn eval(&self, ctx: &Context) -> bool {
        fn go(e: &Expr, f: &dyn Fn(&str) -> bool) -> bool {
            match e {
                Expr::Name(n) => f(n),
                Expr::Not(a) => !go(a, f),
                Expr::And(a, b) => go(a, f) && go(b, f),
                Expr::Or(a, b) => go(a, f) || go(b, f),
            }
        }
        go(&self.expr, &|n| ctx.has(n))
    }

    fn names(&self, out: &mut BTreeSet<String>) {
        fn go(e: &Expr, out: &mut BTreeSet<String>) {
            match e {
                Expr::Name(n) => {
                    out.insert(n.clone());
                }
                Expr::Not(a) => go(a, out),
                Expr::And(a, b) | Expr::Or(a, b) => {
                    go(a, out);
                    go(b, out);
                }
            }
        }
        go(&self.expr, out);
    }
}

impl fmt::Display for When {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Can both conditions hold at the same time? A missing one holds everywhere. Only one area from
/// [`FOCUS_AREAS`] counts at a time; other names are free.
pub fn overlap(a: Option<&When>, b: Option<&When>) -> bool {
    let mut names = BTreeSet::new();
    for w in [a, b].into_iter().flatten() {
        w.names(&mut names);
    }
    let free: Vec<&String> = names
        .iter()
        .filter(|n| !FOCUS_AREAS.contains(&n.as_str()))
        .collect();
    if free.len() > 10 {
        return true; // too many names to try them all: better to report an overlap
    }
    let areas: Vec<Option<&str>> = std::iter::once(None)
        .chain(FOCUS_AREAS.iter().copied().map(Some))
        .collect();
    for area in areas {
        for mask in 0u32..(1 << free.len()) {
            let mut ctx = Context::new();
            if let Some(area) = area {
                ctx = ctx.with(area);
            }
            for (i, n) in free.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    ctx = ctx.with(n);
                }
            }
            if a.is_none_or(|w| w.eval(&ctx)) && b.is_none_or(|w| w.eval(&ctx)) {
                return true;
            }
        }
    }
    false
}
