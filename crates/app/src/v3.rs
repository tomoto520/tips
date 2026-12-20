//! v3 design tokens and shared visual/data helpers.
//!
//! All numbers in this module are taken from the v3 prototype at 380px
//! (compact) so the GPUI views can stay one-to-one with its computed styles.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{BoxShadow, Rgba, px, rgb, rgba};
use time::{Date, Duration, OffsetDateTime};
use tips_core::db::Note;

static DARK: AtomicBool = AtomicBool::new(false);

pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

fn pick(light: u32, dark: u32) -> Rgba {
    if is_dark() { rgb(dark) } else { rgb(light) }
}

// --- Colors (light) ---------------------------------------------------------
pub const BG: u32 = 0xF4EFE5;
pub const BG_DEEP: u32 = 0xECE5D8;
pub const SURFACE: u32 = 0xFFFCF7;
pub const SURFACE_2: u32 = 0xF8F3EA;
pub const SURFACE_3: u32 = 0xEFE8DA;
pub const INK: u32 = 0x24211C;
pub const INK_2: u32 = 0x5D564A;
pub const INK_3: u32 = 0x746C5F;
pub const INK_4: u32 = 0xA79E8E;
pub const ACCENT: u32 = 0xC44A25;
pub const ACCENT_STRONG: u32 = 0xA83A1A;
pub const ACCENT_SOFT: u32 = 0xF6DDD1;
pub const ACCENT_INK: u32 = 0xFFF9F2;
pub const SAGE: u32 = 0x63765F;
pub const SAGE_SOFT: u32 = 0xE3EADD;
pub const SAGE_INK: u32 = 0x3E503B;
pub const AMBER: u32 = 0x9A671A;
pub const AMBER_SOFT: u32 = 0xF6E7C7;
pub const AMBER_INK: u32 = 0x6B4812;
pub const DANGER: u32 = 0xB63D30;
pub const DANGER_SOFT: u32 = 0xF6DCD7;
pub const KEY_BG: u32 = 0xFFFDF8;

pub fn bg() -> Rgba {
    pick(BG, 0x191A18)
}
pub fn surface() -> Rgba {
    pick(SURFACE, 0x22231F)
}
pub fn surface_2() -> Rgba {
    pick(SURFACE_2, 0x282925)
}
pub fn surface_3() -> Rgba {
    pick(SURFACE_3, 0x30312C)
}
pub fn ink() -> Rgba {
    pick(INK, 0xF2ECDF)
}
pub fn ink_2() -> Rgba {
    pick(INK_2, 0xB9B2A4)
}
pub fn ink_3() -> Rgba {
    pick(INK_3, 0x9B9487)
}
pub fn ink_4() -> Rgba {
    pick(INK_4, 0x6C675E)
}
pub fn line() -> Rgba {
    if is_dark() {
        rgba(0xF6EEE01A)
    } else {
        rgba(0x382C1C1C)
    }
}
pub fn line_strong() -> Rgba {
    if is_dark() {
        rgba(0xF6EEE030)
    } else {
        rgba(0x382C1C30)
    }
}
pub fn accent() -> Rgba {
    pick(ACCENT, 0xF07A52)
}
pub fn accent_strong() -> Rgba {
    pick(ACCENT_STRONG, 0xFF9772)
}
pub fn accent_soft() -> Rgba {
    if is_dark() {
        rgba(0xF07A522B)
    } else {
        rgb(ACCENT_SOFT)
    }
}
pub fn accent_ink() -> Rgba {
    pick(ACCENT_INK, 0x23140D)
}
pub fn sage() -> Rgba {
    pick(SAGE, 0x9BB096)
}
pub fn sage_soft() -> Rgba {
    if is_dark() {
        rgba(0x9BB09629)
    } else {
        rgb(SAGE_SOFT)
    }
}
pub fn sage_ink() -> Rgba {
    pick(SAGE_INK, 0xC7D8C3)
}
pub fn amber() -> Rgba {
    pick(AMBER, 0xE0AC59)
}
pub fn amber_soft() -> Rgba {
    if is_dark() {
        rgba(0xE0AC5926)
    } else {
        rgb(AMBER_SOFT)
    }
}
pub fn amber_ink() -> Rgba {
    pick(AMBER_INK, 0xEFCC95)
}
pub fn danger() -> Rgba {
    pick(DANGER, 0xF08575)
}
pub fn danger_soft() -> Rgba {
    if is_dark() {
        rgba(0xF0857526)
    } else {
        rgb(DANGER_SOFT)
    }
}
pub fn key_bg() -> Rgba {
    pick(KEY_BG, 0x2C2D28)
}
pub fn key_line() -> Rgba {
    if is_dark() {
        rgba(0xF6EEE02E)
    } else {
        rgba(0x382C1C33)
    }
}
pub fn track_dim() -> Rgba {
    if is_dark() {
        rgba(0xF6EEE02E)
    } else {
        rgba(0x382C1C29)
    }
}

