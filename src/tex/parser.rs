//! A bounded math-mode reader, not a TeX interpreter. There is no expansion,
//! file access or executable command: an unknown construct rejects the formula.
mod symbols;
use symbols::{delimiter, symbol};

const MAX_CHARS: usize = 1024;
const MAX_NODES: usize = 512;
const MAX_DEPTH: usize = 16;
const MAX_CELLS: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    Normal,
    Italic,
    Bold,
    Operator,
    Large,
}

#[derive(Debug)]
pub(super) enum Node {
    Row(Vec<Node>),
    Text(String, Style),
    Space(f32),
    Fraction(Box<Node>, Box<Node>),
    Root(Option<Box<Node>>, Box<Node>),
    Scripts {
        base: Box<Node>,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
        limits: bool,
    },
    Delimited(String, Box<Node>, String),
    Accent(String, Box<Node>),
    Matrix(Vec<Vec<Node>>),
}

/// Input excludes the surrounding math delimiters. Never return a partial tree.
pub(super) fn parse(source: &str) -> Option<Node> {
    if source.len() > 4 * MAX_CHARS
        || source.chars().count() > MAX_CHARS
        || source.chars().any(|c| c.is_control() && !c.is_whitespace())
    {
        return None;
    }
    let mut parser = Parser {
        rest: source,
        budget: MAX_NODES,
    };
    let result = parser.row(None, 0, false)?;
    parser.rest.is_empty().then_some(result)
}

struct Parser<'a> {
    rest: &'a str,
    budget: usize,
}

impl<'a> Parser<'a> {
    fn charge(&mut self) -> Option<()> {
        self.budget = self.budget.checked_sub(1)?;
        Some(())
    }

    fn skip(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn eat(&mut self, token: &str) -> bool {
        if let Some(rest) = self.rest.strip_prefix(token) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.rest.chars().next()?;
        self.rest = &self.rest[ch.len_utf8()..];
        Some(ch)
    }

    // The backslash has already been consumed. A command is a word or one
    // nonletter (including a multibyte escaped character).
    fn command(&mut self) -> Option<&'a str> {
        let start = self.rest;
        if self.next()?.is_ascii_alphabetic() {
            self.rest = self
                .rest
                .trim_start_matches(|c: char| c.is_ascii_alphabetic());
        }
        Some(&start[..start.len() - self.rest.len()])
    }

    fn row(&mut self, style: Option<Style>, depth: usize, index: bool) -> Option<Node> {
        let mut row = Vec::new();
        loop {
            self.skip();
            if self.rest.is_empty()
                || self.rest.starts_with(['}', '&'])
                || (index && self.rest.starts_with(']'))
                || self.rest.starts_with(r"\\")
                || self.rest.starts_with(r"\end{")
                || self.rest.strip_prefix(r"\right").is_some_and(|tail| {
                    // Don't consume \rightarrow and \rightleftharpoons.
                    !tail.starts_with(|c: char| c.is_ascii_alphabetic())
                })
            {
                break;
            }
            let atom = self.atom(style, depth)?;
            let item = self.scripts(atom, style, depth)?;
            // Join only after processing scripts: in ab^2 the exponent binds to b.
            if let (Some(Node::Text(prev, a)), Node::Text(next, b)) = (row.last_mut(), &item)
                && a == b
                && !matches!(b, Style::Operator | Style::Large)
            {
                prev.push_str(next);
            } else {
                row.push(item);
            }
        }
        if row.len() <= 1 {
            return row.pop();
        }
        self.charge()?;
        Some(Node::Row(row))
    }

    fn scripts(&mut self, base: Node, style: Option<Style>, depth: usize) -> Option<Node> {
        self.skip();
        let mut limits = matches!(&base, Node::Text(s, Style::Large) if !s.starts_with(['∫', '∬', '∭', '∮', '∯', '∰']))
            || matches!(&base, Node::Text(s, Style::Operator) if matches!(s.as_str(),
                "lim" | "lim inf" | "lim sup" | "min" | "max" | "sup" | "inf" | "arg min" | "arg max"));
        if self.rest.starts_with(r"\limits") || self.rest.starts_with(r"\nolimits") {
            if !matches!(&base, Node::Text(_, Style::Large | Style::Operator)) {
                return None;
            }
            self.next()?;
            limits = match self.command()? {
                "limits" => true,
                "nolimits" => false,
                _ => return None,
            };
        }
        let (mut sup, mut sub) = (None, None);
        loop {
            self.skip();
            if sup.is_none() && self.eat("^") {
                sup = Some(Box::new(self.atom(style, depth + 1)?));
            } else if sub.is_none() && self.eat("_") {
                sub = Some(Box::new(self.atom(style, depth + 1)?));
            } else if self.rest.starts_with('\'') && sup.is_none() {
                self.charge()?;
                let n = self.rest.len();
                self.rest = self.rest.trim_start_matches('\'');
                sup = Some(Box::new(Node::Text(
                    "′".repeat(n - self.rest.len()),
                    Style::Normal,
                )));
            } else {
                break;
            }
        }
        if sup.is_none() && sub.is_none() {
            return Some(base);
        }
        self.charge()?;
        Some(Node::Scripts {
            base: Box::new(base),
            sup,
            sub,
            limits,
        })
    }

