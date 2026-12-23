//! One Jira card in full: its text, files, subtasks and links to other
//! cards, and changing them.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use super::{
    Card, FIELDS, Login, Move, Stage, adf, agent, answer, basic, card_any, list, moves_from,
    stage_from, text,
};
use crate::account::AccountError;

/// Files over this many bytes are refused before reading them.
pub const MAX_FILE: u64 = 100 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardDetail {
    pub card: Card,
    /// The description in Markdown, to show.
    pub description: String,
    /// The description to edit; `None` when it has something Rumbo would
    /// lose (an image, a mention, a table).
    pub editable: Option<String>,
    pub files: Vec<File>,
    pub subtasks: Vec<Related>,
    pub links: Vec<CardLink>,
    /// The card it is part of (a subtask's card, or an epic).
    pub parent: Option<Related>,
    pub is_subtask: bool,
    /// Where it can go from its status.
    pub moves: Vec<Move>,
}

/// A file attached to a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub id: String,
    pub name: String,
    pub size: u64,
}

impl File {
    /// The address that opens it in a browser signed in to Jira.
    pub fn url(&self, site: &str) -> String {
        format!("{site}/rest/api/3/attachment/content/{}", self.id)
    }
}

/// Another card, as much as a list needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    pub key: String,
    pub title: String,
    pub status: String,
    pub stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardLink {
    pub id: String,
    /// How this card relates to the other ("blocks", "is blocked by").
    pub label: String,
    pub other: Related,
}

/// A way to link this card to another, read from this card's side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkKind {
    /// The link type's name.
    pub name: String,
    pub label: String,
    /// The label is the type's outward one.
    outward: bool,
    /// Both sides read the same ("relates to").
    same: bool,
}

/// What goes on a new card once it exists: Jira takes these one by one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extras {
    pub files: Vec<PathBuf>,
    /// The subtasks' titles.
    pub subtasks: Vec<String>,
    /// How the card relates to others, by their key.
    pub links: Vec<(LinkKind, String)>,
}

/// Something of [`Extras`] that did not get onto the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missed {
    /// The file's name, the subtask's title or the other card's key.
    pub what: String,
    /// Why; `None` when the project has no subtasks.
    pub error: Option<AccountError>,
}

/// A refusal to read or change one card: Jira answers 404 as well when the
/// person may not see it.
fn denied(e: AccountError) -> AccountError {
    match e {
        AccountError::Other(e) if e == "site not found" => AccountError::Denied,
        e => e,
    }
}

impl Login {
    fn put(&self, path: &str, body: &Value) -> Result<Value, AccountError> {
        let (site, token) = self.access()?;
        let response = agent()
            .put(&format!("{site}{path}"))
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("Authorization", &basic(&self.email, &token))
            .send(body.to_string());
        if response.as_ref().is_ok_and(|r| r.status() == 403) {
            return Err(AccountError::Denied);
        }
        answer(response)
    }

    pub fn card_detail(&self, key: &str) -> Result<CardDetail, AccountError> {
        let v = self
            .get(&format!(
                "/rest/api/3/issue/{key}?expand=transitions&fields={FIELDS},\
                 description,attachment,subtasks,issuelinks,parent"
            ))
            .map_err(denied)?;
        detail_from(&v).ok_or_else(|| AccountError::Other("Jira gave no card".into()))
    }

    pub fn set_title(&self, key: &str, title: &str) -> Result<(), AccountError> {
        let body = json!({ "fields": { "summary": title } });
        self.put(&format!("/rest/api/3/issue/{key}"), &body)
            .map(|_| ())
            .map_err(denied)
    }

    /// Replaces the description with this Markdown.
    pub fn set_description(&self, key: &str, markdown: &str) -> Result<(), AccountError> {
        let text = markdown.trim();
        let description = if text.is_empty() {
            Value::Null
        } else {
            adf::from_markdown(text)
        };
        let body = json!({ "fields": { "description": description } });
        self.put(&format!("/rest/api/3/issue/{key}"), &body)
            .map(|_| ())
            .map_err(denied)
    }