// --- Fonts ------------------------------------------------------------------
pub fn ui_font() -> &'static str {
    if cfg!(target_os = "linux") {
        "Noto Sans CJK SC"
    } else if cfg!(target_os = "macos") {
        "PingFang SC"
    } else {
        "Segoe UI"
    }
}

pub fn serif_font() -> &'static str {
    if cfg!(target_os = "linux") {
        "Noto Serif CJK SC"
    } else if cfg!(target_os = "macos") {
        "Songti SC"
    } else {
        // Palatino covers Latin; Windows falls back to a serif CJK face.
        "Palatino Linotype"
    }
}

pub fn brand_font() -> &'static str {
    if cfg!(target_os = "linux") || cfg!(target_os = "macos") {
        "P052"
    } else {
        "Palatino Linotype"
    }
}

pub fn mono_font() -> &'static str {
    if cfg!(target_os = "linux") {
        "DejaVu Sans Mono"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "Cascadia Mono"
    }
}

// --- Shadows ----------------------------------------------------------------
// GPUI's `blur_radius` is the Gaussian sigma, while CSS `box-shadow` blur is
// 2 * sigma; divide CSS values by 2 so the rendered falloff matches the prototype.
fn sh(offset_y: f32, blur: f32, spread: f32, color: u32) -> BoxShadow {
    BoxShadow::new(px(0.), px(offset_y), rgba(color).into())
        .blur_radius(px(blur / 2.0))
        .spread_radius(px(spread))
}

/// `0 1px 2px rgba(45,34,18,.05), 0 10px 24px -16px rgba(45,34,18,.28)`
pub fn shadow_card() -> Vec<BoxShadow> {
    vec![sh(1., 2., 0., 0x2D22120D), sh(10., 24., -16., 0x2D221247)]
}

/// `0 1px 2px rgba(45,34,18,.04)`
pub fn shadow_small() -> Vec<BoxShadow> {
    vec![sh(1., 2., 0., 0x2D22120A)]
}

/// `0 1px 3px rgba(40,30,15,.14), 0 0 0 1px rgba(56,44,27,.11)`
pub fn shadow_segment_on() -> Vec<BoxShadow> {
    vec![sh(1., 3., 0., 0x281E0F24), sh(0., 0., 1., 0x382C1C1C)]
}

/// `0 1px 2px rgba(45,34,18,.05), 0 8px 18px -14px rgba(45,34,18,.28)`
pub fn shadow_toolbar() -> Vec<BoxShadow> {
    vec![sh(1., 2., 0., 0x2D22120D), sh(8., 18., -14., 0x2D221247)]
}

/// `0 2px 5px rgba(40,28,14,.10)`
pub fn shadow_thumb() -> Vec<BoxShadow> {
    vec![sh(2., 5., 0., 0x281C0E1A)]
}

/// `0 2px 5px rgba(40,28,14,.16)` for editor attachment thumbnails.
pub fn shadow_attach_thumb() -> Vec<BoxShadow> {
    vec![sh(2., 5., 0., 0x281C0E29)]
}

/// `0 1px 3px rgba(0,0,0,.24)` for the attachment remove button.
pub fn shadow_attach_remove() -> Vec<BoxShadow> {
    vec![sh(1., 3., 0., 0x0000003D)]
}

/// `0 1px 2px rgba(110,40,18,.28), 0 6px 14px -6px rgba(150,55,25,.5), inset 0 1px 0 rgba(255,255,255,.18)`
pub fn shadow_brand() -> Vec<BoxShadow> {
    vec![
        sh(1., 2., 0., 0x6E281C47),
        sh(6., 14., -6., 0x96371980),
        BoxShadow::new(px(0.), px(1.), rgba(0xFFFFFF2E).into())
            .blur_radius(px(0.))
            .spread_radius(px(0.))
            .inset(),
    ]
}

/// `0 1px 3px rgba(40,30,15,.14), 0 0 0 1px var(--line)` for active tabs/segments.
pub fn shadow_raised() -> Vec<BoxShadow> {
    vec![sh(1., 3., 0., 0x281E0F24), sh(0., 0., 1., 0x382C1C1C)]
}

