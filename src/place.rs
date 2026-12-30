//! Which of LinkedIn's addresses may be opened, and what they are.
use anyhow::{Result, bail};
use url::Url;

/// What an agent may read. Signing out, settings and payments aren't here.
const PARTS: [&str; 16] = ["in", "company", "school", "showcase", "feed", "posts", "pulse", "jobs", "messaging", "notifications", "mynetwork", "search", "groups", "events", "newsletters", "products"];

/// LinkedIn's address, or a stand-in on this computer for tests.
pub fn base() -> String {
    std::env::var("KD_LINKEDIN_WEB").ok().filter(|b| b.starts_with("http://127.0.0.1:") && !b.contains('@')).unwrap_or("https://www.linkedin.com/".into())
}

/// Whether this is a page of LinkedIn's, whichever it is.
pub fn ours(url: &str) -> bool {
    let host = |u: &Url| u.host_str().is_some_and(|h| h == "linkedin.com" || h.ends_with(".linkedin.com"));
    url.starts_with(&base()) || Url::parse(url).is_ok_and(|u| u.scheme() == "https" && host(&u) && u.username().is_empty() && u.port().is_none())
}

/// Turns what an agent names into an address it may read: a word such as
/// `feed`, a path or link from an earlier answer, or a person's name in links.
pub fn find(named: &str) -> Result<String> {
    let base = base();
    let named = named.trim();
    let path = match named.to_lowercase().as_str() {
        "feed" => "feed/".into(),
        "inbox" => "messaging/".into(),
        "notifications" => "notifications/".into(),
        "invitations" => "mynetwork/invitation-manager/".into(),
        "me" => "in/me/".into(),
        "my posts" => "in/me/recent-activity/all/".into(),
        _ if named.starts_with("https://") || named.starts_with(&base) => {
            if !ours(named) {
                bail!("Only LinkedIn's own pages can be read here");
            }
            let u = Url::parse(named)?;
            format!("{}{}", u.path().trim_start_matches('/'), u.query().map(|q| format!("?{q}")).unwrap_or_default())
        }
        _ if named.starts_with('/') => named.trim_start_matches('/').into(),
        _ => bail!("Give feed, inbox, notifications, invitations, me, my posts, or a LinkedIn link"),
    };
    // Dots and the like are resolved before the check.
    let whole = Url::parse(&base)?.join(&format!("/{path}"))?;
    if !whole.as_str().starts_with(&base) || !whole.path_segments().and_then(|mut p| p.next()).is_some_and(|p| PARTS.contains(&p)) {
        bail!("Agents can't open that page. Profiles, companies, posts, jobs, messages, notifications and searches work.");
    }
    Ok(whole.into())
}

/// Where LinkedIn leads when it wants a sign-in, or a proof that it is the user.
pub fn gate(url: &str) -> Option<&'static str> {
    let path = Url::parse(url).map(|u| u.path().to_string()).unwrap_or_default();
    if path.starts_with("/checkpoint") {
        return Some("LinkedIn wants the user to confirm something first. Stop using LinkedIn until they have done that in the LinkedIn window.");
    }
    let signed_out = path == "/" || ["/login", "/uas/", "/authwall", "/signup"].iter().any(|p| path.starts_with(p));
    signed_out.then_some("The user isn't signed in to LinkedIn. They can sign in from the extension's page in KDCode.")
}

/// `in/some-one` of a profile's address.
pub fn slug(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    let mut parts = u.path_segments()?;
    (parts.next()? == "in").then(|| parts.next().map(String::from)).flatten().filter(|s| !s.is_empty() && s != "me")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_may_be_read() {
        assert_eq!(find("feed").unwrap(), "https://www.linkedin.com/feed/");
        assert_eq!(find("https://np.linkedin.com/in/some-one?x=1").unwrap(), "https://www.linkedin.com/in/some-one?x=1");
        assert_eq!(find("/feed/update/urn:li:activity:7/").unwrap(), "https://www.linkedin.com/feed/update/urn:li:activity:7/");
        for bad in ["/m/logout/", "/in/../m/logout/", "/feed/%2e%2e/m/logout", "https://www.linkedin.com/mypreferences/d/", "https://linkedin.com.evil.example/in/a", "https://linkedin.com@evil.example/in/a", "http://www.linkedin.com/in/a", "//evil.example/in/a", "javascript:alert(1)", "", "/"] {
            assert!(find(bad).is_err(), "{bad} → {:?}", find(bad));
        }
    }

    #[test]
    fn gates_are_seen() {
        assert!(gate("https://www.linkedin.com/checkpoint/challenge/x").unwrap().contains("confirm"));
        assert!(gate("https://www.linkedin.com/authwall?x").is_some() && gate("https://www.linkedin.com/login/").is_some());
        assert!(gate("https://www.linkedin.com/feed/").is_none());
        assert_eq!(slug("https://www.linkedin.com/in/some-one/").as_deref(), Some("some-one"));
        assert_eq!(slug("https://www.linkedin.com/in/me/"), None);
    }
}
