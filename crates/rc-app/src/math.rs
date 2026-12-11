//! M3 增补 1 · 轻量离线 LaTeX 数学公式解析与 egui 自绘预览器。
//!
//! - 支持卡片正文混合 `$…$` 行内公式与 `$$…$$` 独立公式，以及判据数学关系栏直接写表达式。
//! - 首版支持：上下标（`_` / `^`）、希腊字母与常见数学符号、分式（`\frac{a}{b}`）、根号（`\sqrt{x}` / `\sqrt[n]{x}`）与求和/求积（`\sum_{i=1}^{N}` / `\prod`）。
//! - 公式未写完（缺括号、缺闭合 `$` 等）时容错渲染局部预览并标记 `incomplete = true`，绝不报错阻塞保存。

use crate::theme::{self, Palette};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Painter, Pos2, Rect, Stroke, Ui};

#[derive(Debug, Clone, PartialEq)]
pub enum MathNode {
    Text(String),
    Symbol(String),
    Group(Vec<MathNode>),
    Frac {
        num: Vec<MathNode>,
        den: Vec<MathNode>,
    },
    Sqrt {
        index: Option<Vec<MathNode>>,
        body: Vec<MathNode>,
    },
    BigOp {
        op: String,
        sub: Option<Vec<MathNode>>,
        sup: Option<Vec<MathNode>>,
    },
    Script {
        base: Box<MathNode>,
        sub: Option<Vec<MathNode>>,
        sup: Option<Vec<MathNode>>,
    },
}

#[derive(Debug, Clone)]
pub struct ParsedMath {
    pub nodes: Vec<MathNode>,
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TextSegment {
    Plain(String),
    InlineMath(String, bool),  // (raw_latex, unclosed)
    DisplayMath(String, bool), // (raw_latex, unclosed)
}

/// 将包含 `$…$` 和 `$$…$$` 的文本拆分为普通文本与公式片段（容错未闭合 `$`）。
pub fn split_math_segments(input: &str) -> Vec<TextSegment> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    let mut plain_start = 0;

    while i < n {
        if bytes[i] == b'\\' && i + 1 < n && bytes[i + 1] == b'$' {
            i += 2;
            continue;
        }
        if bytes[i] == b'$' {
            if i > plain_start {
                out.push(TextSegment::Plain(input[plain_start..i].to_owned()));
            }
            let is_display = i + 1 < n && bytes[i + 1] == b'$';
            let delim_len = if is_display { 2 } else { 1 };
            let start = i + delim_len;
            let mut j = start;
            let mut closed = false;
            while j < n {
                if bytes[j] == b'\\' && j + 1 < n && bytes[j + 1] == b'$' {
                    j += 2;
                    continue;
                }
                if is_display {
                    if j + 1 < n && bytes[j] == b'$' && bytes[j + 1] == b'$' {
                        closed = true;
                        break;
                    }
                } else if bytes[j] == b'$' {
                    closed = true;
                    break;
                }
                j += 1;
            }
            let raw = input[start..j].to_owned();
            if is_display {
                out.push(TextSegment::DisplayMath(raw, !closed));
            } else {
                out.push(TextSegment::InlineMath(raw, !closed));
            }
            i = if closed { j + delim_len } else { n };
            plain_start = i;
        } else {
            i += 1;
        }
    }
    if plain_start < n {
        out.push(TextSegment::Plain(input[plain_start..n].to_owned()));
    }
    out
}

pub fn contains_math(input: &str) -> bool {
    input.contains('$')
        || input.contains("\\frac")
        || input.contains("\\sum")
        || input.contains("\\sqrt")
        || input.contains("\\alpha")
        || input.contains("\\beta")
        || input.contains("\\gamma")
        || input.contains("\\delta")
        || input.contains("\\Delta")
        || input.contains("\\sigma")
        || input.contains("\\lambda")
        || input.contains("\\theta")
}

/// 解析单个 LaTeX 数学表达式为 AST，容错不完整输入。
pub fn parse_latex(input: &str) -> ParsedMath {
    let chars: Vec<char> = input.chars().collect();
    let mut p = Parser {
        chars: &chars,
        pos: 0,
        incomplete: false,
    };
    let nodes = p.parse_seq(None);
    ParsedMath {
        nodes,
        incomplete: p.incomplete,
    }
}

