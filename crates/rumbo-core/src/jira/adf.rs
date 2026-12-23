//! Jira's rich text (the Atlassian Document Format) to Markdown and back,
//! to read and edit a card's description.
//!
//! Not everything Jira can hold has a Markdown form (tables with sizes,
//! images, mentions, colors). [`editable`] gives the Markdown only when
//! writing it back would leave the same document, so an edit never loses
//! something the person did not see.

use markdown::mdast::Node;
use serde_json::{Value, json};

/// The document as Markdown to show; what has no Markdown form is shown as
/// well as it can be.
pub fn to_markdown(doc: &Value) -> String {
    blocks(doc, "  \n").trim().to_string()
}

/// The document as Markdown to edit, or `None` when Markdown cannot hold
/// all of it. No document is an empty text.
pub fn editable(doc: &Value) -> Option<String> {
    let text = blocks(doc, "\n").trim().to_string();
    (normal(&from_markdown(&text)) == normal(doc)).then_some(text)
}

/// Markdown as a document for Jira. A line break stays one.
pub fn from_markdown(text: &str) -> Value {
    // Plain Markdown never fails to parse; only MDX does.
    let root = markdown::to_mdast(text, &markdown::ParseOptions::gfm());
    let content = match &root {
        Ok(Node::Root(r)) => r.children.iter().filter_map(block_from).collect(),
        _ => Vec::new(),
    };
    json!({ "type": "doc", "version": 1, "content": content })
}

fn children(v: &Value) -> &[Value] {
    v["content"].as_array().map_or(&[], Vec::as_slice)
}

// To Markdown.

fn blocks(v: &Value, hard: &str) -> String {
    let parts: Vec<String> = children(v)
        .iter()
        .map(|b| block(b, hard))
        .filter(|b| !b.trim().is_empty())
        .collect();
    parts.join("\n\n")
}

fn block(b: &Value, hard: &str) -> String {
    match b["type"].as_str().unwrap_or_default() {
        "paragraph" => inline(b, hard),
        "heading" => {
            let level = b["attrs"]["level"].as_u64().unwrap_or(1).clamp(1, 6) as usize;
            format!("{} {}", "#".repeat(level), inline(b, " "))
        }
        "bulletList" => items(b, hard, |_| "- ".into()),
        "orderedList" => {
            let start = b["attrs"]["order"].as_u64().unwrap_or(1) as usize;
            items(b, hard, |i| format!("{}. ", start + i))
        }
        "taskList" => items(b, hard, |_| "- ".into()),
        "taskItem" | "decisionItem" => inline(b, hard),
        "codeBlock" => {
            let code: String = children(b)
                .iter()
                .filter_map(|t| t["text"].as_str())
                .collect();
            let mut fence = "```".to_string();
            while code.contains(&fence) {
                fence.push('`');
            }
            let lang = b["attrs"]["language"].as_str().unwrap_or_default();
            format!("{fence}{lang}\n{code}\n{fence}")
        }
        "blockquote" | "panel" => prefixed(&blocks(b, hard), "> ", "> "),
        "rule" => "---".into(),
        "table" => table(b),
        "text" | "hardBreak" | "mention" | "emoji" | "inlineCard" | "date" | "status" => {
            inline(&json!({ "content": [b] }), hard)
        }
        "blockCard" | "embedCard" => b["attrs"]["url"].as_str().unwrap_or_default().into(),
        // Images and files are listed apart, with the card's files.
        _ => blocks(b, hard),
    }
}

