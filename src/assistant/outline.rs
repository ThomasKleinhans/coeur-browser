//! Turns the accessibility tree of Chromium into a short text. Controls get a
//! reference that stays the same as long as the document does.
use super::line;
use serde_json::Value;
use std::collections::HashMap;

/// Longest answer, in characters. The rest is asked for separately.
pub const PAGE: usize = 20_000;
const NAME: usize = 300;

#[derive(Default)]
pub struct Refs {
    known: HashMap<i64, u32>,
    nodes: HashMap<u32, i64>,
    last: u32,
}

impl Refs {
    fn give(&mut self, node: i64) -> u32 {
        *self.known.entry(node).or_insert_with(|| {
            self.last += 1;
            self.nodes.insert(self.last, node);
            self.last
        })
    }

    pub fn node(&self, reference: &str) -> Option<i64> {
        let number = reference
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']');
        self.nodes
            .get(&number.strip_prefix('e')?.parse().ok()?)
            .copied()
    }

    /// Numbers are never used twice, so that an old one is noticed.
    pub fn forget(&mut self) {
        self.known.clear();
        self.nodes.clear();
    }
}

fn is_control(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "link"
            | "textbox"
            | "searchbox"
            | "checkbox"
            | "radio"
            | "combobox"
            | "listbox"
            | "option"
            | "menuitem"
            | "menuitemcheckbox"
            | "menuitemradio"
            | "tab"
            | "switch"
            | "slider"
            | "spinbutton"
            | "treeitem"
            | "DisclosureTriangle"
            | "ColorWell"
            | "Date"
            | "DateTime"
            | "InputTime"
            | "PopUpButton"
    )
}

/// Only holds other things. Its own line would say nothing.
fn is_plain(role: &str) -> bool {
    matches!(
        role,
        "" | "generic"
            | "none"
            | "RootWebArea"
            | "paragraph"
            | "LayoutTable"
            | "LayoutTableRow"
            | "LayoutTableCell"
            | "group"
            | "Section"
            | "LabelText"
            | "strong"
            | "emphasis"
            | "rowgroup"
            | "listitem"
            | "ListMarker"
            | "MenuListPopup"
            | "Iframe"
            | "superscript"
            | "subscript"
            | "time"
            | "code"
            | "article"
            | "region"
            | "main"
            | "banner"
            | "contentinfo"
            | "complementary"
            | "figure"
            | "list"
            | "Abbr"
            | "blockquote"
            | "gridcell"
            | "cell"
            | "Canvas"
            | "Pre"
            | "mark"
    )
}

struct Writer<'a> {
    nodes: HashMap<&'a str, &'a Value>,
    refs: &'a mut Refs,
    lines: Vec<String>,
    /// Text of neighbours, on its way to one line.
    text: String,
    controls: bool,
}

fn field<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key]["value"].as_str().unwrap_or_default()
}

impl<'a> Writer<'a> {
    fn flush(&mut self, depth: usize) {
        let text = line(&self.text, 4000);
        self.text.clear();
        if !text.is_empty() && !self.controls {
            self.lines.push(format!("{}{text}", "  ".repeat(depth)));
        }
    }

    fn children(&mut self, node: &'a Value, depth: usize, level: usize) {
        for id in node["childIds"].as_array().into_iter().flatten() {
            if let Some(child) = id.as_str().and_then(|id| self.nodes.get(id)).copied() {
                self.node(child, depth, level + 1);
            }
        }
    }