    fn atom(&mut self, style: Option<Style>, depth: usize) -> Option<Node> {
        if depth >= MAX_DEPTH {
            return None;
        }
        self.charge()?;
        self.skip();
        let ch = self.next()?;
        match ch {
            '{' => {
                let node = self.row(style, depth + 1, false)?;
                self.eat("}").then_some(node)
            }
            '\\' => {
                let command = self.command()?;
                self.control(command, style, depth + 1)
            }
            '}' | '&' | '$' | '%' | '#' | '^' | '_' | '\'' => None,
            '~' => Some(Node::Space(0.333)),
            _ => {
                let font = match ch {
                    '+' | '-' | '−' | '=' | '<' | '>' | '*' | '×' | '÷' | '±' | '≤' | '≥' | '≠'
                    | '→' => Style::Operator,
                    '∑' | '∫' | '∬' | '∭' | '∮' | '∏' | '∐' | '⋃' | '⋂' => {
                        Style::Large
                    }
                    _ if ch.is_ascii_alphabetic() || ('α'..='ω').contains(&ch) => {
                        style.unwrap_or(Style::Italic)
                    }
                    _ => style.unwrap_or(Style::Normal),
                };
                let ch = if ch == '-' { '−' } else { ch };
                Some(Node::Text(ch.to_string(), font))
            }
        }
    }

    fn control(&mut self, cmd: &str, style: Option<Style>, depth: usize) -> Option<Node> {
        let arg = |p: &mut Self| p.atom(style, depth).map(Box::new);
        Some(match cmd {
            "frac" | "dfrac" | "tfrac" => Node::Fraction(arg(self)?, arg(self)?),
            "binom" | "dbinom" | "tbinom" => {
                self.charge()?;
                let column = Node::Matrix(vec![
                    vec![self.atom(style, depth)?],
                    vec![self.atom(style, depth)?],
                ]);
                Node::Delimited("(".into(), Box::new(column), ")".into())
            }
            "sqrt" => {
                self.skip();
                let index = if self.eat("[") {
                    let index = self.row(style, depth, true)?;
                    if !self.eat("]") {
                        return None;
                    }
                    Some(Box::new(index))
                } else {
                    None
                };
                Node::Root(index, arg(self)?)
            }
            "left" => {
                let left = self.fence()?;
                let inner = self.row(style, depth, false)?;
                if !self.eat(r"\right") {
                    return None;
                }
                Node::Delimited(left, Box::new(inner), self.fence()?)
            }
            "begin" => return self.matrix(style, depth),
            "text" | "textrm" | "mbox" | "textit" | "textbf" | "operatorname" => {
                let font = match cmd {
                    "textit" => Style::Italic,
                    "textbf" => Style::Bold,
                    "operatorname" => Style::Operator,
                    _ => Style::Normal,
                };
                Node::Text(self.literal()?, font)
            }
            "mathrm" | "mathsf" | "mathit" | "mathbf" | "boldsymbol" | "bm" => {
                let font = match cmd {
                    "mathrm" | "mathsf" => Style::Normal,
                    "mathit" => Style::Italic,
                    _ => Style::Bold,
                };
                return self.atom(Some(font), depth);
            }
            "mathbb" => {
                let text = self
                    .literal()?
                    .chars()
                    .map(symbols::blackboard)
                    .collect::<Option<String>>()?;
                Node::Text(text, Style::Normal)
            }
            "bar" | "overline" | "underline" | "vec" | "hat" | "widehat" | "dot" | "ddot"
            | "tilde" | "widetilde" | "overrightarrow" | "overleftarrow" | "check" | "breve" => {
                Node::Accent(cmd.trim_start_matches("wide").into(), arg(self)?)
            }
            "overset" | "stackrel" | "underset" => {
                let annotation = Some(arg(self)?);
                let (sup, sub) = if cmd == "underset" {
                    (None, annotation)
                } else {
                    (annotation, None)
                };
                Node::Scripts {
                    base: arg(self)?,
                    sup,
                    sub,
                    limits: true,
                }
            }
            "," | "thinspace" => Node::Space(3. / 18.),
            ":" | ">" | "medspace" => Node::Space(4. / 18.),
            ";" | "thickspace" => Node::Space(5. / 18.),
            "!" | "negthinspace" => Node::Space(-3. / 18.),
            " " | "space" => Node::Space(0.333),
            "enspace" | "enskip" => Node::Space(0.5),
            "quad" => Node::Space(1.),
            "qquad" => Node::Space(2.),
            _ => {
                let (text, font) = symbol(cmd)?;
                let font = if matches!(font, Style::Italic | Style::Normal) {
                    style.unwrap_or(font)
                } else {
                    font
                };
                Node::Text(text.into(), font)
            }
        })
    }