/// A zero-blur ring shadow (used for focus/dot rings).
pub fn ring_shadow(color: Rgba, spread: f32) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(0.), color.into())
            .blur_radius(px(0.))
            .spread_radius(px(spread)),
    ]
}

/// `0 1px 3px rgba(30,22,12,.28)` for switch thumb.
pub fn shadow_switch_thumb() -> Vec<BoxShadow> {
    vec![sh(1., 3., 0., 0x1E160C47)]
}

/// `0 2px 5px rgba(100,40,18,.28)` for theme check badge.
pub fn shadow_badge() -> Vec<BoxShadow> {
    vec![sh(2., 5., 0., 0x64281247)]
}

/// `0 2px 4px rgba(40,30,15,.08), 0 24px 48px -16px rgba(40,30,15,.34)` for popovers.
pub fn shadow_float() -> Vec<BoxShadow> {
    vec![sh(2., 4., 0., 0x281E0F14), sh(24., 48., -16., 0x281E0F57)]
}

/// `0 1.5px 0 rgba(56,44,27,.22)` keycap depth.
pub fn shadow_key() -> Vec<BoxShadow> {
    vec![sh(1.5, 0., 0., 0x382C1C38)]
}

// --- Notes tags / variants --------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    Work,
    Thought,
    Life,
    Plain,
}

impl Tag {
    pub fn key(self) -> &'static str {
        match self {
            Tag::Work => "work",
            Tag::Thought => "thought",
            Tag::Life => "life",
            Tag::Plain => "",
        }
    }
    pub fn label_key(self) -> &'static str {
        match self {
            Tag::Work => "tag.work",
            Tag::Thought => "tag.thought",
            Tag::Life => "tag.life",
            Tag::Plain => "tag.plain",
        }
    }
    pub fn cycle(self) -> Tag {
        match self {
            Tag::Work => Tag::Thought,
            Tag::Thought => Tag::Life,
            _ => Tag::Work,
        }
    }
    pub fn from_key(raw: &str) -> Tag {
        match raw.trim() {
            "work" => Tag::Work,
            "thought" => Tag::Thought,
            "life" => Tag::Life,
            _ => Tag::Plain,
        }
    }
    pub fn colors(self) -> (Rgba, Rgba) {
        match self {
            Tag::Work => (accent_soft(), accent_strong()),
            Tag::Thought => (sage_soft(), sage_ink()),
            Tag::Life => (amber_soft(), amber_ink()),
            Tag::Plain => (surface_3(), ink_2()),
        }
    }
}

pub fn note_tag(note: &Note) -> Tag {
    Tag::from_key(&note.tag)
}

pub fn note_is_sage(note: &Note) -> bool {
    matches!(note.variant.as_str(), "sage" | "quote") || note.tag == "thought"
}

pub fn note_is_quote(note: &Note) -> bool {
    note.variant == "quote" || note.tag == "thought"
}

