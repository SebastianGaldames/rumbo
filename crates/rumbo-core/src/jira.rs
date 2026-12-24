//! Jira Cloud: connecting with an email and an API token.
//!
//! The token is kept only in the system's credential store, one entry per
//! site and email (`jira/<host>/<email>`); the settings keep the site and
//! the email. Rumbo calls Jira only when the person connects or uses the
//! tasks they connected it for.
//!
//! For tests and screenshots, `RUMBO_JIRA_FAKE=http://127.0.0.1:<port>`
//! sends every request of a [`Login`] to a server on this computer with a
//! made-up token, never to Jira and never with a real one.

use serde_json::Value;

mod adf;
pub mod card;

use crate::account::{AccountError, Store, SystemStore, agent};

/// Where to create an API token for Jira Cloud.
pub const TOKEN_URL: &str = "https://id.atlassian.com/manage-profile/security/api-tokens";

/// Who the token belongs to, as Jira says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JiraUser {
    pub name: String,
    pub account_id: String,
}

/// A site as the person typed it (`acme`, `acme.atlassian.net` or an
/// address copied from the browser) as its base address
/// (`https://acme.atlassian.net`). Only Jira Cloud sites.
pub fn normalize_site(input: &str) -> Option<String> {
    let s = input.trim().to_ascii_lowercase();
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(&s);
    let host = s.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if host.contains('.') {
        host.to_string()
    } else {
        format!("{host}.atlassian.net")
    };
    let cloud = host.ends_with(".atlassian.net") || host.ends_with(".jira.com");
    let name = host.split('.').next().unwrap_or_default();
    let valid_name =
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (cloud && valid_name).then(|| format!("https://{host}"))
}

/// The credential store entry of a site's token for one email.
fn token_key(site: &str, email: &str) -> String {
    let host = site.trim_start_matches("https://");
    format!("jira/{host}/{}", email.trim().to_lowercase())
}