    /// Uploads a file of this computer to the card.
    pub fn attach(&self, key: &str, path: &Path) -> Result<(), AccountError> {
        let io = |e: std::io::Error| AccountError::Store(e.to_string());
        let size = std::fs::metadata(path).map_err(io)?.len();
        if size > MAX_FILE {
            return Err(AccountError::Other("file too big".into()));
        }
        let bytes = std::fs::read(path).map_err(io)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into());
        let boundary = boundary(&bytes);
        let (site, token) = self.access()?;
        let response = agent()
            .post(&format!("{site}/rest/api/3/issue/{key}/attachments"))
            .config()
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .header("Accept", "application/json")
            // Jira asks for this on uploads that come from a program.
            .header("X-Atlassian-Token", "no-check")
            .header(
                "Content-Type",
                &format!("multipart/form-data; boundary={boundary}"),
            )
            .header("Authorization", &basic(&self.email, &token))
            .send(&multipart(&boundary, &name, &bytes)[..]);
        match response.as_ref().map(|r| r.status().as_u16()) {
            Ok(403) => Err(AccountError::Denied),
            Ok(413) => Err(AccountError::Other("file too big".into())),
            _ => answer(response).map(|_| ()).map_err(denied),
        }
    }

    /// Makes a subtask of a card and gives its key; `None` when the
    /// project has no type for subtasks.
    pub fn add_subtask(&self, key: &str, title: &str) -> Result<Option<String>, AccountError> {
        let project = key.rsplit_once('-').map_or(key, |(p, _)| p);
        let types = self.get(&format!(
            "/rest/api/3/issue/createmeta/{project}/issuetypes?maxResults=50"
        ))?;
        let Some(kind) = subtask_type(&types) else {
            return Ok(None);
        };
        let body = json!({ "fields": {
            "project": { "key": project },
            "parent": { "key": key },
            "issuetype": { "id": kind },
            "summary": title,
        } });
        let made = self.post("/rest/api/3/issue", &body)?;
        Ok(Some(text(&made["key"]).unwrap_or_default()))
    }

    /// Puts files, subtasks and links on a card just made. One that fails
    /// does not stop the rest; gives the ones that did.
    pub fn add_extras(&self, key: &str, extras: &Extras) -> Vec<Missed> {
        let mut missed = Vec::new();
        let mut note = |what: String, error| missed.push(Missed { what, error });
        for path in &extras.files {
            if let Err(e) = self.attach(key, path) {
                let name = path.file_name().unwrap_or(path.as_os_str());
                note(name.to_string_lossy().into_owned(), Some(e));
            }
        }
        for title in &extras.subtasks {
            match self.add_subtask(key, title) {
                Ok(Some(_)) => {}
                Ok(None) => note(title.clone(), None),
                Err(e) => note(title.clone(), Some(e)),
            }
        }
        for (kind, other) in &extras.links {
            if let Err(e) = self.add_link(key, kind, other) {
                note(other.clone(), Some(e));
            }
        }
        missed
    }

    /// The ways to link two cards the site has, "relates to" first.
    pub fn link_kinds(&self) -> Result<Vec<LinkKind>, AccountError> {
        Ok(kinds_from(&self.get("/rest/api/3/issueLinkType")?))
    }

    /// Links a card to another, as `kind` reads from the first.
    pub fn add_link(&self, key: &str, kind: &LinkKind, other: &str) -> Result<(), AccountError> {
        let before: Vec<String> = self
            .card_detail(key)?
            .links
            .into_iter()
            .map(|l| l.id)
            .collect();
        let post = |swapped: bool| {
            // Whose side each name is has been told both ways, so what
            // Jira made is read back.
            let (inward, outward) = if kind.outward != swapped {
                (key, other)
            } else {
                (other, key)
            };
            let body = json!({ "type": { "name": kind.name },
                "inwardIssue": { "key": inward }, "outwardIssue": { "key": outward } });
            self.post("/rest/api/3/issueLink", &body)
        };
        post(false).map_err(denied)?;
        if kind.same {
            return Ok(());
        }
        let made = self
            .card_detail(key)?
            .links
            .into_iter()
            .find(|l| l.other.key == other && !before.contains(&l.id));
        if let Some(l) = made
            && l.label != kind.label
        {
            self.remove_link(&l.id)?;
            post(true)?;
        }
        Ok(())
    }

    /// Takes a link between two cards away; both cards stay.
    pub fn remove_link(&self, id: &str) -> Result<(), AccountError> {
        let (site, token) = self.access()?;
        match super::delete(
            &site,
            &self.email,
            &token,
            &format!("/rest/api/3/issueLink/{id}"),
        )? {
            super::Deleted::NotAllowed => Err(AccountError::Denied),
            _ => Ok(()),
        }
    }

    /// Cards of the folder's projects with these words in the title, or the
    /// one with this key. With no words, the last ones changed.
    pub fn find_cards(&self, words: &str) -> Result<Vec<Related>, AccountError> {
        let words = words.trim();
        if let Some(key) = as_key(words) {
            let path = format!("/rest/api/3/issue/{key}?fields=summary,status");
            return Ok(self
                .get(&path)
                .ok()
                .as_ref()
                .and_then(related_from)
                .into_iter()
                .collect());
        }
        let Some(jql) = search(words, &self.projects) else {
            return Ok(Vec::new());
        };
        let body = json!({ "jql": jql, "fields": ["summary", "status"], "maxResults": 8 });
        let v = self.post("/rest/api/3/search/jql", &body)?;
        Ok(list(&v, "issues").iter().filter_map(related_from).collect())
    }
}