    fn fence(&mut self) -> Option<String> {
        self.skip();
        let ch = self.next()?;
        match ch {
            '\\' => Some(delimiter(self.command()?)?.into()),
            '.' => Some(String::new()),
            '(' | ')' | '[' | ']' | '|' | '/' | '<' | '>' | '⟨' | '⟩' | '‖' => {
                Some(ch.to_string())
            }
            _ => None,
        }
    }

    fn literal(&mut self) -> Option<String> {
        self.skip();
        if !self.eat("{") {
            return None;
        }
        let mut text = String::new();
        let mut nested = 0;
        loop {
            match self.next()? {
                '}' if nested == 0 => return (!text.is_empty()).then_some(text),
                '}' => nested -= 1,
                '{' if nested < MAX_DEPTH => nested += 1,
                '{' | '$' | '#' | '%' | '&' => return None,
                '\\' => text.push_str(match self.command()? {
                    s @ ("{" | "}" | "$" | "#" | "%" | "_" | "&" | " ") => s,
                    "textbackslash" | "backslash" => "\\",
                    _ => return None,
                }),
                ch => text.push(ch),
            }
        }
    }

    fn matrix(&mut self, style: Option<Style>, depth: usize) -> Option<Node> {
        self.skip();
        let env = self.rest.strip_prefix('{')?.split_once('}')?;
        let (left, right) = match env.0 {
            "matrix" | "smallmatrix" | "aligned" => ("", ""),
            "bmatrix" => ("[", "]"),
            "pmatrix" => ("(", ")"),
            "Bmatrix" => ("{", "}"),
            "vmatrix" => ("|", "|"),
            "Vmatrix" => ("‖", "‖"),
            "cases" => ("{", ""),
            _ => return None,
        };
        self.rest = env.1;
        let mut rows = Vec::new();
        let mut cols = 0;
        loop {
            let mut cells = Vec::new();
            loop {
                let cell = self.row(style, depth, false)?;
                cells.push(cell);
                if cells.len() > 16 || !self.eat("&") {
                    break;
                }
            }
            cols = cols.max(cells.len());
            rows.push(cells);
            if cols > 16 || rows.len() > 24 || cols * rows.len() > MAX_CELLS {
                return None;
            }
            if !self.eat(r"\\") {
                break;
            }
            self.skip();
            if self.rest.starts_with(r"\end{") {
                break;
            }
        }
        if !self.eat(r"\end{") || !self.eat(env.0) || !self.eat("}") {
            return None;
        }
        for row in &mut rows {
            while row.len() < cols {
                self.charge()?;
                row.push(Node::Space(0.));
            }
        }
        let matrix = Node::Matrix(rows);
        if left.is_empty() {
            return Some(matrix);
        }
        self.charge()?;
        Some(Node::Delimited(left.into(), Box::new(matrix), right.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(source: &str) -> Node {
        parse(source).unwrap_or_else(|| panic!("failed to parse {source}"))
    }

    #[test]
    fn nested_fractions_bind_scripts_to_the_last_atom() {
        let Node::Fraction(num, den) = parsed(r"\dfrac{ab_i^{n+1}}{\sqrt[3]{1+x}}") else {
            panic!();
        };
        let Node::Row(row) = *num else { panic!() };
        assert_eq!(row.len(), 2);
        let Node::Scripts {
            base,
            sub: Some(sub),
            sup: Some(sup),
            limits: false,
        } = &row[1]
        else {
            panic!();
        };
        assert!(matches!(&**base, Node::Text(b, Style::Italic) if b == "b"));
        assert!(matches!(&**sub, Node::Text(i, Style::Italic) if i == "i"));
        assert!(matches!(&**sup, Node::Row(parts) if parts.len() == 3));
        assert!(matches!(*den, Node::Root(Some(_), _)));
        assert!(matches!(parsed(r"\tfrac12"), Node::Fraction(_, _)));
        assert!(matches!(
            parsed(r"f''_n"),
            Node::Scripts {
                sup: Some(_),
                sub: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn limits_and_integral_positions() {
        for (source, above) in [
            (r"\sum_{i=0}^n", true),
            (r"\prod^n_{k=1}", true),
            (r"\lim_{n\to\infty}", true),
            (r"\int_a^b", false),
            (r"\int\limits_0^1", true),
            (r"\sum\nolimits_{k=0}^n", false),
            (r"\sin^2", false),
        ] {
            let Node::Scripts { limits, .. } = parsed(source) else {
                panic!("{source}")
            };
            assert_eq!(limits, above, "{source}");
        }
    }

    #[test]
    fn delimiters_matrices_and_binomials() {
        for (source, l, r, rows, cols) in [
            (r"\binom{n}{k}", "(", ")", 2, 1),
            (r"\begin{bmatrix}1&2\\3&4\end{bmatrix}", "[", "]", 2, 2),
            (
                r"\begin{pmatrix}x^2\\ \alpha\\ \end{pmatrix}",
                "(",
                ")",
                2,
                1,
            ),
            (
                r"\begin{cases} x & x\ge0 \\ -x & x<0 \end{cases}",
                "{",
                "",
                2,
                2,
            ),
            (
                r"\left\langle\begin{matrix}a&b\end{matrix}\right\rangle",
                "⟨",
                "⟩",
                1,
                2,
            ),
        ] {
            let Node::Delimited(left, body, right) = parsed(source) else {
                panic!("{source}")
            };
            assert_eq!((left.as_str(), right.as_str()), (l, r));
            let Node::Matrix(matrix) = *body else {
                panic!("{source}")
            };
            assert_eq!(matrix.len(), rows);
            assert!(matrix.iter().all(|row| row.len() == cols));
        }
        assert!(matches!(
            parsed(r"\left.\frac{x}{y}\right|_0^1"),
            Node::Scripts { .. }
        ));
        parsed(r"\left(x\rightarrow y\right)");
    }

    #[test]
    fn text_accents_styles_and_symbols() {
        assert!(
            matches!(parsed(r"\text{单价 50\% \& 税}"), Node::Text(s, Style::Normal) if s == "单价 50% & 税")
        );
        assert!(matches!(parsed(r"\mathrm{kg}"), Node::Text(s, Style::Normal) if s == "kg"));
        assert!(matches!(parsed(r"\mathbf{AB}"), Node::Text(s, Style::Bold) if s == "AB"));
        assert!(matches!(parsed(r"\alpha"), Node::Text(s, Style::Italic) if s == "α"));
        assert!(matches!(parsed(r"\mathbb{R}"), Node::Text(s, Style::Normal) if s == "ℝ"));
        assert!(matches!(parsed(r"\widehat{AB}"), Node::Accent(s, _) if s == "hat"));
        assert!(matches!(parsed(r"\!"), Node::Space(w) if w < 0.));
        parsed(r"\forall x\in\mathbb{R},\quad\sin^2 x+\cos^2 x=1");
        parsed(r"\vec v\cdot\vec u=\lVert v\rVert\lVert u\rVert\cos\theta");
        parsed(r"X\subseteq A\cup B\Rightarrow X\setminus A\subseteq B");
    }

    #[test]
    fn malformed_or_oversized_input_never_returns_a_partial_formula() {
        for source in [
            "",
            "  ",
            "}",
            "{x",
            "a&b",
            "x^",
            "x^2^3",
            "x_k_i",
            "_x",
            "x#",
            r"\frac{1}",
            r"\sqrt[2{a}",
            r"\sqrt[]{a}",
            r"\left(x",
            r"x\right)",
            r"\left(a\right",
            r"\begin{matrix}a\end{pmatrix}",
            r"\begin{cases}x&",
            r"\begin{unknown}x\end{unknown}",
            r"\unknown{y}",
            r"\text{中\input{a}}",
            r"\input{file}",
            r"\def\a{a}",
            r"\write18{echo}",
            r"\includegraphics{image}",
        ] {
            assert!(parse(source).is_none(), "{source}");
        }
        assert!(parse(&format!(r"\text{{{}}}", "测".repeat(MAX_CHARS))).is_none());
        assert!(parse(&"x".repeat(MAX_NODES + 1)).is_none());
        assert!(parse(&format!("{}x", r"\sqrt".repeat(MAX_DEPTH))).is_none());
        assert!(
            parse(&format!(
                r"\begin{{matrix}}{}1\end{{matrix}}",
                "1&".repeat(16)
            ))
            .is_none()
        );
    }
}