/// `Basic` authorization for an email and a token.
fn basic(email: &str, token: &str) -> String {
    format!("Basic {}", base64(format!("{email}:{token}").as_bytes()))
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// GETs a Jira address with the email and token.
fn get(site: &str, email: &str, token: &str, path: &str) -> Result<Value, AccountError> {
    let response = agent()
        .get(&format!("{site}{path}"))
        .header("Accept", "application/json")
        .header("Authorization", &basic(email, token))
        .call();
    answer(response)
}

/// POSTs JSON to a Jira address. An empty answer is `Null`.
fn post(
    site: &str,
    email: &str,
    token: &str,
    path: &str,
    body: &Value,
) -> Result<Value, AccountError> {
    let response = agent()
        .post(&format!("{site}{path}"))
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("Authorization", &basic(email, token))
        .send(body.to_string());
    answer(response)
}

/// DELETEs a Jira address.
fn delete(site: &str, email: &str, token: &str, path: &str) -> Result<Deleted, AccountError> {
    let response = agent()
        .delete(&format!("{site}{path}"))
        .header("Accept", "application/json")
        .header("Authorization", &basic(email, token))
        .call();
    match response.as_ref().map(|r| r.status().as_u16()) {
        Ok(403) => Ok(Deleted::NotAllowed),
        Ok(404) => Ok(Deleted::Missing),
        _ => answer(response).map(|_| Deleted::Done),
    }
}

fn answer(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<Value, AccountError> {
    let mut response = response.map_err(|e| AccountError::Network(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| AccountError::Network(e.to_string()))?;
    match status {
        200..=299 if text.trim().is_empty() => Ok(Value::Null),
        200..=299 => serde_json::from_str(&text).map_err(|e| AccountError::Other(e.to_string())),
        400 => Err(AccountError::Other(refusal(&text))),
        401 | 403 => Err(AccountError::Unauthorized),
        404 => Err(AccountError::Other("site not found".into())),
        _ => Err(AccountError::Other(format!("Jira answered {status}"))),
    }
}

/// Why Jira refused a request, in its own words (a field it asks for).
fn refusal(text: &str) -> String {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let general = list(&v, "errorMessages").iter().filter_map(Value::as_str);
    let fields = v["errors"]
        .as_object()
        .into_iter()
        .flat_map(|o| o.values().filter_map(Value::as_str));
    let words: Vec<&str> = general.chain(fields).collect();
    if words.is_empty() {
        "Jira answered 400".into()
    } else {
        format!("Jira: {}", words.join(" "))
    }
}

fn user_from(v: &Value) -> Option<JiraUser> {
    Some(JiraUser {
        name: v.get("displayName")?.as_str()?.to_string(),
        account_id: v.get("accountId")?.as_str()?.to_string(),
    })
}

/// Checks the email and token with the site, then keeps the token in the
/// credential store. `site` is a base address from [`normalize_site`].
pub fn connect(site: &str, email: &str, token: &str) -> Result<JiraUser, AccountError> {
    let (email, token) = (email.trim(), token.trim());
    if email.is_empty() || token.is_empty() {
        return Err(AccountError::Unauthorized);
    }
    let me = get(site, email, token, "/rest/api/3/myself")?;
    let user =
        user_from(&me).ok_or_else(|| AccountError::Other("Jira did not say who you are".into()))?;
    SystemStore.set(&token_key(site, email), token)?;
    Ok(user)
}

/// The kept token of a site and email, if there is one.
pub fn token(site: &str, email: &str) -> Option<String> {
    token_in(&SystemStore, site, email)
}

fn token_in(store: &dyn Store, site: &str, email: &str) -> Option<String> {
    store.get(&token_key(site, email))
}

/// Forgets the token of a site and email. The caller drops them from the
/// settings.
pub fn disconnect(site: &str, email: &str) -> Result<(), AccountError> {
    SystemStore.delete(&token_key(site, email))
}

/// How far along a status is, whatever its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    ToDo,
    Doing,
    Done,
}

/// A Jira card (an issue).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// `PROJ-123`.
    pub key: String,
    pub title: String,
    /// The type's name, in the site's language (Task, Bug).
    pub kind: String,
    pub status_id: String,
    pub status: String,
    pub stage: Stage,
    /// Who it is assigned to.
    pub assignee: Option<String>,
    pub priority: Option<String>,
    /// The day it is due, `2026-12-31`.
    pub due: Option<String>,
    /// The day it last changed, `2026-12-31`.
    pub updated: Option<String>,
}

impl Card {
    /// The card's page.
    pub fn url(&self, site: &str) -> String {
        card_url(site, &self.key)
    }
}

/// The page of the card with this key.
pub fn card_url(site: &str, key: &str) -> String {
    format!("{site}/browse/{key}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    pub id: u64,
    pub name: String,
    /// The key of its project, when it belongs to one.
    pub project: Option<String>,
    /// It works by sprints: only the open ones are shown.
    pub scrum: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    /// The statuses whose cards it holds.
    pub statuses: Vec<String>,
    pub cards: Vec<Card>,
}

/// A board's columns with their cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardCards {
    pub columns: Vec<Column>,
    /// There are more cards than Rumbo reads.
    pub more: bool,
}

/// A status a card can go to from where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    /// The transition's id.
    pub id: String,
    pub status_id: String,
    pub status: String,
    pub stage: Stage,
}

/// What deleting a card gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deleted {
    Done,
    /// It was already gone, or the person cannot see it.
    Missing,
    /// The person may not delete cards in the project.
    NotAllowed,
}

/// What moving a card to a column gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    Done,
    /// The project's rules do not let the card go there from where it is.
    NotAllowed,
}

/// A project where the person can make cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub key: String,
    pub name: String,
}

/// A type of card of a project (Task, Bug).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardType {
    pub id: String,
    pub name: String,
}

/// A card to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCard {
    pub project: String,
    pub kind: CardType,
    pub title: String,
    /// Markdown; empty for none.
    pub description: String,
    /// Assign it to the person.
    pub mine: bool,
    /// The statuses of the column it goes to; empty leaves it where Jira
    /// puts new cards.
    pub statuses: Vec<String>,
}

/// A connected site, whose token signs the requests, and the projects that
/// matter: everything read is of those. Empty is every project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub site: String,
    pub email: String,
    pub projects: Vec<String>,
}