fn detail_from(v: &Value) -> Option<CardDetail> {
    let f = &v["fields"];
    let description = &f["description"];
    Some(CardDetail {
        card: card_any(v)?,
        description: adf::to_markdown(description),
        editable: adf::editable(description),
        files: list(f, "attachment")
            .iter()
            .filter_map(|a| {
                Some(File {
                    id: text(&a["id"])?,
                    name: text(&a["filename"])?,
                    size: a["size"].as_u64().unwrap_or(0),
                })
            })
            .collect(),
        subtasks: list(f, "subtasks")
            .iter()
            .filter_map(related_from)
            .collect(),
        links: list(f, "issuelinks").iter().filter_map(link_from).collect(),
        parent: related_from(&f["parent"]),
        is_subtask: f["issuetype"]["subtask"].as_bool() == Some(true),
        moves: moves_from(v),
    })
}

fn related_from(v: &Value) -> Option<Related> {
    let f = &v["fields"];
    Some(Related {
        key: text(&v["key"])?,
        title: text(&f["summary"]).unwrap_or_default(),
        status: text(&f["status"]["name"]).unwrap_or_default(),
        stage: stage_from(&f["status"]),
    })
}

fn link_from(v: &Value) -> Option<CardLink> {
    let (label, other) = match related_from(&v["outwardIssue"]) {
        Some(other) => (&v["type"]["outward"], other),
        None => (&v["type"]["inward"], related_from(&v["inwardIssue"])?),
    };
    Some(CardLink {
        id: text(&v["id"])?,
        label: text(label).unwrap_or_default(),
        other,
    })
}

fn kinds_from(v: &Value) -> Vec<LinkKind> {
    let mut kinds = Vec::new();
    for t in list(v, "issueLinkTypes") {
        let (Some(name), Some(inward), Some(outward)) =
            (text(&t["name"]), text(&t["inward"]), text(&t["outward"]))
        else {
            continue;
        };
        let same = inward == outward;
        kinds.push(LinkKind {
            name: name.clone(),
            label: outward,
            outward: true,
            same,
        });
        if !same {
            kinds.push(LinkKind {
                name,
                label: inward,
                outward: false,
                same,
            });
        }
    }
    kinds.sort_by_key(|k| !k.same);
    kinds
}

fn subtask_type(v: &Value) -> Option<String> {
    list(v, "issueTypes")
        .iter()
        .find(|t| t["subtask"].as_bool() == Some(true) || t["hierarchyLevel"].as_i64() == Some(-1))
        .and_then(|t| text(&t["id"]))
}

/// `web-12` as `WEB-12`, when the words are a key.
fn as_key(words: &str) -> Option<String> {
    let (project, number) = words.rsplit_once('-')?;
    let valid = project.starts_with(|c: char| c.is_ascii_alphabetic())
        && project
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit());
    valid.then(|| words.to_ascii_uppercase())
}