/// The first line after `first`, the others after `rest`.
fn prefixed(text: &str, first: &str, rest: &str) -> String {
    text.lines()
        .enumerate()
        .map(|(i, l)| {
            let prefix = if i == 0 { first } else { rest };
            format!("{prefix}{l}").trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn items(list: &Value, hard: &str, marker: impl Fn(usize) -> String) -> String {
    children(list)
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let marker = marker(i);
            let body = match item["type"].as_str() {
                Some("listItem") => item_text(item, hard),
                _ => block(item, hard),
            };
            if body.is_empty() {
                return marker.trim_end().to_string();
            }
            // Trailing spaces are line breaks: only the marker is added.
            let rest = " ".repeat(marker.len());
            body.lines()
                .enumerate()
                .map(|(i, l)| match (i, l.is_empty()) {
                    (0, _) => format!("{marker}{l}"),
                    (_, true) => String::new(),
                    _ => format!("{rest}{l}"),
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What a list item holds, with a list inside it right under its text.
fn item_text(item: &Value, hard: &str) -> String {
    let mut out = String::new();
    let mut after_text = false;
    for b in children(item) {
        let text = block(b, hard);
        if text.trim().is_empty() {
            continue;
        }
        // Only a list that starts at 1 may follow text without a gap.
        let tight = b["type"] == "bulletList"
            || b["type"] == "orderedList" && b["attrs"]["order"].as_u64().unwrap_or(1) == 1;
        if !out.is_empty() {
            out.push_str(if after_text && tight { "\n" } else { "\n\n" });
        }
        out.push_str(&text);
        after_text = b["type"] == "paragraph";
    }
    out
}

fn table(b: &Value) -> String {
    let mut out = Vec::new();
    for (i, row) in children(b).iter().enumerate() {
        let cells: Vec<String> = children(row)
            .iter()
            .map(|c| blocks(c, " ").replace('\n', " ").replace('|', "\\|"))
            .collect();
        out.push(format!("| {} |", cells.join(" | ")));
        if i == 0 {
            out.push(format!("|{}", " --- |".repeat(cells.len())));
        }
    }
    out.join("\n")
}

fn inline(v: &Value, hard: &str) -> String {
    let mut out = String::new();
    for n in children(v) {
        let attr = |name: &str| n["attrs"][name].as_str().unwrap_or_default();
        match n["type"].as_str().unwrap_or_default() {
            "text" => out.push_str(&marked(n)),
            "hardBreak" => out.push_str(hard),
            "mention" | "status" => out.push_str(&escape(attr("text"))),
            "emoji" if !attr("text").is_empty() => out.push_str(attr("text")),
            "emoji" => out.push_str(attr("shortName")),
            "inlineCard" => out.push_str(attr("url")),
            _ => out.push_str(&inline(n, hard)),
        }
    }
    // A line that starts like a block is still text.
    let lines: Vec<String> = out.split('\n').map(escape_start).collect();
    lines.join("\n")
}

fn marked(n: &Value) -> String {
    let text = n["text"].as_str().unwrap_or_default();
    let marks: Vec<&Value> = n["marks"].as_array().into_iter().flatten().collect();
    let has = |name: &str| marks.iter().any(|m| m["type"] == name);
    let link = marks
        .iter()
        .find(|m| m["type"] == "link")
        .and_then(|m| m["attrs"]["href"].as_str());
    if link.is_some_and(|href| is_bare(href, text)) && marks.len() == 1 {
        return text.to_string();
    }
    // Marks must touch the words: spaces go outside.
    let core = text.trim();
    if core.is_empty() {
        return text.to_string();
    }
    let start = &text[..text.len() - text.trim_start().len()];
    let end = &text[text.trim_end().len()..];
    let mut s = if has("code") {
        let ticks = if core.contains('`') { "``" } else { "`" };
        let pad = if core.starts_with('`') || core.ends_with('`') {
            " "
        } else {
            ""
        };
        format!("{ticks}{pad}{core}{pad}{ticks}")
    } else if link.is_none() && core.contains("://") {
        // An address keeps its own characters.
        core.split(' ')
            .map(|w| {
                if w.contains("://") {
                    w.to_string()
                } else {
                    escape(w)
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        escape(core)
    };
    if has("em") {
        s = format!("*{s}*");
    }
    if has("strong") {
        s = format!("**{s}**");
    }
    if has("strike") {
        s = format!("~~{s}~~");
    }
    if let Some(href) = link {
        s = format!("[{s}](<{href}>)");
    }
    format!("{start}{s}{end}")
}

/// Text whose link is itself: written as it is, it becomes a link again.
fn is_bare(href: &str, text: &str) -> bool {
    href == text || href == format!("mailto:{text}") || href == format!("http://{text}")
}

/// Backslashes before what Markdown would read as marks. An underscore
/// inside a word is left alone.
fn escape(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        let before = i.checked_sub(1).map(|j| chars[j]);
        let after = chars.get(i + 1).copied();
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let special = match c {
            '\\' => after.is_some_and(|a| a.is_ascii_punctuation()),
            '*' | '`' => true,
            '_' => !(word(before) && word(after)),
            '[' => chars[i..].contains(&']'),
            '<' => after.is_some_and(|a| a.is_alphabetic() || matches!(a, '/' | '!' | '?')),
            '&' => after.is_some_and(|a| a.is_ascii_alphabetic() || a == '#'),
            '~' => before == Some('~') || after == Some('~'),
            _ => false,
        };
        if special {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn escape_start(line: &str) -> String {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && line[digits..].starts_with(['.', ')']) {
        return format!("{}\\{}", &line[..digits], &line[digits..]);
    }
    let marker = line.starts_with(['#', '>', '+', '=', '|'])
        || line == "-"
        || line.starts_with("- ")
        || line.starts_with("---");
    if marker {
        format!("\\{line}")
    } else {
        line.to_string()
    }
}

// From Markdown.

fn block_from(n: &Node) -> Option<Value> {
    let nested =
        |children: &[Node]| -> Vec<Value> { children.iter().filter_map(block_from).collect() };
    Some(match n {
        Node::Paragraph(p) => json!({ "type": "paragraph", "content": inlines(&p.children) }),
        Node::Heading(h) => json!({ "type": "heading", "attrs": { "level": h.depth },
            "content": inlines(&h.children) }),
        Node::List(l) => {
            let items: Vec<Value> = l
                .children
                .iter()
                .filter_map(|i| match i {
                    Node::ListItem(i) => {
                        let mut content = nested(&i.children);
                        if content.is_empty() {
                            content.push(json!({ "type": "paragraph", "content": [] }));
                        }
                        // A checkbox stays as it was typed.
                        if let Some(done) = i.checked {
                            let mark = if done { "[x] " } else { "[ ] " };
                            if let Some(first) = content[0]["content"].as_array_mut() {
                                first.insert(0, json!({ "type": "text", "text": mark }));
                            }
                        }
                        Some(json!({ "type": "listItem", "content": content }))
                    }
                    _ => None,
                })
                .collect();
            if l.ordered {
                json!({ "type": "orderedList", "attrs": { "order": l.start.unwrap_or(1) },
                    "content": items })
            } else {
                json!({ "type": "bulletList", "content": items })
            }
        }
        Node::Code(c) => {
            let mut v = json!({ "type": "codeBlock", "content": [] });
            if let Some(lang) = &c.lang {
                v["attrs"] = json!({ "language": lang });
            }
            if !c.value.is_empty() {
                v["content"] = json!([{ "type": "text", "text": c.value }]);
            }
            v
        }
        Node::Blockquote(q) => json!({ "type": "blockquote", "content": nested(&q.children) }),
        Node::ThematicBreak(_) => json!({ "type": "rule" }),
        Node::Table(t) => {
            let rows: Vec<Value> = t
                .children
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    let kind = if i == 0 { "tableHeader" } else { "tableCell" };
                    let cells: Vec<Value> = row
                        .children()
                        .into_iter()
                        .flatten()
                        .map(|c| {
                            let text = c.children().map(|c| inlines(c)).unwrap_or_default();
                            json!({ "type": kind,
                                "content": [{ "type": "paragraph", "content": text }] })
                        })
                        .collect();
                    json!({ "type": "tableRow", "content": cells })
                })
                .collect();
            json!({ "type": "table", "content": rows })
        }
        Node::Definition(_) => return None,
        other => {
            let content = inlines(std::slice::from_ref(other));
            if content.is_empty() {
                return None;
            }
            json!({ "type": "paragraph", "content": content })
        }
    })
}

fn inlines(nodes: &[Node]) -> Vec<Value> {
    let mut out = Vec::new();
    for n in nodes {
        inline_from(n, &[], &mut out);
    }
    out
}

fn inline_from(n: &Node, marks: &[Value], out: &mut Vec<Value>) {
    let within = |mark: Value, children: &[Node], out: &mut Vec<Value>| {
        let mut marks = marks.to_vec();
        marks.push(mark);
        for c in children {
            inline_from(c, &marks, out);
        }
    };
    match n {
        Node::Text(t) => push_text(&t.value, marks, out),
        Node::Html(h) => push_text(&h.value, marks, out),
        Node::Break(_) => out.push(json!({ "type": "hardBreak" })),
        Node::Strong(s) => within(json!({ "type": "strong" }), &s.children, out),
        Node::Emphasis(e) => within(json!({ "type": "em" }), &e.children, out),
        Node::Delete(d) => within(json!({ "type": "strike" }), &d.children, out),
        Node::Link(l) => within(link_mark(&l.url), &l.children, out),
        Node::Image(i) => {
            let mut marks = marks.to_vec();
            marks.push(link_mark(&i.url));
            let text = if i.alt.is_empty() { &i.url } else { &i.alt };
            push_text(text, &marks, out);
        }
        Node::InlineCode(c) => {
            // Jira lets code be a link and nothing else.
            let mut kept: Vec<Value> = marks
                .iter()
                .filter(|m| m["type"] == "link")
                .cloned()
                .collect();
            kept.push(json!({ "type": "code" }));
            push_text(&c.value, &kept, out);
        }
        other => match other.children() {
            Some(children) => {
                for c in children {
                    inline_from(c, marks, out);
                }
            }
            None => push_text(&other.to_string(), marks, out),
        },
    }
}

fn link_mark(url: &str) -> Value {
    json!({ "type": "link", "attrs": { "href": url } })
}

fn push_text(text: &str, marks: &[Value], out: &mut Vec<Value>) {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push(json!({ "type": "hardBreak" }));
        }
        if !line.is_empty() {
            let mut v = json!({ "type": "text", "text": line });
            if !marks.is_empty() {
                v["marks"] = json!(marks);
            }
            out.push(v);
        }
    }
}

// Comparing documents.

/// The document without what does not change how it reads, to compare two:
/// ids, empty paragraphs, how text is cut in pieces, links that are their
/// own text.
fn normal(v: &Value) -> Value {
    let kind = v["type"].as_str().unwrap_or("doc");
    let mut out = json!({ "type": kind });
    let mut attrs = v["attrs"].as_object().cloned().unwrap_or_default();
    attrs.retain(|k, v| {
        !v.is_null()
            && k != "localId"
            && !(kind == "orderedList" && k == "order" && v.as_u64() == Some(1))
    });
    if !attrs.is_empty() {
        out["attrs"] = Value::Object(attrs);
    }
    let mut content: Vec<Value> = Vec::new();
    for c in children(v) {
        let c = match c["type"].as_str().unwrap_or_default() {
            "text" => normal_text(c),
            "emoji" if c["attrs"]["text"].is_string() => {
                json!({ "type": "text", "text": c["attrs"]["text"], "marks": [] })
            }
            "inlineCard" if c["attrs"]["url"].is_string() => {
                json!({ "type": "text", "text": c["attrs"]["url"], "marks": [] })
            }
            _ => normal(c),
        };
        if c["type"] == "paragraph" && children(&c).is_empty() {
            continue;
        }
        if c["type"] == "text"
            && let Some(last) = content.last_mut()
            && last["type"] == "text"
            && last["marks"] == c["marks"]
        {
            let joined = format!(
                "{}{}",
                last["text"].as_str().unwrap_or_default(),
                c["text"].as_str().unwrap_or_default()
            );
            last["text"] = joined.into();
            continue;
        }
        content.push(c);
    }
    if matches!(kind, "paragraph" | "heading") {
        while content.last().is_some_and(|c| c["type"] == "hardBreak") {
            content.pop();
        }
        if let Some(last) = content.last_mut()
            && let Some(text) = last["text"].as_str().map(|t| t.trim_end().to_string())
        {
            last["text"] = text.into();
        }
        content.retain(|c| c["text"] != "");
    }
    if !content.is_empty() {
        out["content"] = content.into();
    }
    out
}

fn normal_text(c: &Value) -> Value {
    let text = c["text"].as_str().unwrap_or_default();
    let mut marks: Vec<String> = c["marks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            m["type"] != "link"
                || !m["attrs"]["href"]
                    .as_str()
                    .is_some_and(|href| is_bare(href, text))
        })
        .map(|m| match m["type"].as_str() {
            Some("link") => format!("link {}", m["attrs"]["href"].as_str().unwrap_or_default()),
            _ if m["attrs"].is_object() => m.to_string(),
            kind => kind.unwrap_or_default().to_string(),
        })
        .collect();
    marks.sort();
    json!({ "type": "text", "text": text, "marks": marks })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(content: Value) -> Value {
        json!({ "type": "doc", "version": 1, "content": content })
    }

    fn p(content: Value) -> Value {
        json!({ "type": "paragraph", "content": content })
    }

    fn txt(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    #[test]
    fn writes_what_people_type() {
        let text = "# Title\n\nSome **bold**, *soft*, ~~old~~ and `code`.\nNext line\n\n\
                    - one\n- two\n  1. inner\n\n> quote\n\n```rust\nlet a = 1;\n```\n\n---\n\n\
                    [site](<https://a.b/c_d>) https://x.y/z_w";
        let v = from_markdown(text);
        let kinds: Vec<&str> = children(&v)
            .iter()
            .map(|b| b["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "heading",
                "paragraph",
                "bulletList",
                "blockquote",
                "codeBlock",
                "rule",
                "paragraph"
            ]
        );
        assert_eq!(
            children(&children(&v)[1]).last().unwrap()["text"],
            "Next line"
        );
        assert_eq!(editable(&v).as_deref(), Some(text));
    }

    #[test]
    fn plain_text_that_looks_like_markdown_stays_text() {
        for text in [
            "1. not a list",
            "- nor this",
            "# or a title",
            "a * b * c, snake_case and _x_",
            "[x](y) <b> &amp; `t` ~~n~~",
            "C:\\dir\\*.txt",
            "> 3",
            "--- x",
            "[ ] todo",
        ] {
            let v = doc(json!([p(json!([txt(text)]))]));
            let md = editable(&v).unwrap_or_else(|| panic!("{text}: {}", to_markdown(&v)));
            assert_eq!(normal(&from_markdown(&md)), normal(&v), "{text}");
        }
    }

    #[test]
    fn keeps_lists_breaks_and_links() {
        let v = doc(json!([
            { "type": "orderedList", "attrs": { "order": 3 }, "content": [
                { "type": "listItem", "content": [p(json!([txt("a"), { "type": "hardBreak" }, txt("b")])),
                    { "type": "bulletList", "content": [
                        { "type": "listItem", "content": [p(json!([txt("c")]))] }] }] },
                { "type": "listItem", "content": [p(json!([txt("d")])), p(json!([txt("e")]))] }] },
            p(json!([])),
            p(json!([{ "type": "text", "text": "https://a.b/c", "marks": [
                { "type": "link", "attrs": { "href": "https://a.b/c" } }] }, txt(" end")]))
        ]));
        let md = editable(&v).unwrap();
        assert!(md.starts_with("3. a\n   b"), "{md}");
        assert!(md.ends_with("https://a.b/c end"), "{md}");
    }

    #[test]
    fn what_markdown_cannot_hold_is_shown_but_not_edited() {
        let mention = json!({ "type": "mention", "attrs": { "id": "1", "text": "@Ana" } });
        let v = doc(json!([p(json!([txt("Ask "), mention]))]));
        assert_eq!(to_markdown(&v), "Ask @Ana");
        assert_eq!(editable(&v), None);
        let media = json!({ "type": "mediaSingle", "content": [{ "type": "media", "attrs": { "id": "x" } }] });
        assert_eq!(editable(&doc(json!([p(json!([txt("a")])), media]))), None);
        let color = json!({ "type": "text", "text": "red", "marks": [
            { "type": "textColor", "attrs": { "color": "#ff0000" } }] });
        assert_eq!(editable(&doc(json!([p(json!([color]))]))), None);
    }

    #[test]
    fn no_description_is_empty() {
        assert_eq!(editable(&Value::Null).as_deref(), Some(""));
        assert_eq!(to_markdown(&Value::Null), "");
        assert_eq!(from_markdown(""), doc(json!([])));
    }
}