/// Port of the prototype's `stripMarkdown(text)`:
/// images/code fences → space, links → label, leading heading/quote/list
/// markers removed, inline `* _ ~ \`` removed, whitespace collapsed + trimmed.
pub fn strip_markdown(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");

    // Remove fenced code blocks ```...```.
    let mut without_fences = String::new();
    let mut rest = normalized.as_str();
    loop {
        match rest.find("```") {
            Some(start) => {
                without_fences.push_str(&rest[..start]);
                let after = &rest[start + 3..];
                match after.find("```") {
                    Some(end) => {
                        without_fences.push(' ');
                        rest = &after[end + 3..];
                    }
                    None => {
                        rest = "";
                        break;
                    }
                }
            }
            None => {
                without_fences.push_str(rest);
                break;
            }
        }
    }

    // Replace ![alt](url) with a space.
    let chars: Vec<char> = without_fences.chars().collect();
    let mut step1 = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(close_alt) = (i + 2..chars.len()).find(|&j| chars[j] == ']') {
                if close_alt + 1 < chars.len() && chars[close_alt + 1] == '(' {
                    if let Some(rel_close) = (close_alt + 2..chars.len()).find(|&j| chars[j] == ')')
                    {
                        step1.push(' ');
                        i = rel_close + 1;
                        continue;
                    }
                }
            }
        }
        step1.push(chars[i]);
        i += 1;
    }

    // Replace [label](url) with label.
    let chars: Vec<char> = step1.chars().collect();
    let mut step2 = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(close_label) = (i + 1..chars.len()).find(|&j| chars[j] == ']') {
                if close_label + 1 < chars.len() && chars[close_label + 1] == '(' {
                    if let Some(rel_close) =
                        (close_label + 2..chars.len()).find(|&j| chars[j] == ')')
                    {
                        for c in &chars[i + 1..close_label] {
                            step2.push(*c);
                        }
                        i = rel_close + 1;
                        continue;
                    }
                }
            }
        }
        step2.push(chars[i]);
        i += 1;
    }

    let mut lines = String::new();
    for (idx, raw_line) in step2.split('\n').enumerate() {
        if idx > 0 {
            lines.push('\n');
        }
        let mut line = raw_line;
        if let Some(rest) = line.strip_prefix('>') {
            line = rest.strip_prefix(' ').unwrap_or(rest);
        }
        let hashes = line.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) {
            let after = &line[hashes..];
            if after.chars().next().is_some_and(char::is_whitespace) {
                line = after.trim_start();
            }
        }
        // Unordered list: optional whitespace, [-*+], whitespace, optional task box.
        let trimmed = line.trim_start_matches([' ', '\t']);
        let mut list_rest = None;
        let mut it = trimmed.char_indices().peekable();
        if let Some((_, marker)) = it.next() {
            if matches!(marker, '-' | '*' | '+') {
                if let Some(&(ws_idx, ws)) = it.peek() {
                    if ws.is_whitespace() {
                        let mut rest = &trimmed[ws_idx..];
                        rest = rest.trim_start();
                        // Optional task list marker: [ ] / [x] / [X] + whitespace.
                        if let Some(after_box) = rest.strip_prefix('[') {
                            let mut box_chars = after_box.chars();
                            if let (Some(mark), Some(']')) = (box_chars.next(), box_chars.next()) {
                                if matches!(mark, ' ' | 'x' | 'X') {
                                    let tail = &after_box[2..];
                                    if tail.chars().next().is_some_and(char::is_whitespace) {
                                        rest = tail.trim_start();
                                    }
                                }
                            }
                        }
                        list_rest = Some(rest);
                    }
                }
            }
        }
        if let Some(rest) = list_rest {
            line = rest;
        } else {
            // Ordered list: optional whitespace, digits, [.)], whitespace.
            let trimmed = line.trim_start_matches([' ', '\t']);
            let digits = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                let after = &trimmed[digits..];
                let mut after_chars = after.chars();
                if let Some(punct) = after_chars.next() {
                    if matches!(punct, '.' | ')')
                        && after_chars.next().is_some_and(char::is_whitespace)
                    {
                        line = after[1..].trim_start();
                    }
                }
            }
        }
        lines.push_str(line);
    }

    let cleaned: String = lines
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '~' | '`'))
        .collect();
    let mut collapsed = String::new();
    for ch in cleaned.chars() {
        if ch.is_whitespace() {
            if !collapsed.ends_with(' ') {
                collapsed.push(' ');
            }
        } else {
            collapsed.push(ch);
        }
    }
    collapsed.trim().to_string()
}

/// Plain-text excerpt: prototype `stripMarkdown` plus optional char cap.
pub fn plain_excerpt(body: &str, max_chars: usize) -> String {
    let stripped = strip_markdown(body);
    if stripped.chars().count() > max_chars {
        let mut s: String = stripped.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    } else {
        stripped
    }
}

// --- Todo due/priority/group helpers ---------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TodoGroup {
    Today,
    Tomorrow,
    Later,
    Done,
}

impl TodoGroup {
    pub fn label_key(self) -> &'static str {
        match self {
            TodoGroup::Today => "todos.group.today",
            TodoGroup::Tomorrow => "todos.group.tomorrow",
            TodoGroup::Later => "todos.group.later",
            TodoGroup::Done => "todos.group.done",
        }
    }
}

pub fn now_local() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