    fn node(&mut self, node: &'a Value, depth: usize, level: usize) {
        // A page can nest without end. The stack cannot.
        if level > 400 {
            return;
        }
        let role = field(node, "role");
        let name = field(node, "name");
        if node["ignored"] == true {
            return self.children(node, depth, level);
        }
        if role == "StaticText" {
            self.text.push_str(name);
            return;
        }
        if matches!(role, "InlineTextBox" | "LineBreak") {
            self.text.push(' ');
            return;
        }
        let block = !matches!(
            role,
            "strong" | "emphasis" | "code" | "time" | "generic" | "mark"
        );
        if is_plain(role) {
            if block {
                self.flush(depth);
            }
            self.children(node, depth, level);
            if block {
                self.flush(depth);
            }
            return;
        }
        self.flush(depth);
        let control = is_control(role);
        let role = match role {
            "DisclosureTriangle" => "disclosure",
            "PopUpButton" => "combobox",
            "Date" => "date",
            "DateTime" => "date and time",
            "InputTime" => "time",
            other => other,
        };
        let mut entry = String::new();
        if let Some(id) = node["backendDOMNodeId"].as_i64().filter(|_| control) {
            entry = format!("[e{}] ", self.refs.give(id));
        }
        entry += role;
        let mut short = line(name, NAME);
        if short.is_empty() && matches!(role, "image" | "img") {
            return;
        }
        // The content of a heading is its name, a cell can hold controls.
        if !short.is_empty() {
            short = short.replace('"', "'");
            entry += &format!(" \"{short}\"");
        }
        let value = match &node["value"]["value"] {
            Value::String(text) => line(text, NAME),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        };
        if !value.is_empty() {
            entry += &format!(" = \"{}\"", value.replace('"', "'"));
        }
        for property in node["properties"].as_array().into_iter().flatten() {
            let state = &property["value"]["value"];
            let name = property["name"].as_str().unwrap_or_default();
            let on = *state == true || *state == "true";
            match name {
                "level" => entry += &format!(" level {state}"),
                "disabled" | "checked" | "selected" | "required" | "focused" | "pressed" if on => {
                    entry += &format!(", {name}");
                }
                "checked" if *state == "mixed" => entry += ", partly checked",
                "expanded" => entry += if on { ", open" } else { ", closed" },
                "invalid" if on => entry += ", not valid",
                _ => {}
            }
        }
        if control || !self.controls {
            self.lines.push(format!("{}{entry}", "  ".repeat(depth)));
        }
        // Written as a whole. Its parts are of no use.
        if matches!(role, "date" | "date and time" | "time") {
            return;
        }
        let named = matches!(
            role,
            "button"
                | "link"
                | "heading"
                | "option"
                | "tab"
                | "menuitem"
                | "checkbox"
                | "radio"
                | "switch"
                | "textbox"
                | "searchbox"
                | "image"
                | "img"
        );
        // Whatever the name repeats is left out. Controls inside are not.
        let (before, start) = (self.controls, self.lines.len());
        self.controls |= named && !name.is_empty();
        self.children(node, depth + 1, level);
        self.flush(depth + 1);
        self.controls = before;
        // Nothing but text cells: one line for the row.
        if role == "row"
            && self.lines[start..]
                .iter()
                .all(|l| !l.trim_start().starts_with('['))
        {
            let cells: Vec<_> = self
                .lines
                .drain(start..)
                .map(|l| l.trim().to_owned())
                .collect();
            if let Some(last) = self
                .lines
                .last_mut()
                .filter(|_| !cells.is_empty() && !before)
            {
                *last = format!("{}row: {}", "  ".repeat(depth), cells.join(" | "));
            }
        }
    }
}

/// Lines for the tree of one frame. With `controls`, only what can be used.
pub fn write(nodes: &[Value], refs: &mut Refs, controls: bool) -> Vec<String> {
    let index: HashMap<_, _> = nodes
        .iter()
        .filter_map(|node| Some((node["nodeId"].as_str()?, node)))
        .collect();
    let mut writer = Writer {
        nodes: index,
        refs,
        lines: Vec::new(),
        text: String::new(),
        controls,
    };
    if let Some(root) = nodes.iter().find(|node| node.get("parentId").is_none()) {
        writer.node(root, 0, 0);
        writer.flush(0);
    }
    writer.lines
}