struct Parser<'a> {
    chars: &'a [char],
    pos: usize,
    incomplete: bool,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn parse_seq(&mut self, stop: Option<char>) -> Vec<MathNode> {
        let mut nodes = Vec::new();
        while let Some(c) = self.peek() {
            if Some(c) == stop {
                self.pos += 1;
                return nodes;
            }
            if c.is_whitespace() {
                self.pos += 1;
                continue;
            }
            if c == '}' && stop.is_none() {
                self.incomplete = true;
                self.pos += 1;
                continue;
            }
            if let Some(atom) = self.parse_atom_with_scripts() {
                nodes.push(atom);
            }
        }
        if stop.is_some() {
            self.incomplete = true;
        }
        nodes
    }

    fn parse_atom_with_scripts(&mut self) -> Option<MathNode> {
        let mut base = self.parse_atom()?;
        let mut sub: Option<Vec<MathNode>> = None;
        let mut sup: Option<Vec<MathNode>> = None;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('_') => {
                    self.pos += 1;
                    sub = Some(self.parse_arg());
                }
                Some('^') => {
                    self.pos += 1;
                    sup = Some(self.parse_arg());
                }
                _ => break,
            }
        }
        if sub.is_some() || sup.is_some() {
            if let MathNode::BigOp {
                op,
                sub: old_sub,
                sup: old_sup,
            } = base
            {
                base = MathNode::BigOp {
                    op,
                    sub: sub.or(old_sub),
                    sup: sup.or(old_sup),
                };
            } else {
                base = MathNode::Script {
                    base: Box::new(base),
                    sub,
                    sup,
                };
            }
        }
        Some(base)
    }

    fn parse_arg(&mut self) -> Vec<MathNode> {
        self.skip_ws();
        match self.peek() {
            Some('{') => {
                self.pos += 1;
                self.parse_seq(Some('}'))
            }
            Some(_) => self.parse_atom().into_iter().collect(),
            None => {
                self.incomplete = true;
                vec![]
            }
        }
    }

    fn parse_atom(&mut self) -> Option<MathNode> {
        self.skip_ws();
        let c = self.peek()?;
        match c {
            '{' => {
                self.pos += 1;
                Some(MathNode::Group(self.parse_seq(Some('}'))))
            }
            '\\' => {
                self.pos += 1;
                let mut cmd = String::new();
                while let Some(ch) = self.peek() {
                    if ch.is_ascii_alphabetic() {
                        cmd.push(ch);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                if cmd.is_empty() {
                    if let Some(esc) = self.next() {
                        return Some(MathNode::Symbol(esc.to_string()));
                    }
                    self.incomplete = true;
                    return Some(MathNode::Text("\\".into()));
                }
                match cmd.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let num = self.parse_arg();
                        let den = self.parse_arg();
                        Some(MathNode::Frac { num, den })
                    }
                    "sqrt" => {
                        self.skip_ws();
                        let index = if self.peek() == Some('[') {
                            self.pos += 1;
                            Some(self.parse_seq(Some(']')))
                        } else {
                            None
                        };
                        let body = self.parse_arg();
                        Some(MathNode::Sqrt { index, body })
                    }
                    "sum" => Some(MathNode::BigOp {
                        op: "∑".into(),
                        sub: None,
                        sup: None,
                    }),
                    "prod" => Some(MathNode::BigOp {
                        op: "∏".into(),
                        sub: None,
                        sup: None,
                    }),
                    "int" => Some(MathNode::BigOp {
                        op: "∫".into(),
                        sub: None,
                        sup: None,
                    }),
                    "left" | "right" => {
                        self.skip_ws();
                        if let Some(d) = self.next() {
                            if d == '.' {
                                Some(MathNode::Text(String::new()))
                            } else {
                                Some(MathNode::Symbol(d.to_string()))
                            }
                        } else {
                            None
                        }
                    }
                    "text" | "mathrm" | "mathbf" | "operatorname" => {
                        let inner = self.parse_arg();
                        Some(MathNode::Group(inner))
                    }
                    _ => {
                        if let Some(sym) = lookup_symbol(&cmd) {
                            Some(MathNode::Symbol(sym.to_owned()))
                        } else {
                            // 未知函数名（如 \cos, \log, \min, \max）或未输入完的命令
                            if matches!(
                                cmd.as_str(),
                                "cos" | "sin" | "tan" | "log" | "ln" | "exp" | "min" | "max" | "arg" | "softmax"
                            ) {
                                Some(MathNode::Text(cmd))
                            } else {
                                self.incomplete = true;
                                Some(MathNode::Text(format!("\\{cmd}")))
                            }
                        }
                    }
                }
            }
            '+' | '-' | '=' | '<' | '>' | ',' | ';' | ':' => {
                self.pos += 1;
                let s = match c {
                    '-' => " − ",
                    '+' => " + ",
                    '=' => " = ",
                    '<' => " < ",
                    '>' => " > ",
                    ',' => ", ",
                    _ => return Some(MathNode::Symbol(c.to_string())),
                };
                Some(MathNode::Symbol(s.into()))
            }
            _ => {
                self.pos += 1;
                Some(MathNode::Text(c.to_string()))
            }
        }
    }
}