pub fn local_date_string(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

pub fn today_local() -> String {
    local_date_string(now_local().date())
}

pub fn tomorrow_local() -> String {
    local_date_string(now_local().date() + Duration::days(1))
}

pub fn due_date(due_at: &str) -> &str {
    due_at.split('T').next().unwrap_or(due_at)
}

pub fn due_time(due_at: &str) -> &str {
    due_at
        .split_once('T')
        .map(|(_, time)| time)
        .unwrap_or(due_at)
        .get(..5)
        .unwrap_or("")
}

pub fn todo_group(todo: &tips_core::db::Todo, today: &str, tomorrow: &str) -> TodoGroup {
    if todo.completed {
        return TodoGroup::Done;
    }
    match todo.due_at.as_deref() {
        None => TodoGroup::Today,
        Some(due) => {
            let date = due_date(due);
            if date <= today {
                TodoGroup::Today
            } else if date == tomorrow {
                TodoGroup::Tomorrow
            } else {
                TodoGroup::Later
            }
        }
    }
}

pub fn due_is_urgent(due_at: Option<&str>, today: &str) -> bool {
    due_at.is_some_and(|due| due_date(due) <= today)
}

/// Parse lightweight quick-add syntax:
/// - `!high` / `!low` / `!normal` sets priority
/// - `18:00`, `今天 18:00`, `明天 09:30` sets a due timestamp
pub fn parse_quick_todo(
    raw: &str,
    today: &str,
    tomorrow: &str,
) -> (String, Option<String>, &'static str) {
    let mut text = raw.trim().to_string();
    let mut priority = "normal";
    let lower = text.to_lowercase();
    for (token, value) in [("!high", "high"), ("!low", "low"), ("!normal", "normal")] {
        if lower.contains(token) {
            priority = value;
            // Remove case-insensitively by rebuilding from indices on the
            // original string (tokens are ASCII).
            if let Some(idx) = text.to_lowercase().find(token) {
                text.replace_range(idx..idx + token.len(), "");
                text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            }
            break;
        }
    }

    let mut due: Option<String> = None;
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut kept: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        let (day_prefix, rest) = if let Some(r) = tok.strip_prefix("今天") {
            (Some(today), r)
        } else if let Some(r) = tok.strip_prefix("明天") {
            (Some(tomorrow), r)
        } else if let Some(r) = tok.strip_prefix("后天") {
            (None, r)
        } else {
            (None, tok)
        };
        let time_candidate = if !rest.is_empty() && rest.contains(':') {
            Some(rest)
        } else if rest.is_empty() && i + 1 < tokens.len() && is_hhmm(tokens[i + 1]) {
            i += 1;
            Some(tokens[i])
        } else if is_hhmm(tok) {
            Some(tok)
        } else {
            None
        };
        if let Some(time) = time_candidate {
            if is_hhmm(time) {
                let date = day_prefix.unwrap_or(today);
                due = Some(format!("{date}T{}", time.get(..5).unwrap_or(time)));
                i += 1;
                continue;
            }
        }
        if let Some(prefix) = day_prefix {
            let date = if prefix == today { today } else { tomorrow };
            if due.is_none() {
                due = Some(format!("{date}T09:00"));
            }
            i += 1;
            continue;
        }
        kept.push(tok.to_string());
        i += 1;
    }
    let title = if kept.is_empty() {
        text
    } else {
        kept.join(" ")
    };
    (title, due, priority)
}

fn is_hhmm(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() == 5
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b':'
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && s[..2].parse::<u32>().is_ok_and(|h| h < 24)
        && s[3..].parse::<u32>().is_ok_and(|m| m < 60)
}

