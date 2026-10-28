//! A small backtracking regular expression matcher for Regex rules:
//! literals, `.`, classes (`[a-z]`, `[^/]`, `\d \w \s` and their
//! negations), groups with `|`, `^ $`, and `* + ? {m} {m,} {m,n}` (lazy
//! with a trailing `?`). Always case-insensitive; `(?:` and `(?i)` are
//! accepted. Matching gives up (no match) past a step budget.

use std::cell::Cell;

#[derive(Clone, Debug)]
enum Item {
    Ch(char),
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

#[derive(Clone, Debug)]
enum Node {
    Ch(char),
    Any,
    Class { neg: bool, items: Vec<Item> },
    Start,
    End,
    Group(Vec<Vec<Node>>),
    Repeat { node: Box<Node>, min: u32, max: u32, greedy: bool },
}

#[derive(Debug)]
pub struct Regex {
    alts: Vec<Vec<Node>>,
}

const STEPS: u32 = 200_000;

impl Regex {
    pub fn new(pattern: &str) -> Result<Regex, String> {
        let pat = pattern.strip_prefix("(?i)").unwrap_or(pattern);
        let chars: Vec<char> = pat.chars().flat_map(char::to_lowercase).collect();
        let mut p = Parser { s: &chars, i: 0 };
        let alts = p.alts(0)?;
        if p.i < chars.len() {
            return Err("unbalanced )".into());
        }
        Ok(Regex { alts })
    }

    /// Whether the pattern matches anywhere in `text`.
    pub fn is_match(&self, text: &str) -> bool {
        let t: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
        let m = Matcher { t: &t, steps: Cell::new(0) };
        (0..=t.len()).any(|start| m.steps.get() < STEPS && self.alts.iter().any(|s| m.seq(s, start, &mut |_| true)))
    }
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn alts(&mut self, depth: u32) -> Result<Vec<Vec<Node>>, String> {
        if depth > 50 {
            return Err("too deeply nested".into());
        }
        let mut alts = vec![Vec::new()];
        while let Some(c) = self.peek() {
            match c {
                '|' => {
                    self.i += 1;
                    alts.push(Vec::new());
                }
                ')' => break,
                _ => {
                    let atom = self.atom(depth)?;
                    let node = self.quant(atom)?;
                    alts.last_mut().expect("an alternative").push(node);
                }
            }
        }
        Ok(alts)
    }

    fn atom(&mut self, depth: u32) -> Result<Node, String> {
        let c = self.peek().ok_or("unexpected end")?;
        self.i += 1;
        Ok(match c {
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '(' => {
                if self.s[self.i..].starts_with(&['?', ':']) {
                    self.i += 2;
                }
                let alts = self.alts(depth + 1)?;
                if self.peek() != Some(')') {
                    return Err("missing )".into());
                }
                self.i += 1;
                Node::Group(alts)
            }
            '[' => self.class()?,
            '\\' => match self.escape()? {
                Item::Ch(c) => Node::Ch(c),
                item => Node::Class { neg: false, items: vec![item] },
            },
            '*' | '+' | '?' | '{' => return Err(format!("nothing to repeat before {c}")),
            c => Node::Ch(c),
        })
    }

    fn escape(&mut self) -> Result<Item, String> {
        let c = self.peek().ok_or("trailing \\")?;
        self.i += 1;
        Ok(match c {
            'd' => Item::Digit(true),
            'D' => Item::Digit(false),
            'w' => Item::Word(true),
            'W' => Item::Word(false),
            's' => Item::Space(true),
            'S' => Item::Space(false),
            'n' => Item::Ch('\n'),
            't' => Item::Ch('\t'),
            c if c.is_ascii_alphanumeric() => return Err(format!("unknown escape \\{c}")),
            c => Item::Ch(c),
        })
    }

    fn class(&mut self) -> Result<Node, String> {
        let neg = self.peek() == Some('^');
        if neg {
            self.i += 1;
        }
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let c = self.peek().ok_or("missing ]")?;
            self.i += 1;
            if c == ']' && !first {
                break;
            }
            first = false;
            let item = if c == '\\' { self.escape()? } else { Item::Ch(c) };
            if let Item::Ch(lo) = item
                && self.peek() == Some('-')
                && self.s.get(self.i + 1).is_some_and(|c| *c != ']')
            {
                self.i += 1;
                let hi = self.peek().ok_or("missing ]")?;
                self.i += 1;
                let hi = if hi == '\\' {
                    match self.escape()? {
                        Item::Ch(h) => h,
                        _ => return Err("bad range".into()),
                    }
                } else {
                    hi
                };
                if hi < lo {
                    return Err("bad range".into());
                }
                items.push(Item::Range(lo, hi));
            } else {
                items.push(item);
            }
        }
        Ok(Node::Class { neg, items })
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        self.s[start..self.i].iter().collect::<String>().parse().ok()
    }