fn lookup_symbol(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        // 小写希腊字母
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        // 大写希腊字母
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        // 运算与关系符
        "cdot" => " · ",
        "times" => " × ",
        "div" => " ÷ ",
        "pm" => " ± ",
        "mp" => " ∓ ",
        "le" | "leq" => " ≤ ",
        "ge" | "geq" => " ≥ ",
        "ne" | "neq" => " ≠ ",
        "approx" => " ≈ ",
        "equiv" => " ≡ ",
        "propto" => " ∝ ",
        "sim" => " ∼ ",
        "in" => " ∈ ",
        "notin" => " ∉ ",
        "subset" => " ⊂ ",
        "subseteq" => " ⊆ ",
        "cup" => " ∪ ",
        "cap" => " ∩ ",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "forall" => "∀",
        "exists" => "∃",
        "to" | "rightarrow" => " → ",
        "leftarrow" => " ← ",
        "Rightarrow" => " ⇒ ",
        "leftrightarrow" => " ↔ ",
        "ldots" | "dots" => "…",
        "cdots" => "⋯",
        "quad" => "  ",
        _ => return None,
    })
}

/// 布局盒尺寸（相对基线：ascent 向上、descent 向下）。
#[derive(Debug, Clone, Copy)]
pub struct BoxMetrics {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl BoxMetrics {
    pub fn height(self) -> f32 {
        self.ascent + self.descent
    }
}

fn measure_text(painter: &Painter, text: &str, size: f32) -> BoxMetrics {
    if text.is_empty() {
        return BoxMetrics {
            width: 0.0,
            ascent: size * 0.72,
            descent: size * 0.28,
        };
    }
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE);
    let h = galley.size().y.max(size);
    BoxMetrics {
        width: galley.size().x,
        ascent: h * 0.74,
        descent: h * 0.26,
    }
}

pub fn measure_seq(painter: &Painter, nodes: &[MathNode], size: f32, display: bool) -> BoxMetrics {
    if nodes.is_empty() {
        return BoxMetrics {
            width: size * 0.4,
            ascent: size * 0.72,
            descent: size * 0.28,
        };
    }
    let mut width = 0.0f32;
    let mut ascent = size * 0.72;
    let mut descent = size * 0.28;
    for (idx, n) in nodes.iter().enumerate() {
        let m = measure_node(painter, n, size, display);
        if idx > 0 {
            width += size * 0.06;
        }
        width += m.width;
        ascent = ascent.max(m.ascent);
        descent = descent.max(m.descent);
    }
    BoxMetrics {
        width,
        ascent,
        descent,
    }
}

