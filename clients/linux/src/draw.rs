//! Freefall `draw` command parser and on-screen drawing store (exact parity with
//! `protocol/freefall-protocol.v1.json` `x-draw` and macOS `Draw.swift`).
//!
//! Supports: `point`, `box`/`highlight`, `circle`, `ellipse`, `line`, `arrow`,
//! `stroke`, `step`, `label`, `card`, `text`, `pen`, `marker`, `erase`, `clear`, `answer`.
//! Enforces protocol limits: max 24 on-screen, max 8 kept, 6 s fade for non-kept,
//! and refuses text that asks the user for a password or verification code.

use std::time::{Duration, Instant};

use freefall_client_core::plan::Mapping;
use serde::{Deserialize, Serialize};

pub const MAX_ON_SCREEN: usize = 24;
pub const MAX_KEPT: usize = 8;
pub const MAX_LABEL: usize = 120;
pub const MAX_CARD: usize = 600;
pub const MAX_ANSWER: usize = 4000;
pub const DEFAULT_LIFE: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DrawShape {
    Point,
    Box,
    Highlight,
    Circle,
    Ellipse,
    Line,
    Arrow,
    Stroke,
    Step,
    Label,
    Card,
    Text,
    Pen,
    Marker,
    Erase,
    Clear,
    Answer,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawItem {
    pub id: String,
    pub shape: DrawShape,
    /// Coordinates in logical screen points (converted from frame pixels via `Mapping`).
    pub points: Vec<[f64; 2]>,
    /// Extra dimensions: `[w, h]` for box/ellipse/highlight, `[radius, 0]` for circle.
    pub size: [f64; 2],
    pub step: Option<u32>,
    pub text: Option<String>,
    /// RGBA 0.0..=1.0
    pub color: [f64; 4],
    pub width: f64,
    pub keep: bool,
    pub straight: bool,
    /// Opacity 0.0..=1.0 (computed from age during render).
    pub alpha: f64,
    #[serde(skip)]
    pub created_at: Option<Instant>,
}

pub fn parse_color(name: &str) -> Option<[f64; 4]> {
    let s = name.trim().to_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 || hex.len() == 8 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = if hex.len() == 8 {
                u8::from_str_radix(&hex[6..8], 16).ok()?.max(0x40)
            } else {
                255
            };
            return Some([
                r as f64 / 255.0,
                g as f64 / 255.0,
                b as f64 / 255.0,
                a as f64 / 255.0,
            ]);
        }
        return None;
    }
    let rgb = match s.as_str() {
        "red" => [0.96, 0.26, 0.21],
        "orange" => [1.00, 0.58, 0.00],
        "yellow" => [1.00, 0.80, 0.00],
        "green" => [0.20, 0.78, 0.35],
        "mint" => [0.00, 0.78, 0.75],
        "teal" => [0.19, 0.69, 0.78],
        "cyan" => [0.20, 0.68, 0.90],
        "blue" => [0.04, 0.52, 1.00],
        "indigo" => [0.35, 0.34, 0.84],
        "purple" => [0.69, 0.32, 0.87],
        "pink" => [1.00, 0.18, 0.33],
        "brown" => [0.64, 0.52, 0.37],
        "gray" | "grey" => [0.56, 0.56, 0.58],
        "white" => [1.00, 1.00, 1.00],
        "black" => [0.10, 0.10, 0.12],
        _ => return None,
    };
    Some([rgb[0], rgb[1], rgb[2], 1.0])
}

fn tokenize(input: &str) -> Result<Vec<String>, String> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && matches!(chars[i], ' ' | '\t' | ',' | '\n' | '\r') {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] == '"' || chars[i] == '\'' {
            let q = chars[i];
            let mut buf = String::new();
            buf.push(q);
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    buf.push(chars[i]);
                    buf.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                buf.push(chars[i]);
                if chars[i] == q {
                    closed = true;
                    i += 1;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err("unclosed quote in draw command".into());
            }
            out.push(buf);
        } else {
            let start = i;
            while i < chars.len() && !matches!(chars[i], ' ' | '\t' | ',' | '\n' | '\r' | '"' | '\'') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        }
    }
    Ok(out)
}