/// Split an accelerator such as `Ctrl+Alt+Space` into keycap labels.
pub fn hotkey_keys(binding: &str) -> Vec<String> {
    binding
        .split('+')
        .map(|part| {
            let part = part.trim();
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => "Ctrl".to_string(),
                "alt" | "option" => "Alt".to_string(),
                "shift" => "Shift".to_string(),
                "meta" | "super" | "win" | "cmd" | "command" => "⌘".to_string(),
                "space" => "Space".to_string(),
                "enter" | "return" => "Enter".to_string(),
                "escape" | "esc" => "Esc".to_string(),
                other if other.len() == 1 => other.to_ascii_uppercase(),
                _ => part.to_string(),
            }
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// Convert a CSS `linear-gradient` angle (0° = top, clockwise) into the angle
/// GPUI's renderer needs for a `width x height` box.
///
/// GPUI's gradient shader scales the shorter-side component of the direction
/// vector by `short / long`. Cardinal angles are unchanged, but diagonals are
/// skewed: CSS `135deg` on a 101x54 preview renders at about 62° instead of
/// 45°. Invert that scale so the pixel-space direction matches CSS.
pub fn gpui_css_gradient_angle(css_deg: f32, width: f32, height: f32) -> f32 {
    if width <= 0.0 || height <= 0.0 {
        return css_deg.rem_euclid(360.0);
    }
    let rad = css_deg.to_radians();
    // CSS gradient direction in pixel space (x right, y down).
    let dx = rad.sin();
    let dy = -rad.cos();
    let (mut vx, mut vy) = (dx, dy);
    if width > height {
        vy /= height / width;
    } else {
        vx /= width / height;
    }
    let len = (vx * vx + vy * vy).sqrt();
    if len <= f32::EPSILON {
        return css_deg.rem_euclid(360.0);
    }
    let angle = (vx / len).atan2(-(vy / len)).to_degrees();
    angle.rem_euclid(360.0)
}

pub fn word_count(body: &str) -> usize {
    // Mirrors prototype `wordCount`: stripMarkdown -> drop `assets/...`
    // tokens -> count CJK chars in \u3400-\u9fff plus ASCII alphanumeric
    // words (apostrophe/’/hyphen allowed inside a word). Punctuation and
    // image markdown do not count.
    let clean = strip_markdown(body);
    let clean = drop_asset_tokens(&clean);
    let chars: Vec<char> = clean.chars().collect();
    let mut cjk = 0usize;
    let mut latin = 0usize;
    let mut in_word = false;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        let code = ch as u32;
        if (0x3400..=0x9fff).contains(&code) {
            cjk += 1;
            in_word = false;
            i += 1;
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            if !in_word {
                latin += 1;
                in_word = true;
            }
            i += 1;
            continue;
        }
        if in_word && matches!(ch, '\'' | '’' | '-') {
            if i + 1 < chars.len() && chars[i + 1].is_ascii_alphanumeric() {
                i += 1;
                continue;
            }
        }
        in_word = false;
        i += 1;
    }
    cjk + latin
}

fn drop_asset_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("assets/") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + "assets/".len()..];
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_todo_parses_priority_and_due() {
        let (title, due, pri) = parse_quick_todo("交周报 !high", "2026-12-18", "2026-12-19");
        assert_eq!(title, "交周报");
        assert_eq!(pri, "high");
        assert_eq!(due, None);

        let (title, due, pri) = parse_quick_todo("明天 09:30 开评审", "2026-12-18", "2026-12-19");
        assert_eq!(title, "开评审");
        assert_eq!(pri, "normal");
        assert_eq!(due.as_deref(), Some("2026-12-19T09:30"));

        let (title, due, pri) =
            parse_quick_todo("18:00 给客户回电话 !low", "2026-12-18", "2026-12-19");
        assert_eq!(title, "给客户回电话");
        assert_eq!(pri, "low");
        assert_eq!(due.as_deref(), Some("2026-12-18T18:00"));
    }

    #[test]
    fn hotkey_and_excerpt_helpers() {
        assert_eq!(hotkey_keys("Ctrl+Alt+Space"), vec!["Ctrl", "Alt", "Space"]);
        assert_eq!(
            plain_excerpt("# 标题\n\n正文 **加粗** ![图](a.png)", 40),
            "标题 正文 加粗"
        );
        assert_eq!(
            strip_markdown(
                "## 要讲清楚的三件事\n1. **置顶吸附**：拖到边缘\n- [ ] 带上打印稿\n> 引用 [链接](https://x.y) `code`"
            ),
            "要讲清楚的三件事 置顶吸附：拖到边缘 带上打印稿 引用 链接 code"
        );
        assert_eq!(
            strip_markdown("```\ncode\n```\n列表\n* 第一项\n2) 第二项"),
            "列表 第一项 第二项"
        );
        assert_eq!(word_count("你好 world"), 3);
        assert_eq!(word_count("你好，世界！Don't stop—well-known 2026。"), 8);
        assert_eq!(
            word_count("![图](assets/x.png)\n\n## 标题\n正文 assets/foo.png 结束"),
            6
        );
        // GPUI gradient angle conversion (aspect ratios).
        assert!((gpui_css_gradient_angle(90.0, 101.3, 54.0) - 90.0).abs() < 0.01);
        assert!((gpui_css_gradient_angle(0.0, 101.3, 54.0) - 0.0).abs() < 0.01);
        assert!((gpui_css_gradient_angle(135.0, 100.0, 100.0) - 135.0).abs() < 0.01);
        let wide = gpui_css_gradient_angle(135.0, 98.333, 52.0);
        assert!((wide - 152.14).abs() < 0.05, "wide={wide}");
        let tall = gpui_css_gradient_angle(135.0, 52.0, 98.333);
        assert!((tall - 117.86).abs() < 0.05, "tall={tall}");
    }
}