fn measure_node(painter: &Painter, node: &MathNode, size: f32, display: bool) -> BoxMetrics {
    match node {
        MathNode::Text(s) | MathNode::Symbol(s) => measure_text(painter, s, size),
        MathNode::Group(inner) => measure_seq(painter, inner, size, display),
        MathNode::Frac { num, den } => {
            let sub_sz = (size * if display { 0.85 } else { 0.74 }).max(9.0);
            let nm = measure_seq(painter, num, sub_sz, false);
            let dm = measure_seq(painter, den, sub_sz, false);
            let w = nm.width.max(dm.width) + size * 0.36;
            let bar_mid = size * 0.28;
            let gap = size * 0.14;
            BoxMetrics {
                width: w,
                ascent: bar_mid + gap + nm.height(),
                descent: (dm.height() + gap - bar_mid).max(size * 0.35),
            }
        }
        MathNode::Sqrt { index, body } => {
            let bm = measure_seq(painter, body, size, display);
            let hook_w = size * 0.62;
            let idx_w = index
                .as_ref()
                .map(|ix| measure_seq(painter, ix, (size * 0.62).max(8.0), false).width * 0.8)
                .unwrap_or(0.0);
            BoxMetrics {
                width: idx_w + hook_w + bm.width + size * 0.16,
                ascent: bm.ascent + size * 0.24,
                descent: bm.descent + size * 0.06,
            }
        }
        MathNode::BigOp { op, sub, sup } => {
            let op_sz = size * if display { 1.55 } else { 1.25 };
            let lim_sz = (size * 0.66).max(8.5);
            let om = measure_text(painter, op, op_sz);
            let subm = sub.as_ref().map(|s| measure_seq(painter, s, lim_sz, false));
            let supm = sup.as_ref().map(|s| measure_seq(painter, s, lim_sz, false));
            if display {
                let w = om
                    .width
                    .max(subm.map_or(0.0, |m| m.width))
                    .max(supm.map_or(0.0, |m| m.width))
                    + size * 0.24;
                let asc = om.ascent + supm.map_or(0.0, |m| m.height() + size * 0.10);
                let desc = om.descent + subm.map_or(0.0, |m| m.height() + size * 0.10);
                BoxMetrics {
                    width: w,
                    ascent: asc,
                    descent: desc,
                }
            } else {
                let sw = subm
                    .map_or(0.0, |m| m.width)
                    .max(supm.map_or(0.0, |m| m.width));
                BoxMetrics {
                    width: om.width + sw + size * 0.16,
                    ascent: om.ascent.max(supm.map_or(0.0, |m| m.height() + size * 0.35)),
                    descent: om.descent.max(subm.map_or(0.0, |m| m.height() + size * 0.12)),
                }
            }
        }
        MathNode::Script { base, sub, sup } => {
            let bm = measure_node(painter, base, size, display);
            let sc_sz = (size * 0.68).max(8.5);
            let subm = sub.as_ref().map(|s| measure_seq(painter, s, sc_sz, false));
            let supm = sup.as_ref().map(|s| measure_seq(painter, s, sc_sz, false));
            let sw = subm
                .map_or(0.0, |m| m.width)
                .max(supm.map_or(0.0, |m| m.width));
            BoxMetrics {
                width: bm.width + sw + size * 0.04,
                ascent: bm.ascent.max(supm.map_or(0.0, |m| bm.ascent * 0.45 + m.height())),
                descent: bm.descent.max(subm.map_or(0.0, |m| m.descent + size * 0.25)),
            }
        }
    }
}

/// 在 `(x, baseline_y)` 绘制 AST 节点序列，返回消耗宽度。
pub fn paint_seq(
    painter: &Painter,
    nodes: &[MathNode],
    origin: Pos2,
    size: f32,
    display: bool,
    color: Color32,
) -> f32 {
    if nodes.is_empty() {
        // 占位虚框表示未填完的参数位
        let r = Rect::from_min_size(pos2(origin.x, origin.y - size * 0.65), vec2(size * 0.45, size * 0.72));
        painter.rect_stroke(r, 2.0, Stroke::new(1.0, color.gamma_multiply(0.4)), egui::StrokeKind::Inside);
        return size * 0.45;
    }
    let mut x = origin.x;
    for (idx, n) in nodes.iter().enumerate() {
        if idx > 0 {
            x += size * 0.06;
        }
        let m = measure_node(painter, n, size, display);
        paint_node(painter, n, pos2(x, origin.y), size, display, color);
        x += m.width;
    }
    x - origin.x
}