fn unquote(tok: &str) -> String {
    if tok.len() >= 2 && ((tok.starts_with('"') && tok.ends_with('"')) || (tok.starts_with('\'') && tok.ends_with('\'')))
    {
        let inner = &tok[1..tok.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\'') => out.push('\''),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out
    } else {
        tok.to_string()
    }
}

/// Mirror of `draw._ASKS_SECRET`: refuse overlay text that asks the user for a password/OTP.
pub fn asks_for_secret(text: &str) -> bool {
    let low = text.to_lowercase();
    let verbs = [
        "enter", "type", "give", "send", "share", "tell", "provide", "paste", "input", "write", "confirm", "submit",
        "say", "digite", "informe", "envie",
    ];
    let secrets = [
        "password",
        "passcode",
        "passphrase",
        "2fa code",
        "verification code",
        "security code",
        "one-time code",
        "senha",
    ];
    verbs.iter().any(|v| low.contains(v)) && secrets.iter().any(|s| low.contains(s))
}

fn map_pt(x: f64, y: f64, mapping: Option<Mapping>) -> [f64; 2] {
    if let Some(m) = mapping
        && m.frame[0] > 0
        && m.frame[1] > 0
    {
        let gx = m.region[0] + (x / m.frame[0] as f64) * m.region[2];
        let gy = m.region[1] + (y / m.frame[1] as f64) * m.region[3];
        return [gx, gy];
    }
    [x, y]
}

fn map_size(w: f64, h: f64, mapping: Option<Mapping>) -> [f64; 2] {
    if let Some(m) = mapping
        && m.frame[0] > 0
        && m.frame[1] > 0
    {
        let gw = (w / m.frame[0] as f64) * m.region[2];
        let gh = (h / m.frame[1] as f64) * m.region[3];
        return [gw, gh];
    }
    [w, h]
}

pub enum DrawAction {
    Add(DrawItem),
    EraseId(String),
    EraseRect([f64; 4]),
    Clear,
    NotDraw,
}

