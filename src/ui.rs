//! Turns helper snapshots into short text, and later snapshots into changes only.
use std::collections::HashMap;

use serde::Deserialize;

#[derive(Deserialize, Clone)]
pub struct Node {
    pub id: u32,
    pub r: String,
    pub n: String,
    pub v: String,
    pub s: String,
}

#[derive(Deserialize, Clone)]
pub struct Tree {
    #[serde(rename = "ref")]
    pub rf: String,
    pub title: String,
    pub focused: bool,
    /// A web page is shown but nothing in it is readable.
    #[serde(default)]
    pub blank: bool,
    pub n: Vec<Node>,
}

#[derive(Deserialize)]
pub struct Window {
    #[serde(rename = "ref")]
    pub rf: String,
    pub title: String,
    pub s: String,
    pub rect: [i32; 4],
}

#[derive(Deserialize)]
pub struct Snapshot {
    pub wins: Vec<Tree>,
    #[serde(default)]
    pub list: Vec<Window>,
}

/// Text the Windows OCR recognised, with the middle of each line on screen.
#[derive(Deserialize, Clone)]
pub struct Ocr {
    pub lang: String,
    pub lines: Vec<OcrLine>,
}

#[derive(Deserialize, Clone)]
pub struct OcrLine {
    pub at: [i32; 2],
    pub t: String,
}

pub fn ocr(o: &Ocr, max: usize) -> String {
    if o.lines.is_empty() {
        return "no text recognized\n".into();
    }
    let mut s = format!("ocr {}, may misread\n", o.lang);
    for l in o.lines.iter().take(max) {
        s.push_str(&format!("[{},{}] {}\n", l.at[0], l.at[1], l.t.replace(char::is_control, " ")));
    }
    if o.lines.len() > max {
        s.push_str(&format!("... {} more; use a larger max or a smaller scope\n", o.lines.len() - max));
    }
    s
}

impl Ocr {
    /// The minimize, maximize and close buttons are read as letters such as "o" and "x".
    pub fn drop_title_buttons(&mut self, top: i32) {
        self.lines.retain(|l| l.at[1] > top + 40 || l.t.trim().chars().count() > 1 || l.t.contains(|c: char| c.is_ascii_digit()));
    }
}

impl OcrLine {
    fn same(&self, o: &OcrLine) -> bool {
        self.t == o.t && (self.at[0] - o.at[0]).abs() < 5 && (self.at[1] - o.at[1]).abs() < 5
    }
}

/// OCR that ran by itself: without what the readable text already says, and only changes when that is shorter.
pub fn ocr_added(mut o: Ocr, trees: &[Tree], old: Option<&[OcrLine]>, max: usize) -> (String, Vec<OcrLine>) {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let known: Vec<String> = trees.iter().flat_map(|t| std::iter::once(plain(&t.title)).chain(t.n.iter().flat_map(|n| [plain(&n.n), plain(&n.v)]))).collect();
    // Short lines must match a whole name: a drawn "1" is news even if some name contains a 1.
    o.lines.retain(|l| {
        let p = plain(&l.t);
        !known.iter().any(|k| !p.is_empty() && (*k == p || p.chars().count() >= 8 && k.contains(&p)))
    });
    if o.lines.is_empty() && old.is_none_or(<[_]>::is_empty) {
        return (String::new(), o.lines);
    }
    let all = ocr(&o, max);
    let text = match old {
        None => all,
        Some(old) => {
            let line = |sign: &str, l: &OcrLine| format!("{sign} [{},{}] {}\n", l.at[0], l.at[1], l.t.replace(char::is_control, " "));
            let new: String = o.lines.iter().filter(|l| !old.iter().any(|p| p.same(l))).map(|l| line("+", l)).collect();
            let gone: String = old.iter().filter(|p| !o.lines.iter().any(|l| l.same(p))).map(|l| line("-", l)).collect();
            match new + &gone {
                s if s.is_empty() => "ocr no changes\n".into(),
                s if s.len() < all.len() => format!("ocr changes\n{s}"),
                _ => all,
            }
        }
    };
    (text, o.lines)
}