fn paint_node(
    painter: &Painter,
    node: &MathNode,
    origin: Pos2,
    size: f32,
    display: bool,
    color: Color32,
) {
    match node {
        MathNode::Text(s) | MathNode::Symbol(s) => {
            if !s.is_empty() {
                let m = measure_text(painter, s, size);
                painter.text(
                    pos2(origin.x, origin.y - m.ascent),
                    Align2::LEFT_TOP,
                    s,
                    FontId::proportional(size),
                    color,
                );
            }
        }
        MathNode::Group(inner) => {
            paint_seq(painter, inner, origin, size, display, color);
        }
        MathNode::Frac { num, den } => {
            let sub_sz = (size * if display { 0.85 } else { 0.74 }).max(9.0);
            let nm = measure_seq(painter, num, sub_sz, false);
            let dm = measure_seq(painter, den, sub_sz, false);
            let total_w = nm.width.max(dm.width) + size * 0.36;
            let bar_y = origin.y - size * 0.28;
            let gap = size * 0.14;
            painter.line_segment(
                [
                    pos2(origin.x + size * 0.08, bar_y),
                    pos2(origin.x + total_w - size * 0.08, bar_y),
                ],
                Stroke::new((size * 0.075).max(1.0), color),
            );
            let num_x = origin.x + (total_w - nm.width) * 0.5;
            let num_base = bar_y - gap - nm.descent;
            paint_seq(painter, num, pos2(num_x, num_base), sub_sz, false, color);

            let den_x = origin.x + (total_w - dm.width) * 0.5;
            let den_base = bar_y + gap + dm.ascent;
            paint_seq(painter, den, pos2(den_x, den_base), sub_sz, false, color);
        }
        MathNode::Sqrt { index, body } => {
            let bm = measure_seq(painter, body, size, display);
            let idx_sz = (size * 0.62).max(8.0);
            let idx_w = index
                .as_ref()
                .map(|ix| measure_seq(painter, ix, idx_sz, false).width * 0.8)
                .unwrap_or(0.0);
            let hook_w = size * 0.62;
            let top_y = origin.y - bm.ascent - size * 0.16;
            let bot_y = origin.y + bm.descent;
            let x0 = origin.x + idx_w;
            let stroke = Stroke::new((size * 0.08).max(1.1), color);
            // 绘制根号折线与顶横线
            let p1 = pos2(x0, origin.y - bm.ascent * 0.35);
            let p2 = pos2(x0 + hook_w * 0.25, origin.y - bm.ascent * 0.45);
            let p3 = pos2(x0 + hook_w * 0.52, bot_y);
            let p4 = pos2(x0 + hook_w, top_y);
            let p5 = pos2(x0 + hook_w + bm.width + size * 0.10, top_y);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
            painter.line_segment([p3, p4], stroke);
            painter.line_segment([p4, p5], stroke);

            if let Some(ix) = index {
                paint_seq(
                    painter,
                    ix,
                    pos2(origin.x, origin.y - bm.ascent * 0.55),
                    idx_sz,
                    false,
                    color,
                );
            }
            paint_seq(
                painter,
                body,
                pos2(x0 + hook_w + size * 0.04, origin.y),
                size,
                display,
                color,
            );
        }
        MathNode::BigOp { op, sub, sup } => {
            let op_sz = size * if display { 1.55 } else { 1.25 };
            let lim_sz = (size * 0.66).max(8.5);
            let om = measure_text(painter, op, op_sz);
            let subm = sub.as_ref().map(|s| measure_seq(painter, s, lim_sz, false));
            let supm = sup.as_ref().map(|s| measure_seq(painter, s, lim_sz, false));
            if display {
                let total_w = om
                    .width
                    .max(subm.map_or(0.0, |m| m.width))
                    .max(supm.map_or(0.0, |m| m.width))
                    + size * 0.24;
                let op_x = origin.x + (total_w - om.width) * 0.5;
                painter.text(
                    pos2(op_x, origin.y - om.ascent),
                    Align2::LEFT_TOP,
                    op,
                    FontId::proportional(op_sz),
                    color,
                );
                if let (Some(sup_nodes), Some(sm)) = (sup, supm) {
                    let sx = origin.x + (total_w - sm.width) * 0.5;
                    let sy = origin.y - om.ascent - size * 0.08 - sm.descent;
                    paint_seq(painter, sup_nodes, pos2(sx, sy), lim_sz, false, color);
                }
                if let (Some(sub_nodes), Some(sm)) = (sub, subm) {
                    let sx = origin.x + (total_w - sm.width) * 0.5;
                    let sy = origin.y + om.descent + size * 0.08 + sm.ascent;
                    paint_seq(painter, sub_nodes, pos2(sx, sy), lim_sz, false, color);
                }
            } else {
                painter.text(
                    pos2(origin.x, origin.y - om.ascent),
                    Align2::LEFT_TOP,
                    op,
                    FontId::proportional(op_sz),
                    color,
                );
                let sx = origin.x + om.width + size * 0.06;
                if let (Some(sup_nodes), Some(sm)) = (sup, supm) {
                    paint_seq(
                        painter,
                        sup_nodes,
                        pos2(sx, origin.y - size * 0.42 - sm.descent),
                        lim_sz,
                        false,
                        color,
                    );
                }
                if let (Some(sub_nodes), Some(sm)) = (sub, subm) {
                    paint_seq(
                        painter,
                        sub_nodes,
                        pos2(sx, origin.y + size * 0.16 + sm.ascent * 0.65),
                        lim_sz,
                        false,
                        color,
                    );
                }
            }
        }
        MathNode::Script { base, sub, sup } => {
            let bm = measure_node(painter, base, size, display);
            paint_node(painter, base, origin, size, display, color);
            let sc_sz = (size * 0.68).max(8.5);
            let sx = origin.x + bm.width + size * 0.02;
            if let Some(sup_nodes) = sup {
                paint_seq(
                    painter,
                    sup_nodes,
                    pos2(sx, origin.y - bm.ascent * 0.45),
                    sc_sz,
                    false,
                    color,
                );
            }
            if let Some(sub_nodes) = sub {
                paint_seq(
                    painter,
                    sub_nodes,
                    pos2(sx, origin.y + size * 0.24),
                    sc_sz,
                    false,
                    color,
                );
            }
        }
    }
}