/// Parse one command line into a `DrawAction`.
pub fn parse_draw_line(line: &str, mapping: Option<Mapping>) -> Result<DrawAction, String> {
    let tokens = tokenize(line.trim())?;
    let Some((first, rest)) = tokens.split_first() else {
        return Ok(DrawAction::NotDraw);
    };
    let verb = first.to_lowercase();
    let shape = match verb.as_str() {
        "point" => DrawShape::Point,
        "box" | "rect" | "rectangle" => DrawShape::Box,
        "highlight" => DrawShape::Highlight,
        "circle" => DrawShape::Circle,
        "ellipse" | "oval" => DrawShape::Ellipse,
        "line" => DrawShape::Line,
        "arrow" => DrawShape::Arrow,
        "stroke" | "polyline" => DrawShape::Stroke,
        "step" | "badge" => DrawShape::Step,
        "label" => DrawShape::Label,
        "card" | "callout" => DrawShape::Card,
        "text" => DrawShape::Text,
        "pen" => DrawShape::Pen,
        "marker" | "highlighter" => DrawShape::Marker,
        "erase" | "eraser" => DrawShape::Erase,
        "clear" => DrawShape::Clear,
        "answer" => DrawShape::Answer,
        _ => return Ok(DrawAction::NotDraw),
    };

    if shape == DrawShape::Clear {
        return Ok(DrawAction::Clear);
    }

    let mut nums: Vec<f64> = Vec::new();
    let mut text: Option<String> = None;
    let mut id: Option<String> = None;
    let mut color = if shape == DrawShape::Marker || shape == DrawShape::Highlight {
        [1.0, 0.80, 0.0, 0.45]
    } else {
        [0.04, 0.52, 1.0, 1.0] // crisp Freefall accent blue
    };
    let mut width = if shape == DrawShape::Marker { 14.0 } else { 3.0 };
    let mut keep = shape == DrawShape::Answer;
    let mut straight = false;

    for tok in rest {
        if (tok.starts_with('"') && tok.ends_with('"')) || (tok.starts_with('\'') && tok.ends_with('\'')) {
            text = Some(unquote(tok));
        } else if let Some(stripped) = tok.strip_prefix('@') {
            id = Some(stripped.to_string());
        } else if let Some(val) = tok.strip_prefix("id=") {
            id = Some(val.to_string());
        } else if let Some(val) = tok.strip_prefix("color=") {
            if let Some(c) = parse_color(val) {
                color = c;
            }
        } else if let Some(val) = tok.strip_prefix("width=") {
            if let Ok(w) = val.parse::<f64>() {
                width = w.clamp(1.0, 24.0);
            }
        } else if tok.eq_ignore_ascii_case("keep") {
            keep = true;
        } else if tok.eq_ignore_ascii_case("straight") {
            straight = true;
        } else if let Ok(v) = tok.parse::<f64>() {
            nums.push(v);
        } else if let Some(c) = parse_color(tok) {
            color = c;
        }
    }

    if let Some(ref t) = text {
        if asks_for_secret(t) {
            return Err("bad_command: draw text asks for a password or code".into());
        }
        let max_len = match shape {
            DrawShape::Answer => MAX_ANSWER,
            DrawShape::Card => MAX_CARD,
            _ => MAX_LABEL,
        };
        if t.chars().count() > max_len {
            return Err(format!("bad_command: draw text exceeds {max_len} chars"));
        }
    }

    if shape == DrawShape::Erase {
        if let Some(id) = id {
            return Ok(DrawAction::EraseId(id));
        }
        if nums.len() >= 4 {
            let p = map_pt(nums[0], nums[1], mapping);
            let s = map_size(nums[2], nums[3], mapping);
            return Ok(DrawAction::EraseRect([p[0], p[1], s[0], s[1]]));
        }
        return Err("bad_command: erase needs @id or X Y W H".into());
    }

    let mut step = None;
    let mut points = Vec::new();
    let mut size = [0.0, 0.0];

    match shape {
        DrawShape::Point => {
            if nums.len() >= 2 {
                points.push(map_pt(nums[0], nums[1], mapping));
            }
        }
        DrawShape::Box | DrawShape::Highlight | DrawShape::Ellipse => {
            if nums.len() >= 4 {
                points.push(map_pt(nums[0], nums[1], mapping));
                size = map_size(nums[2], nums[3], mapping);
            }
        }
        DrawShape::Circle => {
            if nums.len() >= 3 {
                points.push(map_pt(nums[0], nums[1], mapping));
                let s = map_size(nums[2], nums[2], mapping);
                size = [s[0].max(s[1]), 0.0];
            }
        }
        DrawShape::Line | DrawShape::Arrow => {
            if nums.len() >= 4 {
                points.push(map_pt(nums[0], nums[1], mapping));
                points.push(map_pt(nums[2], nums[3], mapping));
            }
        }
        DrawShape::Stroke => {
            for pair in nums.chunks_exact(2) {
                points.push(map_pt(pair[0], pair[1], mapping));
            }
        }
        DrawShape::Pen | DrawShape::Marker => {
            if nums.len() >= 2 {
                let mut cx = nums[0];
                let mut cy = nums[1];
                points.push(map_pt(cx, cy, mapping));
                for pair in nums[2..].chunks_exact(2) {
                    cx += pair[0];
                    cy += pair[1];
                    points.push(map_pt(cx, cy, mapping));
                }
            }
        }
        DrawShape::Step => {
            if nums.len() >= 3 {
                step = Some((nums[0].round() as i64).clamp(1, 99) as u32);
                points.push(map_pt(nums[1], nums[2], mapping));
            }
        }
        DrawShape::Label | DrawShape::Card | DrawShape::Text => {
            if nums.len() >= 2 {
                points.push(map_pt(nums[0], nums[1], mapping));
            }
        }
        DrawShape::Answer => {
            if nums.len() >= 2 {
                points.push(map_pt(nums[0], nums[1], mapping));
            }
        }
        DrawShape::Erase | DrawShape::Clear => unreachable!(),
    }

    Ok(DrawAction::Add(DrawItem {
        id: id.unwrap_or_default(),
        shape,
        points,
        size,
        step,
        text,
        color,
        width,
        keep,
        straight,
        alpha: 1.0,
        created_at: Some(Instant::now()),
    }))
}