/// Cards read from a board at most.
const MAX_CARDS: usize = 500;
const PAGE: usize = 100;
const FIELDS: &str = "summary,status,assignee,issuetype,priority,duedate,updated";

impl Login {
    /// Where requests go and the token that signs them.
    fn access(&self) -> Result<(String, String), AccountError> {
        if let Ok(fake) = std::env::var("RUMBO_JIRA_FAKE") {
            return if fake.starts_with("http://127.0.0.1:") {
                Ok((fake, "fake".into()))
            } else {
                Err(AccountError::Network("RUMBO_JIRA_FAKE is not local".into()))
            };
        }
        let token = token(&self.site, &self.email).ok_or(AccountError::Unauthorized)?;
        Ok((self.site.clone(), token))
    }

    fn get(&self, path: &str) -> Result<Value, AccountError> {
        let (site, token) = self.access()?;
        get(&site, &self.email, &token, path)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, AccountError> {
        let (site, token) = self.access()?;
        post(&site, &self.email, &token, path, body)
    }

    /// Whether a project (its key) is one of those that matter.
    pub fn covers(&self, project: &str) -> bool {
        self.projects.is_empty() || self.projects.iter().any(|p| p == project)
    }

    /// Every project the person can see.
    pub fn all_projects(&self) -> Result<Vec<Project>, AccountError> {
        self.read_projects("view")
    }

    /// The projects where the person can make cards.
    pub fn projects(&self) -> Result<Vec<Project>, AccountError> {
        let mut projects = self.read_projects("create")?;
        projects.retain(|p| self.covers(&p.key));
        Ok(projects)
    }

    fn read_projects(&self, action: &str) -> Result<Vec<Project>, AccountError> {
        let mut projects = Vec::new();
        loop {
            let v = self.get(&format!(
                "/rest/api/3/project/search?action={action}&orderBy=name&maxResults=50&startAt={}",
                projects.len()
            ))?;
            let page = list(&v, "values");
            let last = page.is_empty() || v["isLast"].as_bool().unwrap_or(true);
            projects.extend(page.iter().filter_map(|p| {
                Some(Project {
                    key: text(&p["key"])?,
                    name: text(&p["name"])?,
                })
            }));
            if last || projects.len() >= 500 {
                return Ok(projects);
            }
        }
    }

    /// The types of card a project has, the usual one first.
    pub fn card_types(&self, project: &str) -> Result<Vec<CardType>, AccountError> {
        let v = self.get(&format!(
            "/rest/api/3/issue/createmeta/{project}/issuetypes?maxResults=50"
        ))?;
        Ok(types_from(&v))
    }

    /// Makes a card. Once Jira made it this never fails: what could not be
    /// read or moved afterwards stays as Jira left it, so nobody makes the
    /// same card twice.
    pub fn create_card(&self, new: &NewCard) -> Result<Card, AccountError> {
        let me = if new.mine {
            user_from(&self.get("/rest/api/3/myself")?)
        } else {
            None
        };
        let body = new_card_body(new, me.as_ref().map(|u| u.account_id.as_str()));
        let made = self.post("/rest/api/3/issue", &body)?;
        let key = text(&made["key"])
            .ok_or_else(|| AccountError::Other("Jira gave no key for the card".into()))?;
        let read = || {
            let v = self.get(&format!("/rest/api/3/issue/{key}?fields={FIELDS}"));
            v.ok().as_ref().and_then(card_from)
        };
        let mut card = read().unwrap_or_else(|| Card {
            key: key.clone(),
            title: new.title.clone(),
            kind: new.kind.name.clone(),
            status_id: String::new(),
            status: String::new(),
            stage: Stage::ToDo,
            assignee: me.map(|u| u.name),
            priority: None,
            due: None,
            updated: None,
        });
        if !new.statuses.is_empty()
            && !new.statuses.contains(&card.status_id)
            && self.move_to(&key, &new.statuses) == Ok(Moved::Done)
            && let Some(moved) = read()
        {
            card = moved;
        }
        Ok(card)
    }

    /// The boards the person can see.
    pub fn boards(&self) -> Result<Vec<Board>, AccountError> {
        let mut boards = Vec::new();
        loop {
            let v = self.get(&format!(
                "/rest/agile/1.0/board?maxResults=50&startAt={}",
                boards.len()
            ))?;
            let page = list(&v, "values");
            let last = page.is_empty() || v["isLast"].as_bool().unwrap_or(true);
            boards.extend(page.iter().filter_map(board_from));
            if last || boards.len() >= 200 {
                boards.retain(|b: &Board| {
                    self.projects.is_empty() || b.project.as_deref().is_some_and(|p| self.covers(p))
                });
                return Ok(boards);
            }
        }
    }

    /// A board's columns and cards.
    pub fn board_cards(&self, board: &Board) -> Result<BoardCards, AccountError> {
        let base = format!("/rest/agile/1.0/board/{}", board.id);
        let mut columns = columns_from(&self.get(&format!("{base}/configuration"))?);
        let sprint = if board.scrum {
            "&jql=sprint%20in%20openSprints()"
        } else {
            ""
        };
        let mut read = 0;
        let more = loop {
            let v = self.get(&format!(
                "{base}/issue?fields={FIELDS}&maxResults={PAGE}&startAt={read}{sprint}"
            ))?;
            let page = list(&v, "issues");
            read += page.len();
            deal(&mut columns, page.iter().filter_map(card_from));
            let total = v["total"].as_u64().unwrap_or(0) as usize;
            if page.is_empty() || read >= total {
                break false;
            }
            if read >= MAX_CARDS {
                break true;
            }
        };
        Ok(BoardCards { columns, more })
    }

    /// The person's cards not done yet, the last changed first.
    pub fn my_cards(&self) -> Result<Vec<Card>, AccountError> {
        let v = self.get(&format!(
            "/rest/api/3/search/jql?fields={FIELDS}&maxResults={PAGE}&jql=\
             assignee%20%3D%20currentUser()%20AND%20statusCategory%20!%3D%20Done{}%20\
             ORDER%20BY%20updated%20DESC",
            projects_clause(&self.projects)
        ))?;
        Ok(list(&v, "issues").iter().filter_map(card_from).collect())
    }

    /// The number of a project's newest card, 0 when it has none. The next
    /// one usually follows it, but only Jira gives the number: the newest
    /// may have been deleted, or someone may make one meanwhile.
    pub fn last_number(&self, project: &str) -> Result<u64, AccountError> {
        let only = projects_clause(&[project.to_string()]);
        let Some(only) = only.strip_prefix("%20AND%20") else {
            return Err(AccountError::Other(project.to_string()));
        };
        let v = self.get(&format!(
            "/rest/api/3/search/jql?fields=summary&maxResults=1&jql=\
             {only}%20ORDER%20BY%20key%20DESC"
        ))?;
        let key = list(&v, "issues").first().and_then(|i| text(&i["key"]));
        let number = key.and_then(|k| k.rsplit_once('-')?.1.parse().ok());
        Ok(number.unwrap_or(0))
    }

    /// Where a card can go from where it is now.
    pub fn moves(&self, key: &str) -> Result<Vec<Move>, AccountError> {
        let v = self.get(&format!("/rest/api/3/issue/{key}/transitions"))?;
        Ok(moves_from(&v))
    }

    pub fn apply_move(&self, key: &str, id: &str) -> Result<(), AccountError> {
        let body = serde_json::json!({ "transition": { "id": id } });
        let path = format!("/rest/api/3/issue/{key}/transitions");
        self.post(&path, &body).map(|_| ())
    }

    /// Deletes a card for everyone; Jira keeps no copy. One with subtasks
    /// is refused, in Jira's words.
    pub fn delete_card(&self, key: &str) -> Result<Deleted, AccountError> {
        let (site, token) = self.access()?;
        let path = format!("/rest/api/3/issue/{key}");
        delete(&site, &self.email, &token, &path)
    }

    /// Moves a card to the first of these statuses its project allows.
    pub fn move_to(&self, key: &str, statuses: &[String]) -> Result<Moved, AccountError> {
        let moves = self.moves(key)?;
        match pick_move(&moves, statuses) {
            Some(m) => self.apply_move(key, &m.id).map(|()| Moved::Done),
            None => Ok(Moved::NotAllowed),
        }
    }
}

/// ` AND project in ("WEB","API")`, encoded for an address. Keys that are
/// not plain letters, digits and `_` are left out.
fn projects_clause(projects: &[String]) -> String {
    let keys: Vec<String> = projects
        .iter()
        .filter(|p| p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .map(|p| format!("%22{p}%22"))
        .collect();
    if keys.is_empty() {
        String::new()
    } else {
        format!("%20AND%20project%20in%20({})", keys.join("%2C"))
    }
}

fn list<'a>(v: &'a Value, field: &str) -> &'a [Value] {
    v[field].as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

/// The types a card can have on its own: no epics, no subtasks. The one
/// called Task goes first.
fn types_from(v: &Value) -> Vec<CardType> {
    let mut types: Vec<CardType> = list(v, "issueTypes")
        .iter()
        .filter(|t| t["subtask"].as_bool() != Some(true))
        .filter(|t| t["hierarchyLevel"].as_i64().unwrap_or(0) == 0)
        .filter_map(|t| {
            Some(CardType {
                id: text(&t["id"])?,
                name: text(&t["name"])?,
            })
        })
        .collect();
    types.sort_by_key(|t| !matches!(t.name.to_lowercase().as_str(), "task" | "tarea"));
    types
}

fn new_card_body(new: &NewCard, assignee: Option<&str>) -> Value {
    let mut fields = serde_json::json!({
        "project": { "key": new.project },
        "issuetype": { "id": new.kind.id },
        "summary": new.title,
    });
    if let Some(id) = assignee {
        fields["assignee"] = serde_json::json!({ "accountId": id });
    }
    let description = new.description.trim();
    if !description.is_empty() {
        fields["description"] = adf::from_markdown(description);
    }
    serde_json::json!({ "fields": fields })
}

fn stage_from(status: &Value) -> Stage {
    match status["statusCategory"]["key"].as_str() {
        Some("done") => Stage::Done,
        Some("indeterminate") => Stage::Doing,
        _ => Stage::ToDo,
    }
}

fn board_from(v: &Value) -> Option<Board> {
    Some(Board {
        id: v["id"].as_u64()?,
        name: text(&v["name"])?,
        project: text(&v["location"]["projectKey"]),
        scrum: v["type"].as_str() == Some("scrum"),
    })
}

fn columns_from(v: &Value) -> Vec<Column> {
    list(&v["columnConfig"], "columns")
        .iter()
        .filter_map(|c| {
            Some(Column {
                name: text(&c["name"])?,
                statuses: list(c, "statuses")
                    .iter()
                    .filter_map(|s| text(&s["id"]))
                    .collect(),
                cards: Vec::new(),
            })
        })
        .collect()
}

/// A card, or `None` for what is not one: an epic (it groups cards).
fn card_from(v: &Value) -> Option<Card> {
    let f = &v["fields"];
    if f["issuetype"]["hierarchyLevel"].as_i64().unwrap_or(0) > 0 {
        return None;
    }
    card_any(v)
}

/// A card of any kind, epics too.
fn card_any(v: &Value) -> Option<Card> {
    let f = &v["fields"];
    let day = |v: &Value| v.as_str().and_then(|d| d.get(..10)).map(str::to_string);
    Some(Card {
        key: text(&v["key"])?,
        title: text(&f["summary"]).unwrap_or_default(),
        kind: text(&f["issuetype"]["name"]).unwrap_or_default(),
        status_id: text(&f["status"]["id"])?,
        status: text(&f["status"]["name"]).unwrap_or_default(),
        stage: stage_from(&f["status"]),
        assignee: text(&f["assignee"]["displayName"]),
        priority: text(&f["priority"]["name"]),
        due: day(&f["duedate"]),
        updated: day(&f["updated"]),
    })
}

/// Puts each card in the column of its status. Cards whose status is in no
/// column are left out, as Jira does.
fn deal(columns: &mut [Column], cards: impl Iterator<Item = Card>) {
    for card in cards {
        if let Some(c) = columns
            .iter_mut()
            .find(|c| c.statuses.contains(&card.status_id))
        {
            c.cards.push(card);
        }
    }
}

fn moves_from(v: &Value) -> Vec<Move> {
    list(v, "transitions")
        .iter()
        .filter_map(|m| {
            Some(Move {
                id: text(&m["id"])?,
                status_id: text(&m["to"]["id"])?,
                status: text(&m["to"]["name"]).unwrap_or_default(),
                stage: stage_from(&m["to"]),
            })
        })
        .collect()
}

fn pick_move<'a>(moves: &'a [Move], statuses: &[String]) -> Option<&'a Move> {
    statuses
        .iter()
        .find_map(|s| moves.iter().find(|m| m.status_id == *s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[test]
    fn normalizes_sites() {
        let acme = Some("https://acme.atlassian.net".to_string());
        assert_eq!(normalize_site("acme"), acme);
        assert_eq!(normalize_site(" Acme.atlassian.net "), acme);
        assert_eq!(
            normalize_site("https://acme.atlassian.net/jira/software/projects/WEB/boards/1"),
            acme
        );
        assert_eq!(normalize_site("http://acme.atlassian.net"), acme);
        assert_eq!(
            normalize_site("old.jira.com").as_deref(),
            Some("https://old.jira.com")
        );
    }

    #[test]
    fn refuses_sites_that_are_not_jira_cloud() {
        for s in [
            "",
            "jira.example.com",
            "https://evil.com/acme.atlassian.net",
            "a b",
        ] {
            assert_eq!(normalize_site(s), None, "{s}");
        }
    }

    #[test]
    fn encodes_basic_authorization() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(basic("a@b.c", "tok"), "Basic YUBiLmM6dG9r");
    }

    #[test]
    fn reads_who_the_token_belongs_to() {
        let v: Value =
            serde_json::from_str(r#"{"accountId":"5b10","displayName":"Ana Pérez","active":true}"#)
                .unwrap();
        assert_eq!(
            user_from(&v),
            Some(JiraUser {
                name: "Ana Pérez".into(),
                account_id: "5b10".into()
            })
        );
        assert_eq!(user_from(&Value::Null), None);
    }

    #[derive(Default)]
    struct Memory(RefCell<HashMap<String, String>>);

    impl Store for Memory {
        fn get(&self, key: &str) -> Option<String> {
            self.0.borrow().get(key).cloned()
        }
        fn set(&self, key: &str, value: &str) -> Result<(), AccountError> {
            self.0.borrow_mut().insert(key.into(), value.into());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), AccountError> {
            self.0.borrow_mut().remove(key);
            Ok(())
        }
    }

    #[test]
    fn one_token_per_site_and_email() {
        let store = Memory::default();
        let site = "https://acme.atlassian.net";
        store.set(&token_key(site, "Ana@Acme.com"), "t1").unwrap();
        assert_eq!(
            token_in(&store, site, "ana@acme.com").as_deref(),
            Some("t1")
        );
        assert_eq!(token_in(&store, site, "otra@acme.com"), None);
        assert_eq!(
            token_key(site, "ana@acme.com"),
            "jira/acme.atlassian.net/ana@acme.com"
        );
    }

    fn issue(key: &str, status: &str, level: i64) -> Value {
        serde_json::json!({ "key": key, "fields": {
            "summary": "Fix it", "issuetype": { "name": "Task", "hierarchyLevel": level },
            "status": { "id": status, "name": "S", "statusCategory": { "key": "indeterminate" } },
            "assignee": null } })
    }

    #[test]
    fn deals_cards_into_columns() {
        let config = serde_json::json!({ "columnConfig": { "columns": [
            { "name": "To do", "statuses": [{ "id": "1" }] },
            { "name": "Doing", "statuses": [{ "id": "2" }, { "id": "3" }] },
            { "name": "Empty", "statuses": [] } ] } });
        let mut columns = columns_from(&config);
        let issues = [
            issue("A-1", "3", 0),
            issue("A-2", "1", 0),
            issue("A-3", "2", 1),
            issue("A-4", "9", 0),
        ];
        deal(&mut columns, issues.iter().filter_map(card_from));
        let keys: Vec<Vec<&str>> = columns
            .iter()
            .map(|c| c.cards.iter().map(|c| c.key.as_str()).collect())
            .collect();
        // The epic (A-3) and the status without a column (A-4) are out.
        assert_eq!(keys, [vec!["A-2"], vec!["A-1"], vec![]]);
        let card = &columns[1].cards[0];
        assert_eq!((card.stage, &card.assignee), (Stage::Doing, &None));
        assert_eq!(
            card.url("https://acme.atlassian.net"),
            "https://acme.atlassian.net/browse/A-1"
        );
    }

    #[test]
    fn picks_the_move_a_column_needs() {
        let v = serde_json::json!({ "transitions": [
            { "id": "11", "to": { "id": "1", "name": "To do", "statusCategory": { "key": "new" } } },
            { "id": "31", "to": { "id": "3", "name": "Done", "statusCategory": { "key": "done" } } } ] });
        let moves = moves_from(&v);
        assert_eq!(moves[1].stage, Stage::Done);
        let pick = |s: &[&str]| {
            let s: Vec<String> = s.iter().map(|s| s.to_string()).collect();
            pick_move(&moves, &s).map(|m| m.id.clone())
        };
        assert_eq!(pick(&["2", "3"]).as_deref(), Some("31"));
        assert_eq!(pick(&["2"]), None);
    }

    #[test]
    fn asks_only_for_the_chosen_projects() {
        assert_eq!(projects_clause(&[]), "");
        let keys = [
            "WEB".to_string(),
            "A\") OR (1".to_string(),
            "API".to_string(),
        ];
        assert_eq!(
            projects_clause(&keys),
            "%20AND%20project%20in%20(%22WEB%22%2C%22API%22)"
        );
    }

    #[test]
    fn types_of_card() {
        let v = serde_json::json!({ "issueTypes": [
            { "id": "1", "name": "Epic", "hierarchyLevel": 1 },
            { "id": "2", "name": "Bug", "hierarchyLevel": 0 },
            { "id": "3", "name": "Subtarea", "subtask": true },
            { "id": "4", "name": "Tarea", "hierarchyLevel": 0 } ] });
        let ids: Vec<String> = types_from(&v).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["4", "2"]);
    }

    #[test]
    fn asks_for_a_new_card() {
        let new = NewCard {
            project: "KAN".into(),
            kind: CardType {
                id: "4".into(),
                name: "Task".into(),
            },
            title: "Fix \"it\"".into(),
            description: " Why **now** ".into(),
            mine: true,
            statuses: Vec::new(),
        };
        let body = new_card_body(&new, Some("5b10"));
        assert_eq!(body["fields"]["summary"], "Fix \"it\"");
        assert_eq!(body["fields"]["project"]["key"], "KAN");
        assert_eq!(body["fields"]["assignee"]["accountId"], "5b10");
        assert_eq!(
            body["fields"]["description"],
            adf::from_markdown("Why **now**")
        );
        let plain = NewCard {
            description: " \n".into(),
            ..new
        };
        let body = new_card_body(&plain, None);
        assert!(body["fields"].get("assignee").is_none());
        assert!(body["fields"].get("description").is_none());
    }

    #[test]
    fn refusals_keep_the_words_of_jira() {
        let text = r#"{"errorMessages":[],"errors":{"summary":"Summary is required."}}"#;
        assert_eq!(refusal(text), "Jira: Summary is required.");
        assert_eq!(refusal("<html>"), "Jira answered 400");
    }

    #[test]
    fn reads_boards() {
        let v = serde_json::json!({ "id": 4, "name": "RUM board", "type": "simple",
            "location": { "projectKey": "RUM" } });
        let b = board_from(&v).unwrap();
        assert_eq!(
            (b.id, b.project.as_deref(), b.scrum),
            (4, Some("RUM"), false)
        );
        assert!(board_from(&serde_json::json!({ "name": "x" })).is_none());
    }
}
