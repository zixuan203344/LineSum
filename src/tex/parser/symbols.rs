//! Static control words. None of these names is looked up outside the program.
use super::Style;

pub(super) fn delimiter(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "{" | "lbrace" => "{",
        "}" | "rbrace" => "}",
        "lbrack" => "[",
        "rbrack" => "]",
        "lparen" => "(",
        "rparen" => ")",
        "langle" => "⟨",
        "rangle" => "⟩",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "vert" | "lvert" | "rvert" => "|",
        "|" | "Vert" | "lVert" | "rVert" => "‖",
        "backslash" => "\\",
        "uparrow" => "↑",
        "downarrow" => "↓",
        "updownarrow" => "↕",
        "Uparrow" => "⇑",
        "Downarrow" => "⇓",
        "Updownarrow" => "⇕",
        _ => return None,
    })
}

pub(super) fn symbol(cmd: &str) -> Option<(&str, Style)> {
    use Style::*;
    let mut style = Normal;
    let text = match cmd {
        "%" | "$" | "#" | "&" | "_" => cmd,
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "forall" => "∀",
        "exists" => "∃",
        "nexists" => "∄",
        "emptyset" | "varnothing" => "∅",
        "angle" => "∠",
        "measuredangle" => "∡",
        "triangle" => "△",
        "square" | "Box" => "□",
        "degree" => "°",
        "prime" => "′",
        "ldots" | "dots" => "…",
        "cdots" => "⋯",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "ell" => "ℓ",
        "hbar" => "ℏ",
        "Re" => "ℜ",
        "Im" => "ℑ",
        "aleph" => "ℵ",
        "wp" => "℘",
        "imath" => "ı",
        "jmath" => "ȷ",
        "top" => "⊤",
        "bot" => "⊥",
        "neg" | "lnot" => "¬",
        "flat" => "♭",
        "sharp" => "♯",
        "natural" => "♮",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "sinh" | "cosh" | "tanh" | "coth"
        | "sech" | "csch" | "arcsin" | "arccos" | "arctan" | "arccot" | "arcsec" | "arccsc"
        | "log" | "ln" | "lg" | "exp" | "lim" | "sup" | "inf" | "min" | "max" | "det" | "dim"
        | "ker" | "gcd" | "lcm" | "arg" | "deg" | "Pr" | "hom" | "mod" => {
            return Some((cmd, Operator));
        }
        "liminf" => return Some(("lim inf", Operator)),
        "limsup" => return Some(("lim sup", Operator)),
        "argmax" => return Some(("arg max", Operator)),
        "argmin" => return Some(("arg min", Operator)),
        "bmod" => return Some(("mod", Operator)),
        _ => {
            if let Some(ch) = delimiter(cmd) {
                ch
            } else if let Some(ch) = greek(cmd) {
                style = Italic;
                ch
            } else if let Some(ch) = large(cmd) {
                style = Large;
                ch
            } else {
                style = Operator;
                operator(cmd)?
            }
        }
    };
    Some((text, style))
}

fn greek(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "varkappa" => "ϰ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "omicron" => "ο",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "varrho" => "ϱ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        _ => return None,
    })
}

fn large(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "sum" => "∑",
        "prod" => "∏",
        "coprod" => "∐",
        "int" => "∫",
        "iint" => "∬",
        "iiint" => "∭",
        "oint" => "∮",
        "oiint" => "∯",
        "oiiint" => "∰",
        "bigcup" => "⋃",
        "bigcap" => "⋂",
        "bigvee" => "⋁",
        "bigwedge" => "⋀",
        "bigoplus" => "⨁",
        "bigotimes" => "⨂",
        "bigodot" => "⨀",
        "biguplus" => "⨄",
        "bigsqcup" => "⨆",
        _ => return None,
    })
}

fn operator(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "times" => "×",
        "div" => "÷",
        "cdot" => "⋅",
        "pm" => "±",
        "mp" => "∓",
        "circ" => "∘",
        "bullet" => "∙",
        "star" => "⋆",
        "ast" => "∗",
        "diamond" => "⋄",
        "oplus" => "⊕",
        "ominus" => "⊖",
        "otimes" => "⊗",
        "oslash" => "⊘",
        "odot" => "⊙",
        "le" | "leq" | "leqslant" => "≤",
        "ge" | "geq" | "geqslant" => "≥",
        "ne" | "neq" => "≠",
        "lt" => "<",
        "gt" => ">",
        "ll" => "≪",
        "gg" => "≫",
        "sim" => "∼",
        "simeq" => "≃",
        "approx" => "≈",
        "asymp" => "≍",
        "equiv" => "≡",
        "cong" => "≅",
        "propto" => "∝",
        "prec" => "≺",
        "succ" => "≻",
        "preceq" => "⪯",
        "succeq" => "⪰",
        "parallel" => "∥",
        "perp" => "⊥",
        "mid" => "∣",
        "nmid" => "∤",
        "colon" => ":",
        "coloneqq" => "≔",
        "therefore" => "∴",
        "because" => "∵",
        "in" => "∈",
        "notin" => "∉",
        "ni" | "owns" => "∋",
        "subset" => "⊂",
        "supset" => "⊃",
        "subseteq" => "⊆",
        "supseteq" => "⊇",
        "subsetneq" => "⊊",
        "supsetneq" => "⊋",
        "nsubseteq" => "⊈",
        "nsupseteq" => "⊉",
        "cap" => "∩",
        "cup" => "∪",
        "uplus" => "⊎",
        "setminus" | "smallsetminus" => "∖",
        "land" | "wedge" => "∧",
        "lor" | "vee" => "∨",
        "vdash" => "⊢",
        "dashv" => "⊣",
        "models" => "⊨",
        "to" | "rightarrow" => "→",
        "gets" | "leftarrow" => "←",
        "leftrightarrow" => "↔",
        "Rightarrow" | "implies" => "⇒",
        "Leftarrow" | "impliedby" => "⇐",
        "Leftrightarrow" | "iff" => "⇔",
        "mapsto" => "↦",
        "longmapsto" => "⟼",
        "longrightarrow" => "⟶",
        "longleftarrow" => "⟵",
        "longleftrightarrow" => "⟷",
        "Longrightarrow" => "⟹",
        "Longleftarrow" => "⟸",
        "Longleftrightarrow" => "⟺",
        "hookrightarrow" => "↪",
        "hookleftarrow" => "↩",
        "rightleftharpoons" => "⇌",
        "nearrow" => "↗",
        "searrow" => "↘",
        "swarrow" => "↙",
        "nwarrow" => "↖",
        _ => return None,
    })
}

pub(super) fn blackboard(ch: char) -> Option<char> {
    Some(match ch {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        'A'..='Z' => char::from_u32(0x1D538 + ch as u32 - 'A' as u32)?,
        'a'..='z' => char::from_u32(0x1D552 + ch as u32 - 'a' as u32)?,
        '0'..='9' => char::from_u32(0x1D7D8 + ch as u32 - '0' as u32)?,
        _ => return None,
    })
}
