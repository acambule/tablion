//! Which names the explorer hides (setting `explorer.exclude`).

/// The default: folders one rarely wants to see.
pub const DEFAULT_EXCLUDES: &str = ".git, .idea, .vs, node_modules, target";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule {
    /// Exactly this name.
    Exact(String),
    /// `*.tmp`: ends with this.
    Suffix(String),
    /// `Temp*`: begins with this.
    Prefix(String),
}

/// A list of names and simple patterns, separated by commas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Excludes {
    rules: Vec<Rule>,
}

impl Excludes {
    /// Reads `build, dist, *.user, Temp*`. Empty entries and white space do not count; a pattern
    /// with `*` in the middle or several `*` is taken as an exact name.
    pub fn parse(text: &str) -> Self {
        let rules = text
            .split([',', ';', '\n'])
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| match (t.strip_prefix('*'), t.strip_suffix('*')) {
                (Some(rest), _) if !rest.contains('*') && !rest.is_empty() => {
                    Rule::Suffix(rest.to_owned())
                }
                (_, Some(rest)) if !rest.contains('*') && !rest.is_empty() => {
                    Rule::Prefix(rest.to_owned())
                }
                _ => Rule::Exact(t.to_owned()),
            })
            .collect();
        Self { rules }
    }

    pub fn matches(&self, name: &str) -> bool {
        self.rules.iter().any(|r| match r {
            Rule::Exact(n) => n == name,
            Rule::Suffix(s) => name.ends_with(s.as_str()),
            Rule::Prefix(p) => name.starts_with(p.as_str()),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_list_hides_the_usual_folders() {
        let e = Excludes::parse(DEFAULT_EXCLUDES);
        for n in [".git", ".idea", "node_modules", "target"] {
            assert!(e.matches(n), "{n}");
        }
        for n in ["src", "Target", "targets", ".github", "gitignore"] {
            assert!(!e.matches(n), "{n}");
        }
    }

    #[test]
    fn patterns_and_separators() {
        let e = Excludes::parse(" *.user ;Temp*,\n  .DS_Store ,,");
        assert!(e.matches("a.proj.user") && e.matches("x.user"));
        assert!(e.matches("Temp") && e.matches("Temporary"));
        assert!(e.matches(".DS_Store"));
        assert!(!e.matches("user") && !e.matches("MyTemp"));
        assert!(Excludes::parse(" , ").is_empty());
    }
}