const MAX_VALUE: usize = 200;

fn quote(s: &str) -> String {
    // Some controls separate lines with a lone carriage return.
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let total = s.chars().count();
    let mut out = String::from("\"");
    for c in s.chars().take(MAX_VALUE) {
        match c {
            '\n' => out.push_str("\\n"),
            '"' => out.push_str("\\\""),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    if total > MAX_VALUE {
        out.push_str(&format!("...({total} chars)"));
    }
    out
}

impl Node {
    fn body(&self) -> String {
        let mut s = String::new();
        if !self.v.is_empty() {
            s.push_str(&format!(" ={}", quote(&self.v)));
        }
        if !self.s.is_empty() {
            s.push_str(&format!(" {}", self.s));
        }
        s
    }
    pub fn line(&self) -> String {
        format!("e{} {} {}{}", self.id, self.r, quote(&self.n), self.body())
    }
}

fn head(t: &Tree) -> String {
    let kind = if t.rf.starts_with('w') { "win " } else { "" };
    format!("{kind}{} {}{}", t.rf, quote(&t.title), if t.focused { " focused" } else { "" })
}

pub fn windows(list: &[Window]) -> String {
    list.iter()
        .map(|w| {
            let [x, y, cx, cy] = w.rect;
            let state = if w.s.is_empty() { String::new() } else { format!(" {}", w.s) };
            format!("{} {}{state} ({x},{y} {cx}x{cy})\n", w.rf, quote(&w.title))
        })
        .collect()
}

/// What the AI has already been shown, per window or element.
#[derive(Default)]
pub struct Seen {
    shown: HashMap<String, (String, Vec<Node>)>,
    /// Shown by the previous look, so a window the AI comes back to is named again.
    last: Vec<String>,
}

/// Enough for the windows of one task.
const REMEMBER: usize = 20;

impl Seen {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    pub fn render(&mut self, trees: &[Tree], full: bool, max: usize) -> String {
        let out: String = trees.iter().map(|t| self.tree(t, full, max)).collect();
        self.last = trees.iter().map(|t| t.rf.clone()).collect();
        if self.shown.len() > REMEMBER {
            self.shown.retain(|k, _| self.last.contains(k));
        }
        out
    }

    fn tree(&mut self, t: &Tree, full: bool, max: usize) -> String {
        let all = Self::full(t, max);
        let old = self.shown.insert(t.rf.clone(), (head(t), t.n.clone()));
        match old {
            Some((h, nodes)) if !full => {
                let changes = diff(&nodes, &t.n);
                let title = if h == head(t) && self.last.contains(&t.rf) { format!("{} ", t.rf) } else { format!("{} ", head(t)) };
                if changes.is_empty() {
                    return format!("{title}no changes\n");
                }
                let text = format!("{title}changes\n{changes}");
                if text.len() < all.len() { text } else { all }
            }
            _ => all,
        }
    }

    /// Why text alone may not show what these windows contain, if that is the case.
    pub fn gap(trees: &[Tree]) -> Option<&'static str> {
        const FRAME: [&str; 5] = ["minimize", "maximize", "restore", "close", "system"];
        if trees.iter().any(|t| t.blank) {
            return Some("no readable text in the web page");
        }
        let shown = trees.iter().flat_map(|t| &t.n).filter(|n| (!n.n.is_empty() || !n.v.is_empty()) && !matches!(n.r.as_str(), "titlebar" | "menubar") && !FRAME.contains(&n.n.to_lowercase().as_str()));
        (shown.count() < 3).then_some("little readable text")
    }

    fn full(t: &Tree, max: usize) -> String {
        let mut s = head(t) + "\n";
        for n in t.n.iter().take(max) {
            s.push_str(&n.line());
            s.push('\n');
        }
        if t.n.len() > max {
            s.push_str(&format!("... {} more; use find, or look with a larger max\n", t.n.len() - max));
        }
        if t.n.is_empty() {
            s.push_str("(no readable elements)\n");
        }
        s
    }
}

fn diff(old: &[Node], new: &[Node]) -> String {
    let before: HashMap<u32, &Node> = old.iter().map(|n| (n.id, n)).collect();
    let after: HashMap<u32, &Node> = new.iter().map(|n| (n.id, n)).collect();
    let mut s = String::new();
    for n in new {
        match before.get(&n.id) {
            None => s.push_str(&format!("+ {}\n", n.line())),
            Some(o) if o.line() != n.line() => {
                let name = if o.n == n.n && o.r == n.r { String::new() } else { format!(" {} {}", n.r, quote(&n.n)) };
                let body = n.body();
                let body = if name.is_empty() && body.is_empty() { " (no value or state)".to_owned() } else { body };
                s.push_str(&format!("~ e{}{name}{body}\n", n.id));
            }
            _ => {}
        }
    }
    let gone: Vec<String> = old.iter().filter(|n| !after.contains_key(&n.id)).map(|n| format!("e{}", n.id)).collect();
    if !gone.is_empty() {
        s.push_str(&format!("- {}\n", gone.join(" ")));
    }
    s
}

pub fn find<'a>(trees: &'a [Tree], query: &str, role: &str) -> Vec<&'a Node> {
    let q = query.to_lowercase();
    trees
        .iter()
        .flat_map(|t| &t.n)
        .filter(|n| (role.is_empty() || n.r == role) && (n.n.to_lowercase().contains(&q) || n.v.to_lowercase().contains(&q)))
        .collect()
}