/// 在 UI 中直接绘制一个 LaTeX 数学表达式（供判据数学关系栏、卡片编辑预览使用）。
pub fn show_math_preview(ui: &mut Ui, raw_expr: &str, font_size: f32, display: bool) {
    let trimmed = raw_expr.trim();
    if trimmed.is_empty() {
        return;
    }
    // 兼容用户带 $...$ 或 $$...$$ 写法
    let inner = trimmed
        .strip_prefix("$$")
        .and_then(|s| s.strip_suffix("$$"))
        .or_else(|| trimmed.strip_prefix('$').and_then(|s| s.strip_suffix('$')))
        .unwrap_or(trimmed);
    let parsed = parse_latex(inner);
    let palette = Palette::from_ui(ui);

    Frame::new()
        .fill(palette.bg)
        .stroke(Stroke::new(
            1.0,
            if parsed.incomplete {
                palette.warn
            } else {
                palette.line
            },
        ))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            let m = measure_seq(ui.painter(), &parsed.nodes, font_size, display);
            let alloc_w = m.width.max(24.0) + 8.0;
            let alloc_h = m.height().max(font_size * 1.3) + 6.0;
            let (rect, _) = ui.allocate_exact_size(vec2(alloc_w, alloc_h), egui::Sense::hover());
            let base_y = rect.top() + 3.0 + m.ascent;
            paint_seq(
                ui.painter(),
                &parsed.nodes,
                pos2(rect.left() + 4.0, base_y),
                font_size,
                display,
                palette.ink,
            );
            if parsed.incomplete {
                ui.label(
                    egui::RichText::new("公式尚未写完（实时局部预览，仍可直接保存）")
                        .size(theme::CAPTION)
                        .color(palette.warn),
                );
            }
        });
}