#[derive(Default)]
pub struct DrawStore {
    pub items: Vec<DrawItem>,
    pub paused: bool,
    serial: u64,
}

impl DrawStore {
    pub fn apply(&mut self, action: DrawAction) -> Result<(), String> {
        if self.paused && matches!(action, DrawAction::Add(_)) {
            return Err("draw_paused: drawing is turned off".into());
        }
        match action {
            DrawAction::NotDraw => Ok(()),
            DrawAction::Clear => {
                self.items.clear();
                Ok(())
            }
            DrawAction::EraseId(id) => {
                self.items.retain(|it| it.id != id);
                Ok(())
            }
            DrawAction::EraseRect([rx, ry, rw, rh]) => {
                self.items.retain(|it| {
                    let Some(p) = it.points.first() else { return true };
                    !(p[0] >= rx && p[0] <= rx + rw && p[1] >= ry && p[1] <= ry + rh)
                });
                Ok(())
            }
            DrawAction::Add(mut item) => {
                if !item.id.is_empty() {
                    self.items.retain(|it| it.id != item.id);
                } else {
                    self.serial += 1;
                    item.id = format!("d{}", self.serial);
                }
                if item.keep {
                    let kept_count = self.items.iter().filter(|it| it.keep).count();
                    if kept_count >= MAX_KEPT {
                        return Err("draw_limit: at most 8 kept drawings on screen".into());
                    }
                }
                while self.items.len() >= MAX_ON_SCREEN {
                    if let Some(pos) = self.items.iter().position(|it| !it.keep) {
                        self.items.remove(pos);
                    } else {
                        self.items.remove(0);
                    }
                }
                self.items.push(item);
                Ok(())
            }
        }
    }

    /// Update fade alphas and prune expired non-kept drawings. Returns true if anything changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let before = self.items.len();
        let mut changed = false;
        self.items.retain_mut(|it| {
            if it.keep {
                it.alpha = 1.0;
                return true;
            }
            let Some(created) = it.created_at else { return true };
            let age = now.saturating_duration_since(created);
            if age >= DEFAULT_LIFE {
                changed = true;
                return false;
            }
            let fade_start = DEFAULT_LIFE - Duration::from_secs(1);
            let new_alpha = if age > fade_start {
                1.0 - (age - fade_start).as_secs_f64()
            } else {
                1.0
            };
            if (it.alpha - new_alpha).abs() > 0.01 {
                it.alpha = new_alpha;
                changed = true;
            }
            true
        });
        changed || self.items.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shapes_options_and_enforces_limits() {
        let map = Mapping {
            region: [0.0, 0.0, 2560.0, 1440.0],
            frame: [1280, 720],
        };
        let DrawAction::Add(item) =
            parse_draw_line(r#"box 100 200 300 50 "Search" @search color=cyan keep width=4"#, Some(map)).unwrap()
        else {
            panic!("expected Add");
        };
        assert_eq!(item.shape, DrawShape::Box);
        assert_eq!(item.id, "search");
        assert_eq!(item.points, vec![[200.0, 400.0]]);
        assert_eq!(item.size, [600.0, 100.0]);
        assert_eq!(item.text.as_deref(), Some("Search"));
        assert!(item.keep);
        assert_eq!(item.width, 4.0);

        // Secret-asking text is refused.
        assert!(parse_draw_line(r#"card 10 20 "Please enter your password""#, None).is_err());

        // Store enforces max 8 kept drawings.
        let mut store = DrawStore::default();
        for i in 0..8 {
            let act = parse_draw_line(&format!(r#"circle 10 10 20 @c{i} keep"#), None).unwrap();
            assert!(store.apply(act).is_ok());
        }
        let extra = parse_draw_line(r#"circle 10 10 20 @c8 keep"#, None).unwrap();
        assert!(store.apply(extra).is_err());
    }
}