/// Whether something new shows this text. Input fields hold what was just typed, such as the command in the
/// Run dialog, and the desktop has icons named after programs, so neither proves that a program opened.
pub fn appeared(trees: &[Tree], query: &str) -> bool {
    let q = query.to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&q);
    trees
        .iter()
        .filter(|t| t.title != "Program Manager")
        .any(|t| has(&t.title) || t.n.iter().any(|n| has(&n.n) || (!matches!(n.r.as_str(), "edit" | "combobox" | "document") && has(&n.v))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u32, r: &str, n: &str, v: &str, s: &str) -> Node {
        Node { id, r: r.into(), n: n.into(), v: v.into(), s: s.into() }
    }
    fn tree(n: Vec<Node>) -> Tree {
        Tree { rf: "w3".into(), title: "Untitled - Notepad".into(), focused: true, blank: false, n }
    }
    fn base() -> Vec<Node> {
        vec![node(12, "menuitem", "File", "", ""), node(15, "edit", "Text editor", "hello", "focused"), node(19, "checkbox", "Wrap", "", "on"), node(20, "button", "Bold", "", "off")]
    }

    #[test]
    fn gap_ignores_the_title_bar_and_sees_blank_pages() {
        let node = |r: &str, n: &str| Node { id: 1, r: r.into(), n: n.into(), v: String::new(), s: String::new() };
        let tree = |blank, n| [Tree { rf: "w1".into(), title: "Game".into(), focused: true, blank, n }];
        let dialog = || vec![node("button", "OK"), node("button", "Cancel"), node("text", "Sure?")];
        assert!(Seen::gap(&tree(false, vec![node("button", "Minimize"), node("button", "Close"), node("pane", "")])).is_some());
        assert!(Seen::gap(&tree(false, dialog())).is_none());
        assert!(Seen::gap(&tree(true, dialog())).is_some_and(|w| w.contains("web page")));
    }

    #[test]
    fn full_then_changes() {
        let mut seen = Seen::default();
        let first = seen.render(&[tree(base())], false, 150);
        assert_eq!(first, "win w3 \"Untitled - Notepad\" focused\ne12 menuitem \"File\"\ne15 edit \"Text editor\" =\"hello\" focused\ne19 checkbox \"Wrap\" on\ne20 button \"Bold\" off\n");
        assert_eq!(seen.render(&[tree(base())], false, 150), "w3 no changes\n");
        let mut n = base();
        n[1].v = "hello world".into();
        n.remove(2);
        n.push(node(41, "button", "Save", "", ""));
        assert_eq!(seen.render(&[tree(n)], false, 150), "w3 changes\n~ e15 =\"hello world\" focused\n+ e41 button \"Save\"\n- e19\n");
    }

    #[test]
    fn full_when_asked_or_window_changes() {
        let mut seen = Seen::default();
        seen.render(&[tree(base())], false, 150);
        assert!(seen.render(&[tree(base())], true, 150).contains("e12 menuitem"));
        let mut other = tree(base());
        other.rf = "w4".into();
        assert!(seen.render(&[other], false, 150).starts_with("win w4"));
        // Back to w3: named again, but not repeated.
        assert_eq!(seen.render(&[tree(base())], false, 150), "win w3 \"Untitled - Notepad\" focused no changes\n");
    }

    #[test]
    fn truncates_and_escapes() {
        let mut seen = Seen::default();
        assert!(seen.render(&[tree(base())], true, 2).ends_with("... 2 more; use find, or look with a larger max\n"));
        assert_eq!(quote("a\r\n\"b\""), "\"a\\n\\\"b\\\"\"");
        assert_eq!(quote("a\rb"), "\"a\\nb\"");
        assert!(quote(&"x".repeat(300)).ends_with("...(300 chars)"));
    }

    #[test]
    fn typed_commands_and_desktop_icons_do_not_count_as_opened() {
        let t = |title: &str, n| [Tree { rf: "w1".into(), title: title.into(), focused: true, blank: false, n }];
        assert!(!appeared(&t("Run", vec![node(1, "combobox", "Open:", "notepad a.txt", ""), node(2, "edit", "Open:", "notepad a.txt", "")]), "notepad"));
        assert!(!appeared(&t("Program Manager", vec![node(1, "listitem", "Google Chrome", "", "")]), "chrome"));
        assert!(appeared(&t("a.txt - Notepad", vec![]), "notepad"));
        assert!(appeared(&t("Folder", vec![node(1, "listitem", "a.txt", "2 KB", "")]), "2 kb"));
    }

    #[test]
    fn ocr_lines_have_positions() {
        let o = |n: usize| Ocr { lang: "en-US".into(), lines: (0..n).map(|i| OcrLine { at: [5, i as i32], t: format!("a\n{i}") }).collect() };
        assert_eq!(ocr(&o(0), 9), "no text recognized\n");
        assert_eq!(ocr(&o(2), 9), "ocr en-US, may misread\n[5,0] a 0\n[5,1] a 1\n");
        assert!(ocr(&o(3), 1).ends_with("[5,0] a 0\n... 2 more; use a larger max or a smaller scope\n"));
    }

    #[test]
    fn automatic_ocr_adds_only_what_is_new() {
        let o = |l: &[(i32, &str)]| Ocr { lang: "en-US".into(), lines: l.iter().map(|(y, t)| OcrLine { at: [5, *y], t: (*t).into() }).collect() };
        let t = [tree(base())];
        let (s, old) = ocr_added(o(&[(1, "Untitled - Notepad"), (2, "File"), (3, "Score: 10"), (4, "1")]), &t, None, 9);
        assert_eq!(s, "ocr en-US, may misread\n[5,3] Score: 10\n[5,4] 1\n");
        assert_eq!(ocr_added(o(&[(4, "Score: 10"), (4, "1")]), &t, Some(&old), 9).0, "ocr no changes\n");
        assert_eq!(ocr_added(o(&[(3, "Score: 10"), (4, "1"), (9, "Won")]), &t, Some(&old), 9).0, "ocr changes\n+ [5,9] Won\n");
        assert_eq!(ocr_added(o(&[(2, "File")]), &t, None, 9).0, "");
        let mut b = o(&[(110, "x"), (110, "7"), (200, "x")]);
        b.drop_title_buttons(100);
        assert_eq!(b.lines.iter().map(|l| l.t.as_str()).collect::<Vec<_>>(), ["7", "x"]);
    }

    #[test]
    fn finds_by_name_value_and_role() {
        let t = [tree(base())];
        assert_eq!(find(&t, "HELLO", "").len(), 1);
        assert_eq!(find(&t, "", "button").len(), 1);
        assert!(find(&t, "file", "button").is_empty());
    }
}