/// The part that starts at a character, and where the next one starts.
pub fn part(text: &str, from: usize) -> (String, Option<usize>) {
    let mut end = from + PAGE;
    let rest: Vec<char> = text.chars().skip(from).take(PAGE + 1).collect();
    if rest.len() <= PAGE {
        return (rest.into_iter().collect(), None);
    }
    // Whole lines, unless one is longer than everything allowed.
    let cut = rest[..PAGE]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(PAGE, |at| at + 1);
    end = end - PAGE + cut;
    (rest[..cut].iter().collect(), Some(end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(id: &str, parent: Option<&str>, role: &str, name: &str, children: &[&str]) -> Value {
        let mut node = json!({
            "nodeId": id, "role": {"value": role}, "name": {"value": name},
            "childIds": children, "backendDOMNodeId": id.parse::<i64>().unwrap() + 100,
        });
        if let Some(parent) = parent {
            node["parentId"] = parent.into();
        }
        node
    }

    #[test]
    fn controls_get_lasting_references_and_text_stays_short() {
        let mut check = node("6", Some("1"), "checkbox", "Remember", &[]);
        check["properties"] = json!([{"name": "checked", "value": {"value": "true"}}]);
        let nodes = [
            node("1", None, "RootWebArea", "Shop", &["2", "3", "5", "6", "7"]),
            node("2", Some("1"), "heading", "Our \"shop\"", &["8"]),
            node("3", Some("1"), "paragraph", "", &["4", "9"]),
            node("4", Some("3"), "StaticText", "Two ", &[]),
            node("5", Some("1"), "link", "Home", &["10"]),
            check,
            node("7", Some("1"), "image", "", &[]),
            node("8", Some("2"), "StaticText", "Our shop", &[]),
            node("9", Some("3"), "StaticText", "words", &[]),
            node("10", Some("5"), "StaticText", "Home", &[]),
        ];
        let mut refs = Refs::default();
        let lines = write(&nodes, &mut refs, false);
        assert_eq!(
            lines,
            [
                "heading \"Our 'shop'\"",
                "Two words",
                "[e1] link \"Home\"",
                "[e2] checkbox \"Remember\", checked"
            ]
        );
        assert_eq!(write(&nodes, &mut refs, true), lines[2..]);
        assert_eq!(refs.node("e2"), Some(106));
        assert_eq!(refs.node("[e1]"), Some(105));
        for bad in ["e3", "2", "e", ""] {
            assert_eq!(refs.node(bad), None, "{bad:?}");
        }
        refs.forget();
        assert_eq!(refs.node("e1"), None);
        assert_eq!(write(&nodes, &mut refs, true)[0], "[e3] link \"Home\"");
    }

    #[test]
    fn rows_of_text_take_one_line() {
        let nodes = [
            node("1", None, "table", "Prices", &["2"]),
            node("2", Some("1"), "row", "", &["3", "4"]),
            node("3", Some("2"), "cell", "Tea", &["5"]),
            node("4", Some("2"), "cell", "2 €", &["6"]),
            node("5", Some("3"), "StaticText", "Tea", &[]),
            node("6", Some("4"), "StaticText", "2 €", &[]),
        ];
        assert_eq!(
            write(&nodes, &mut Refs::default(), false),
            ["table \"Prices\"", "  row: Tea | 2 €"]
        );
    }

    #[test]
    fn a_tree_without_end_stops() {
        let mut root = node("1", None, "generic", "", &["1"]);
        root["childIds"] = json!(["1"]);
        assert!(write(&[root], &mut Refs::default(), false).is_empty());
    }

    #[test]
    fn long_pages_come_in_whole_lines() {
        let text = "é234567890\n".repeat(4000);
        let (first, next) = part(&text, 0);
        assert!(first.ends_with('\n') && first.chars().count() <= PAGE);
        let (second, last) = part(&text, next.unwrap());
        assert!(second.starts_with('é'));
        let (third, end) = part(&text, last.unwrap());
        assert_eq!(end, None);
        assert_eq!(first + &second + &third, text);
        assert_eq!(part("short", 0), ("short".into(), None));
        assert_eq!(part("short", 99), (String::new(), None));
    }
}