    fn quant(&mut self, node: Node) -> Result<Node, String> {
        let (min, max) = match self.peek() {
            Some('*') => (0, u32::MAX),
            Some('+') => (1, u32::MAX),
            Some('?') => (0, 1),
            Some('{') => {
                let save = self.i;
                self.i += 1;
                let Some(min) = self.number() else {
                    // A literal `{`.
                    self.i = save;
                    return Ok(node);
                };
                let max = if self.peek() == Some(',') {
                    self.i += 1;
                    self.number().unwrap_or(u32::MAX)
                } else {
                    min
                };
                if self.peek() != Some('}') || max < min || min > 1000 {
                    return Err("bad {m,n}".into());
                }
                (min, max)
            }
            _ => return Ok(node),
        };
        self.i += 1;
        let greedy = if self.peek() == Some('?') {
            self.i += 1;
            false
        } else {
            true
        };
        if matches!(node, Node::Start | Node::End) {
            return Err("nothing to repeat".into());
        }
        Ok(Node::Repeat { node: Box::new(node), min, max, greedy })
    }
}

struct Matcher<'a> {
    t: &'a [char],
    steps: Cell<u32>,
}

impl Matcher<'_> {
    fn seq(&self, nodes: &[Node], pos: usize, k: &mut dyn FnMut(usize) -> bool) -> bool {
        match nodes.split_first() {
            None => k(pos),
            Some((n, rest)) => self.node(n, pos, &mut |p| self.seq(rest, p, k)),
        }
    }

    fn node(&self, n: &Node, pos: usize, k: &mut dyn FnMut(usize) -> bool) -> bool {
        self.steps.set(self.steps.get() + 1);
        if self.steps.get() > STEPS {
            return false;
        }
        let one = |ok: bool, k: &mut dyn FnMut(usize) -> bool| ok && k(pos + 1);
        let c = self.t.get(pos).copied();
        match n {
            Node::Ch(x) => one(c == Some(*x), k),
            Node::Any => one(c.is_some_and(|c| c != '\n'), k),
            Node::Class { neg, items } => one(c.is_some_and(|c| items.iter().any(|i| item_has(i, c)) != *neg), k),
            Node::Start => pos == 0 && k(pos),
            Node::End => pos == self.t.len() && k(pos),
            Node::Group(alts) => alts.iter().any(|s| self.seq(s, pos, k)),
            Node::Repeat { node, min, max, greedy } => self.rep(node, *min, *max, *greedy, pos, 0, k),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rep(&self, n: &Node, min: u32, max: u32, greedy: bool, pos: usize, count: u32, k: &mut dyn FnMut(usize) -> bool) -> bool {
        if count < min {
            return self.node(n, pos, &mut |p| self.rep(n, min, max, greedy, p, count + 1, k));
        }
        let more = |k: &mut dyn FnMut(usize) -> bool| count < max && self.node(n, pos, &mut |p| p != pos && self.rep(n, min, max, greedy, p, count + 1, k));
        // (Either order finds the same answer to "is there a match"; lazy
        // first only tends to fail faster.)
        #[allow(clippy::if_same_then_else)]
        if greedy { more(k) || k(pos) } else { k(pos) || more(k) }
    }
}

fn item_has(i: &Item, c: char) -> bool {
    match *i {
        Item::Ch(x) => c == x,
        Item::Range(lo, hi) => (lo..=hi).contains(&c),
        Item::Digit(y) => c.is_ascii_digit() == y,
        Item::Word(y) => (c.is_alphanumeric() || c == '_') == y,
        Item::Space(y) => c.is_whitespace() == y,
    }
}

#[cfg(test)]
mod tests {
    use super::Regex;

    fn m(p: &str, t: &str) -> bool {
        Regex::new(p).unwrap().is_match(t)
    }

    #[test]
    fn matches_like_a_regex() {
        assert!(m(r"^https://(www\.)?github\.com/acme/", "https://github.com/Acme/x"));
        assert!(!m(r"^https://(www\.)?github\.com/acme/", "https://gitlab.com/acme/x"));
        assert!(m(r"jira|confluence", "https://x.atlassian.net/confluence/a"));
        assert!(m(r"/issues/\d+$", "https://a/b/issues/123"));
        assert!(!m(r"/issues/\d+$", "https://a/b/issues/12a"));
        assert!(m(r"^[a-z]+://[^/]*\.corp\.example\.com(:\d{2,5})?/", "https://intra.corp.example.com:8443/x"));
        assert!(m(r"a.*?b", "xxaYYb"));
        assert!(m(r"(?i)HELLO", "say hello"));
        assert!(m(r"^(a+)+$", "aaaaaaaaaaaaaaaaaaaaaaaaa"));
        assert!(!m(r"^(a+)+$", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab")); // gives up, no hang
        assert!(m(r"x{2}", "axxb") && !m(r"^x{3}$", "xx"));
        for bad in ["(", "a)", "[a", "*a", r"\q", "a{3,1}"] {
            assert!(Regex::new(bad).is_err(), "{bad}");
        }
    }
}