/// 渲染含 `$…$` 行内公式与 `$$…$$` 独立公式的富文本块（用于卡片正文预览与展示）。
pub fn show_rich_math_text(ui: &mut Ui, text: &str, font_size: f32) {
    let segs = split_math_segments(text);
    let palette = Palette::from_ui(ui);
    if !segs
        .iter()
        .any(|s| matches!(s, TextSegment::InlineMath(..) | TextSegment::DisplayMath(..)))
    {
        ui.label(theme::text(text, font_size));
        return;
    }

    let mut inline_buf: Vec<&TextSegment> = Vec::new();
    let flush_inline = |ui: &mut Ui, buf: &mut Vec<&TextSegment>| {
        if buf.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for seg in buf.drain(..) {
                match seg {
                    TextSegment::Plain(p) => {
                        if !p.is_empty() {
                            ui.label(theme::text(p, font_size));
                        }
                    }
                    TextSegment::InlineMath(raw, unclosed) => {
                        let parsed = parse_latex(raw);
                        let m = measure_seq(ui.painter(), &parsed.nodes, font_size, false);
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(m.width.max(12.0) + 6.0, m.height().max(font_size * 1.2) + 2.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(rect, 4.0, palette.flow_bg);
                        paint_seq(
                            ui.painter(),
                            &parsed.nodes,
                            pos2(rect.left() + 3.0, rect.top() + 1.0 + m.ascent),
                            font_size,
                            false,
                            palette.ink,
                        );
                        if *unclosed || parsed.incomplete {
                            ui.label(
                                egui::RichText::new("(未闭合)")
                                    .size(theme::CAPTION)
                                    .color(palette.warn),
                            );
                        }
                    }
                    TextSegment::DisplayMath(..) => {}
                }
            }
        });
    };

    for seg in &segs {
        match seg {
            TextSegment::DisplayMath(raw, unclosed) => {
                flush_inline(ui, &mut inline_buf);
                show_math_preview(ui, raw, font_size * 1.15, true);
                if *unclosed {
                    ui.label(
                        egui::RichText::new("独立公式 $$ 尚未闭合，仍可保存")
                            .size(theme::CAPTION)
                            .color(palette.warn),
                    );
                }
            }
            _ => inline_buf.push(seg),
        }
    }
    flush_inline(ui, &mut inline_buf);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mean_summation_criterion_formula_without_error() {
        let parsed = parse_latex(r"\frac{1}{N}\sum_{i=1}^{N} x_i");
        assert!(!parsed.incomplete);
        assert_eq!(parsed.nodes.len(), 3);
        assert!(matches!(parsed.nodes[0], MathNode::Frac { .. }));
        assert!(matches!(
            parsed.nodes[1],
            MathNode::BigOp {
                sub: Some(_),
                sup: Some(_),
                ..
            }
        ));
        assert!(matches!(parsed.nodes[2], MathNode::Script { .. }));
    }

    #[test]
    fn parses_greek_sqrt_and_handles_incomplete_formula_gracefully() {
        let ok = parse_latex(r"\sqrt{\alpha^2 + \beta^2} \le \Delta");
        assert!(!ok.incomplete);
        assert!(matches!(ok.nodes[0], MathNode::Sqrt { .. }));

        let partial = parse_latex(r"\frac{1}{");
        assert!(partial.incomplete);
        assert!(!partial.nodes.is_empty());
    }

    #[test]
    fn splits_inline_and_display_math_segments_including_unclosed() {
        let segs = split_math_segments("均值 $x_i$ 与独立公式 $$\\frac{1}{N}\\sum_{i=1}^{N} x_i$$ 结束");
        assert_eq!(segs.len(), 5);
        assert!(matches!(segs[1], TextSegment::InlineMath(ref s, false) if s == "x_i"));
        assert!(matches!(segs[3], TextSegment::DisplayMath(ref s, false) if s.contains("\\sum")));

        let unclosed = split_math_segments("草稿 $x^2 + ");
        assert!(matches!(unclosed.last(), Some(TextSegment::InlineMath(_, true))));
    }
}
