use std::{ffi::OsStr, io};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[derive(Default)]
pub struct Exclusions {
    patterns: Vec<Vec<char>>,
}

impl Exclusions {
    pub fn new(patterns: &[String]) -> io::Result<Self> {
        if patterns.len() > 16 {
            return Err(invalid("use no more than 16 exclusion patterns"));
        }
        let patterns = patterns
            .iter()
            .map(|pattern| {
                if pattern.is_empty()
                    || pattern.chars().count() > 128
                    || pattern
                        .chars()
                        .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':'))
                {
                    return Err(invalid(
                        "exclusion requires a leaf name pattern of 1–128 characters, not a path",
                    ));
                }
                Ok(pattern.chars().map(fold).collect())
            })
            .collect::<io::Result<_>>()?;
        Ok(Self { patterns })
    }

    pub fn active(&self) -> bool {
        !self.patterns.is_empty()
    }

    pub fn matches(&self, name: &OsStr) -> bool {
        if !self.active() {
            return false;
        }
        let Some(name) = name.to_str() else {
            return false;
        };
        let name = name.chars().map(fold).collect::<Vec<_>>();
        self.patterns.iter().any(|p| matches_leaf(p, &name))
    }
}

fn fold(ch: char) -> char {
    if cfg!(windows) {
        ch.to_ascii_lowercase()
    } else {
        ch
    }
}

fn matches_leaf(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star = None;
    let mut consumed = 0;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some(p);
                consumed = n;
                p += 1;
            }
            Some(ch) if *ch == '?' || *ch == name[n] => {
                p += 1;
                n += 1;
            }
            _ => {
                let Some(star) = star else { return false };
                consumed += 1;
                n = consumed;
                p = star + 1;
            }
        }
    }
    pattern[p..].iter().all(|ch| *ch == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaf_matching_is_anchored_and_bounded() {
        let ex = Exclusions::new(&["*.tmp".into(), "a?*a.txt".into(), "logs".into()]).unwrap();
        assert!(ex.matches(OsStr::new("my.tmp")));
        assert!(!ex.matches(OsStr::new("my.tmp.saved")));
        assert!(ex.matches(OsStr::new("aééta.txt")));
        assert!(!ex.matches(OsStr::new("aa.txt")));
        assert_eq!(ex.matches(OsStr::new("LOGS")), cfg!(windows));
        assert!(Exclusions::new(&["a/b".into()]).is_err());
        assert!(Exclusions::new(&["x".repeat(129)]).is_err());
        assert!(Exclusions::new(&vec!["x".into(); 17]).is_err());
    }
}
