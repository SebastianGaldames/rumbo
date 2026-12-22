//! Tasks (Jira cards, Trello cards, issues) and branches: the task key a
//! branch name carries, and the branch name made from a task.

/// The branch name made from a task when the person did not choose another
/// format: `PROJ-123-fix-the-login`.
pub const DEFAULT_BRANCH_FORMAT: &str = "{key}-{title}";

/// The longest the title part of a branch name gets.
const MAX_TITLE: usize = 48;

/// The task key in a branch name (`PROJ-123`), upper case.
///
/// A key is letters and digits starting with a letter, a dash and a number,
/// at the start of the name or of a part of it (after `/`, `-`, `_` or `.`)
/// and followed by the end or one of those. Written in lower case
/// (`proj-123-login`) it counts only when its project is in `known`, so
/// `fix-utf-8` is not taken for the key `UTF-8`.
pub fn find_key(branch: &str, known: &[String]) -> Option<String> {
    let chars: Vec<char> = branch.chars().collect();
    let separator = |c: char| matches!(c, '/' | '-' | '_' | '.');
    for start in 0..chars.len() {
        if start > 0 && !separator(chars[start - 1]) {
            continue;
        }
        if !chars[start].is_ascii_alphabetic() {
            continue;
        }
        let mut i = start;
        while i < chars.len() && chars[i].is_ascii_alphanumeric() {
            i += 1;
        }
        let project: String = chars[start..i].iter().collect();
        if project.len() < 2 || project.len() > 10 || chars.get(i) != Some(&'-') {
            continue;
        }
        let digits_start = i + 1;
        let mut j = digits_start;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j == digits_start || chars.get(j).is_some_and(|&c| !separator(c)) {
            continue;
        }
        let number: String = chars[digits_start..j].iter().collect();
        let upper = project.to_ascii_uppercase();
        let written_upper = project
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if written_upper || known.iter().any(|k| k.eq_ignore_ascii_case(&upper)) {
            return Some(format!("{upper}-{number}"));
        }
    }
    None
}

/// The branch name for a task: `format` with `{key}` and `{title}` replaced
/// (the title in lower case, words joined by dashes, without accents), made
/// safe as a branch name.
pub fn branch_name(format: &str, key: &str, title: &str) -> String {
    let format = if format.trim().is_empty() {
        DEFAULT_BRANCH_FORMAT
    } else {
        format.trim()
    };
    let name = format
        .replace("{key}", key)
        .replace("{title}", &slug(title));
    clean_ref(&name)
}

/// `Fix the login (again)!` → `fix-the-login-again`, at most [`MAX_TITLE`]
/// characters, cut between words.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        match fold(c) {
            Some(c) if c.is_ascii_alphanumeric() => out.push(c),
            _ if !out.ends_with('-') && !out.is_empty() => out.push('-'),
            _ => {}
        }
    }
    let out = out.trim_end_matches('-');
    if out.len() <= MAX_TITLE {
        return out.to_string();
    }
    let cut = &out[..MAX_TITLE];
    match cut.rfind('-') {
        Some(i) if i > MAX_TITLE / 2 => cut[..i].to_string(),
        _ => cut.trim_end_matches('-').to_string(),
    }
}

/// A letter without its accent (`á` → `a`, `ñ` → `n`); other characters as
/// they are.
fn fold(c: char) -> Option<char> {
    Some(match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        c if c.is_ascii() => c,
        _ => return None,
    })
}

/// Makes `name` a valid branch name (see `git check-ref-format`): no
/// spaces or `~^:?*[\`, no `..` or `@{`, no empty parts, and no part that
/// starts with `.` or ends with `.lock`.
fn clean_ref(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let bad = c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c);
        let c = if bad { '-' } else { c };
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    while out.contains("..") {
        out = out.replace("..", ".");
    }
    out = out.replace("@{", "@-");
    let parts: Vec<String> = out
        .split('/')
        .map(|p| {
            let p = p.trim_matches('-').trim_start_matches('.');
            let p = p.strip_suffix(".lock").unwrap_or(p);
            p.trim_end_matches('.').to_string()
        })
        .filter(|p| !p.is_empty())
        .collect();
    let joined = parts.join("/");
    if joined.is_empty() || joined == "@" {
        "task".to_string()
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Vec<String> {
        Vec::new()
    }

    #[test]
    fn finds_keys_written_upper_case() {
        assert_eq!(find_key("PROJ-123", &none()).as_deref(), Some("PROJ-123"));
        assert_eq!(
            find_key("PROJ-123-fix-login", &none()).as_deref(),
            Some("PROJ-123")
        );
        assert_eq!(
            find_key("feature/AB2-7_login", &none()).as_deref(),
            Some("AB2-7")
        );
        assert_eq!(
            find_key("fix/login-WEB-45", &none()).as_deref(),
            Some("WEB-45")
        );
    }

    #[test]
    fn lower_case_keys_need_a_known_project() {
        assert_eq!(find_key("proj-123-login", &none()), None);
        let known = vec!["PROJ".to_string()];
        assert_eq!(
            find_key("proj-123-login", &known).as_deref(),
            Some("PROJ-123")
        );
        assert_eq!(find_key("fix-utf-8-bug", &known), None);
    }

    #[test]
    fn ignores_what_is_not_a_key() {
        for name in [
            "main",
            "release-2",
            "v1-2",
            "PROJ123",
            "PROJ-",
            "xPROJ-1",
            "PROJ-12a",
        ] {
            assert_eq!(find_key(name, &none()), None, "{name}");
        }
        // One letter is too short for a project.
        assert_eq!(find_key("A-1", &none()), None);
    }

    #[test]
    fn makes_branch_names() {
        assert_eq!(
            branch_name(
                DEFAULT_BRANCH_FORMAT,
                "PROJ-123",
                "Arreglar el inicio de sesión"
            ),
            "PROJ-123-arreglar-el-inicio-de-sesion"
        );
        assert_eq!(
            branch_name("feature/{key}-{title}", "WEB-9", "Año nuevo: ¿qué pasa?"),
            "feature/WEB-9-ano-nuevo-que-pasa"
        );
        assert_eq!(branch_name("", "A1-2", "x"), "A1-2-x");
        assert_eq!(branch_name("{key}", "PROJ-1", "ignored"), "PROJ-1");
    }

    #[test]
    fn branch_names_are_valid_refs() {
        assert_eq!(branch_name("{key} {title}", "P-1", "a"), "P-1-a");
        assert_eq!(branch_name("x..y/{key}", "P-1", ""), "x.y/P-1");
        assert_eq!(branch_name("/.{key}.lock/", "P-1", ""), "P-1");
        assert_eq!(branch_name("{title}", "P-1", "!!!"), "task");
        assert_eq!(branch_name("a@{{key}", "P-1", ""), "a@-P-1");
    }

    #[test]
    fn long_titles_are_cut_between_words() {
        let title = "one two three four five six seven eight nine ten eleven twelve";
        let s = slug(title);
        assert!(s.len() <= MAX_TITLE, "{s}");
        assert!(!s.ends_with('-'));
        assert!(title.replace(' ', "-").starts_with(&s));
    }
}