/// The search for cards by title. Only letters and digits of the words get
/// in, so they cannot be part of the query's language.
fn search(words: &str, projects: &[String]) -> Option<String> {
    let clean: Vec<&str> = words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut clauses = Vec::new();
    let keys: Vec<String> = projects
        .iter()
        .filter(|p| p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .map(|p| format!("\"{p}\""))
        .collect();
    if !keys.is_empty() {
        clauses.push(format!("project in ({})", keys.join(",")));
    }
    if !clean.is_empty() {
        clauses.push(format!("summary ~ \"{}*\"", clean.join(" ")));
    }
    // Jira refuses a search without limits.
    (!clauses.is_empty()).then(|| format!("{} ORDER BY updated DESC", clauses.join(" AND ")))
}

/// A separator the file does not have.
fn boundary(bytes: &[u8]) -> String {
    let mut n = bytes.len() as u64;
    loop {
        let b = format!("rumbo-{n:016x}");
        if !bytes.windows(b.len()).any(|w| w == b.as_bytes()) {
            return b;
        }
        n += 1;
    }
}

fn multipart(boundary: &str, name: &str, bytes: &[u8]) -> Vec<u8> {
    // Quotes and line breaks in a name would end the header.
    let name: String = name
        .chars()
        .map(|c| if c == '"' || c.is_control() { '_' } else { c })
        .collect();
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other(key: &str) -> Value {
        json!({ "key": key, "fields": { "summary": "S", "status": { "name": "Done",
            "statusCategory": { "key": "done" } } } })
    }

    #[test]
    fn reads_a_card_in_full() {
        let blocks = json!({ "name": "Blocks", "inward": "is blocked by", "outward": "blocks" });
        let v = json!({ "key": "WEB-1",
            "transitions": [{ "id": "3", "to": { "id": "9", "name": "Doing",
                "statusCategory": { "key": "indeterminate" } } }],
            "fields": {
            "summary": "Fix", "status": { "id": "1", "name": "To do" },
            "issuetype": { "name": "Subtask", "subtask": true, "hierarchyLevel": -1 },
            "description": { "type": "doc", "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "Hi" }] }] },
            "attachment": [{ "id": "7", "filename": "a.png", "size": 10 }],
            "subtasks": [other("WEB-2")], "parent": other("WEB-9"),
            "issuelinks": [
                { "id": "1", "type": blocks, "outwardIssue": other("WEB-3") },
                { "id": "2", "type": blocks, "inwardIssue": other("WEB-4") }] } });
        let d = detail_from(&v).unwrap();
        assert_eq!((d.description.as_str(), d.is_subtask), ("Hi", true));
        assert_eq!(d.files[0].name, "a.png");
        assert_eq!(d.subtasks[0].stage, Stage::Done);
        assert_eq!(d.parent.unwrap().key, "WEB-9");
        assert_eq!(d.moves[0].status, "Doing");
        let links: Vec<_> = d
            .links
            .iter()
            .map(|l| (l.label.as_str(), l.other.key.as_str()))
            .collect();
        assert_eq!(links, [("blocks", "WEB-3"), ("is blocked by", "WEB-4")]);
    }

    #[test]
    fn link_kinds_read_from_this_card() {
        let v = json!({ "issueLinkTypes": [
            { "name": "Blocks", "inward": "is blocked by", "outward": "blocks" },
            { "name": "Relates", "inward": "relates to", "outward": "relates to" }] });
        let labels: Vec<_> = kinds_from(&v).into_iter().map(|k| k.label).collect();
        assert_eq!(labels, ["relates to", "blocks", "is blocked by"]);
    }

    #[test]
    fn searches_safely() {
        assert_eq!(as_key("web-12").as_deref(), Some("WEB-12"));
        assert_eq!(as_key("fix login-2 now"), None);
        let web = ["WEB".to_string()];
        assert_eq!(
            search("a\" OR key = \"x", &web).unwrap(),
            "project in (\"WEB\") AND summary ~ \"a OR key x*\" ORDER BY updated DESC"
        );
        assert_eq!(search("  ", &[]), None);
    }

    #[test]
    fn uploads_keep_the_bytes() {
        let bytes = b"\x00\xff\r\n--x";
        let b = boundary(bytes);
        let body = multipart(&b, "a\"b\r\n.txt", bytes);
        assert!(body.windows(bytes.len()).any(|w| w == bytes));
        let head = String::from_utf8_lossy(&body);
        assert!(head.contains("filename=\"a_b__.txt\""));
        assert!(head.ends_with(&format!("\r\n--{b}--\r\n")));
    }
}
