//! Reading the host and repository path out of a git remote address.

/// Where a remote lives: `github.com` and `owner/repo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteUrl {
    /// Lower case, without user or port.
    pub host: String,
    /// Without leading or trailing `/` and without `.git`.
    pub path: String,
}

/// Parses `https://host/owner/repo.git`, `git@host:owner/repo.git`,
/// `ssh://git@host:22/owner/repo` and similar. Local folders and `file://`
/// addresses give `None`.
pub fn parse_remote_url(url: &str) -> Option<RemoteUrl> {
    let url = url.trim();
    let (host, path) = if let Some((scheme, rest)) = url.split_once("://") {
        let scheme = scheme.to_lowercase();
        if !matches!(
            scheme.as_str(),
            "https" | "http" | "ssh" | "git" | "git+ssh" | "ssh+git"
        ) {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?;
        let host = strip_port(host);
        (host.to_string(), path.to_string())
    } else {
        // scp-like: [user@]host:path
        let (before, path) = url.split_once(':')?;
        if before.contains('/') || before.contains('\\') || path.starts_with('\\') {
            return None;
        }
        let host = before.rsplit('@').next()?;
        // `C:` is a Windows drive, not a host.
        if host.len() < 2 {
            return None;
        }
        (host.to_string(), path.to_string())
    };
    let mut host = host.to_lowercase();
    // Port-443 SSH endpoints of the public services.
    if host == "ssh.github.com" {
        host = "github.com".into();
    } else if host == "altssh.gitlab.com" {
        host = "gitlab.com".into();
    }
    let path = path.trim_matches('/');
    let path = path
        .strip_suffix(".git")
        .unwrap_or(path)
        .trim_end_matches('/');
    let path = path.trim_start_matches("~/");
    if host.is_empty() || path.split('/').filter(|s| !s.is_empty()).count() < 2 {
        return None;
    }
    Some(RemoteUrl {
        host,
        path: path.to_string(),
    })
}

fn strip_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((h, port)) if port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host,
    }
}
