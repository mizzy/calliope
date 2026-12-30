use crate::SyncError;
use std::fmt;

#[derive(Clone, PartialEq, Eq)]
pub struct RemoteUrl(String);

impl RemoteUrl {
    pub fn new(text: impl Into<String>) -> Result<Self, SyncError> {
        let text = text.into();
        let valid = !text.is_empty()
            && !text.starts_with('-')
            && !text.chars().any(|ch| ch.is_control() || ch.is_whitespace())
            && if text.starts_with('/') {
                true
            } else if let Some(rest) = text.strip_prefix("https://") {
                authority_host(rest.split(['/', '?', '#']).next().unwrap_or(""), false).is_some()
            } else {
                ssh_parts(&text).is_some()
            };
        if !valid {
            return Err(SyncError::InvalidRemote);
        }
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn verification_url(&self) -> Option<String> {
        if self.0.starts_with("https://") {
            return Some(self.0.clone());
        }
        let (host, path) = ssh_parts(&self.0)?;
        let host = ["github.com", "gitlab.com", "bitbucket.org"]
            .into_iter()
            .find(|known| host.eq_ignore_ascii_case(known))?;
        Some(format!("https://{host}/{}", path.trim_start_matches('/')))
    }
}

fn authority_host(authority: &str, username: bool) -> Option<&str> {
    let host = if let Some((user, host)) = authority.split_once('@') {
        if !username || user.is_empty() || user.contains(':') {
            return None;
        }
        host
    } else {
        authority
    };
    let (host, port) = if let Some(rest) = host.strip_prefix('[') {
        let (address, tail) = rest.split_once(']')?;
        address.parse::<std::net::Ipv6Addr>().ok()?;
        (
            address,
            if tail.is_empty() {
                None
            } else {
                Some(tail.strip_prefix(':')?)
            },
        )
    } else if let Some((host, port)) = host.split_once(':') {
        (host, Some(port))
    } else {
        (host, None)
    };
    if host.is_empty()
        || host.starts_with('-')
        || host.contains(['@', '/', '?', '#', '[', ']'])
        || port.is_some_and(|port| port.parse::<u16>().is_err())
    {
        return None;
    }
    Some(host)
}

fn ssh_parts(text: &str) -> Option<(&str, &str)> {
    if let Some(rest) = text.strip_prefix("ssh://") {
        let (authority, path) = rest.split_once('/')?;
        if path.is_empty() {
            return None;
        }
        Some((authority_host(authority, true)?, path))
    } else {
        if text.starts_with('/') || text.contains("://") {
            return None;
        }
        let (authority, path) = text.split_once(':')?;
        if path.is_empty() || path.starts_with(':') {
            return None;
        }
        Some((authority_host(authority, true)?, path))
    }
}

impl fmt::Debug for RemoteUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RemoteUrl(非表示)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{Visibility, classify_visibility};

    #[test]
    fn accepts_only_supported_addresses_without_embedded_credentials() {
        for text in [
            "https://example.com/private.git",
            "ssh://git@example.com/path",
            "ssh://git@example.com:2222/path",
            "git@example.com:path",
            "example.com:path",
            "/private/tmp/repo.git",
        ] {
            assert_eq!(RemoteUrl::new(text).unwrap().as_str(), text);
        }
        for text in [
            "",
            "-x",
            "relative/path",
            "https://",
            "https:///path",
            "ssh://",
            "http://host/repo",
            "git://host/repo",
            "file:///tmp/repo",
            "ext::command",
            "https://user@host/repo",
            "https://user:password@host/repo",
            "ssh://user:password@host/repo",
            "host:",
            "@host:path",
            "user@-host:path",
            "host:path\n",
            "host:\tpath",
            "host:pa th",
            "host:pa\u{3000}th",
            "host:pa\0th",
        ] {
            assert_eq!(RemoteUrl::new(text), Err(SyncError::InvalidRemote));
        }
    }

    #[test]
    fn projects_known_ssh_hosts_to_https_only() {
        for (text, expected) in [
            ("https://example.com/repo", Some("https://example.com/repo")),
            (
                "ssh://git@github.com/owner/repo.git",
                Some("https://github.com/owner/repo.git"),
            ),
            (
                "git@gitlab.com:owner/repo",
                Some("https://gitlab.com/owner/repo"),
            ),
            (
                "bitbucket.org:owner/repo",
                Some("https://bitbucket.org/owner/repo"),
            ),
            (
                "ssh://git@github.com:2222/owner/repo",
                Some("https://github.com/owner/repo"),
            ),
            ("git@example.com:repo", None),
            ("ssh://git@example.com/repo", None),
            ("/private/tmp/repo.git", None),
        ] {
            assert_eq!(
                RemoteUrl::new(text).unwrap().verification_url().as_deref(),
                expected
            );
        }
    }

    #[test]
    fn classifies_anonymous_results_without_network_access() {
        assert_eq!(classify_visibility(true, b""), Visibility::Public);
        for stderr in [
            b"fatal: could not read Username for 'https://secret': terminal prompts disabled"
                .as_slice(),
            b"fatal: Authentication failed for secret",
        ] {
            assert_eq!(classify_visibility(false, stderr), Visibility::Private);
        }
        for stderr in [
            b"".as_slice(),
            b"Could not resolve host: secret",
            b"Permission denied",
        ] {
            assert_eq!(classify_visibility(false, stderr), Visibility::Unknown);
        }
    }

    #[test]
    fn errors_and_debug_never_disclose_the_address() {
        let remote = RemoteUrl::new("https://secret.example/private.git").unwrap();
        assert!(!format!("{remote:?}").contains("secret"));
        for error in [
            SyncError::InvalidRemote,
            SyncError::Authentication,
            SyncError::PublicRepository,
            SyncError::PrivacyUnknown,
        ] {
            assert!(!error.to_string().contains("secret"));
            assert!(!error.to_string().contains('\n'));
        }
    }
}
