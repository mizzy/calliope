use crate::SyncError;
use std::fmt;
use std::net::Ipv6Addr;

#[derive(Clone, PartialEq, Eq)]
pub struct RemoteUrl {
    original: String,
    target: Target,
}

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Https(Network),
    Ssh(Network),
    Local(String),
}

#[derive(Clone, PartialEq, Eq)]
struct Network {
    host: Host,
    port: Option<u16>,
    username: Option<String>,
    path: String,
}

#[derive(Clone, PartialEq, Eq)]
enum Host {
    Dns(String),
    Ipv6(Ipv6Addr),
}

impl Host {
    fn known(&self) -> bool {
        matches!(self, Self::Dns(host) if matches!(host.as_str(), "github.com" | "gitlab.com" | "bitbucket.org"))
    }

    fn authority(&self) -> String {
        match self {
            Self::Dns(host) => host.clone(),
            Self::Ipv6(address) => format!("[{address}]"),
        }
    }
}

impl RemoteUrl {
    pub fn new(text: impl Into<String>) -> Result<Self, SyncError> {
        let original = text.into();
        if original.is_empty()
            || original.starts_with('-')
            || original
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace())
        {
            return Err(SyncError::InvalidRemote);
        }
        let target = if original.starts_with('/') {
            Target::Local(original.clone())
        } else if let Some(rest) = original.strip_prefix("https://") {
            Target::Https(parse_url(rest, false)?)
        } else if let Some(rest) = original.strip_prefix("ssh://") {
            Target::Ssh(parse_url(rest, true)?)
        } else {
            let (authority, path) = original.split_once(':').ok_or(SyncError::InvalidRemote)?;
            if path.is_empty() {
                return Err(SyncError::InvalidRemote);
            }
            Target::Ssh(parse_network(authority, path, true, false)?)
        };
        Ok(Self { original, target })
    }

    pub fn as_str(&self) -> &str {
        &self.original
    }

    fn network(&self) -> Option<&Network> {
        match &self.target {
            Target::Https(network) | Target::Ssh(network) => Some(network),
            Target::Local(_) => None,
        }
    }

    pub(crate) fn known_host(&self) -> bool {
        self.network().is_some_and(|network| network.host.known())
    }

    pub(crate) fn same_repository(&self, other: &Self) -> bool {
        match (&self.target, &other.target) {
            (Target::Local(a), Target::Local(b)) => a == b,
            (Target::Https(a) | Target::Ssh(a), Target::Https(b) | Target::Ssh(b))
                if a.host.known() =>
            {
                a.host == b.host
                    && repository_path(a.path.trim_start_matches('/'))
                        == repository_path(b.path.trim_start_matches('/'))
            }
            (Target::Https(a), Target::Https(b)) | (Target::Ssh(a), Target::Ssh(b)) => {
                a.username == b.username
                    && a.host == b.host
                    && a.port == b.port
                    && repository_path(&a.path) == repository_path(&b.path)
            }
            _ => false,
        }
    }

    pub(crate) fn verification_url(&self) -> Option<String> {
        let network = self.network()?;
        if !network.host.known() && !matches!(self.target, Target::Https(_)) {
            return None;
        }
        let mut authority = network.host.authority();
        if !network.host.known()
            && let Some(port) = network.port
        {
            authority.push_str(&format!(":{port}"));
        }
        Some(format!(
            "https://{authority}/{}",
            network.path.strip_prefix('/').unwrap_or(&network.path)
        ))
    }
}

fn repository_path(path: &str) -> &str {
    let path = path.strip_suffix('/').unwrap_or(path);
    path.strip_suffix(".git").unwrap_or(path)
}

fn parse_url(rest: &str, ssh: bool) -> Result<Network, SyncError> {
    let boundary = rest.find('/').unwrap_or(rest.len());
    if ssh && boundary == rest.len() {
        return Err(SyncError::InvalidRemote);
    }
    parse_network(&rest[..boundary], &rest[boundary..], ssh, true)
}

fn parse_network(
    authority: &str,
    path: &str,
    allow_user: bool,
    url: bool,
) -> Result<Network, SyncError> {
    if !path
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-~+/".contains(&byte))
    {
        return Err(SyncError::InvalidRemote);
    }
    let segments: Vec<_> = path.split('/').collect();
    if segments.iter().enumerate().any(|(index, segment)| {
        matches!(*segment, "." | "..")
            || (segment.is_empty() && index != 0 && index + 1 != segments.len())
    }) {
        return Err(SyncError::InvalidRemote);
    }
    let (username, authority) = if let Some((user, host)) = authority.split_once('@') {
        if !allow_user
            || user.is_empty()
            || !user
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        {
            return Err(SyncError::InvalidRemote);
        }
        (Some(user.to_owned()), host)
    } else {
        (None, authority)
    };
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        if !url {
            return Err(SyncError::InvalidRemote);
        }
        let (address, tail) = rest.split_once(']').ok_or(SyncError::InvalidRemote)?;
        let address = address.parse().map_err(|_| SyncError::InvalidRemote)?;
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':').ok_or(SyncError::InvalidRemote)?)
        };
        (Host::Ipv6(address), port)
    } else {
        let (host, port) = if url {
            authority
                .split_once(':')
                .map_or((authority, None), |(host, port)| (host, Some(port)))
        } else {
            (authority, None)
        };
        if host.is_empty()
            || host.starts_with('-')
            || !host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-.".contains(&byte))
        {
            return Err(SyncError::InvalidRemote);
        }
        let lower = host.to_ascii_lowercase();
        let lower = lower.trim_end_matches('.');
        if lower.is_empty() {
            return Err(SyncError::InvalidRemote);
        }
        let alias = lower.strip_prefix("www.").unwrap_or(lower);
        let host = match alias {
            "github.com" | "ssh.github.com" => "github.com",
            "gitlab.com" | "altssh.gitlab.com" => "gitlab.com",
            "bitbucket.org" | "altssh.bitbucket.org" => "bitbucket.org",
            _ => lower,
        };
        (Host::Dns(host.to_owned()), port)
    };
    let port = port
        .map(|port| {
            if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(SyncError::InvalidRemote);
            }
            port.parse().map_err(|_| SyncError::InvalidRemote)
        })
        .transpose()?;
    Ok(Network {
        host,
        port,
        username,
        path: path.to_owned(),
    })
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
            "https://[2001:db8::1]:8443/owner/repo.git",
            "ssh://git.user_1-name@[::1]:2222/owner/repo",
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
            "ssh://git@github.com/git/git%2Egit",
            "ssh://git@github.com/git/x%2F..%2Fgit",
            "ssh://git@github%2Ecom/git/git",
            "[git@bitbucket.org:22]:atlassian/aui",
            "ssh://user+name@host/repo",
            "ssh://git@host/a//b",
            "https://host/a/../b",
            "https://host/./repo",
            "https://host/repo?token=x",
            "https://host/repo#fragment",
            "https://host/repo@other",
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
            (
                "https://[::1]:8443/owner/repo",
                Some("https://[::1]:8443/owner/repo"),
            ),
            (
                "git@www.github.com:owner/repo",
                Some("https://github.com/owner/repo"),
            ),
            (
                "git@GitHub.Com.:owner/repo",
                Some("https://github.com/owner/repo"),
            ),
            (
                "ssh://git@ssh.github.com:443/owner/repo",
                Some("https://github.com/owner/repo"),
            ),
            (
                "ssh://git@altssh.gitlab.com:443/owner/repo",
                Some("https://gitlab.com/owner/repo"),
            ),
            (
                "ssh://git@altssh.bitbucket.org:443/owner/repo",
                Some("https://bitbucket.org/owner/repo"),
            ),
            (
                "https://WWW.GITHUB.COM.:8443/owner/repo",
                Some("https://github.com/owner/repo"),
            ),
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
        assert_eq!(
            classify_visibility(false, b"Could not resolve host: secret"),
            Visibility::Connection
        );
        for stderr in [b"".as_slice(), b"Permission denied"] {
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
            SyncError::PushPermissionDenied,
            SyncError::PublicRepository,
            SyncError::PrivacyUnknown,
        ] {
            assert!(!error.to_string().contains("secret"));
            assert!(!error.to_string().contains('\n'));
        }
    }

    #[test]
    fn known_repository_identity_ignores_transport_user_port_and_leading_slash() {
        let original = RemoteUrl::new("https://github.com/owner/repo.git/").unwrap();
        for text in [
            "https://github.com/owner/repo",
            "ssh://git@github.com/owner/repo.git",
            "git@github.com:owner/repo/",
            "https://github.com:8443/owner/repo",
            "ssh://other@ssh.github.com:443/owner/repo",
        ] {
            assert!(original.same_repository(&RemoteUrl::new(text).unwrap()));
        }
        for text in [
            "https://github.com/another/repo",
            "https://gitlab.com/owner/repo",
            "/owner/repo",
        ] {
            assert!(!original.same_repository(&RemoteUrl::new(text).unwrap()));
        }
        assert!(
            RemoteUrl::new("/same/repo")
                .unwrap()
                .same_repository(&RemoteUrl::new("/same/repo").unwrap())
        );
        for host in ["github.com", "gitlab.com", "bitbucket.org"] {
            let https = RemoteUrl::new(format!("https://{host}/owner/repo.git/")).unwrap();
            let ssh = RemoteUrl::new(format!("ssh://other@{host}:443/owner/repo")).unwrap();
            assert!(https.same_repository(&ssh));
            assert!(ssh.same_repository(&https));
            assert!(
                RemoteUrl::new(format!("https://{host}/owner/repo"))
                    .unwrap()
                    .known_host()
            );
        }
        assert!(
            !RemoteUrl::new("https://github.com.example/owner/repo")
                .unwrap()
                .known_host()
        );
        assert!(
            RemoteUrl::new("https://github.com:8443/owner/repo")
                .unwrap()
                .known_host()
        );
    }

    #[test]
    fn other_repository_identity_requires_the_same_transport_user_port_and_leading_slash() {
        for (left, right, expected) in [
            (
                "https://example.com/owner/repo.git/",
                "https://example.com/owner/repo",
                true,
            ),
            (
                "ssh://git@example.com:2222/owner/repo.git/",
                "ssh://git@example.com:2222/owner/repo",
                true,
            ),
            (
                "git@example.com:owner/repo.git/",
                "git@example.com:owner/repo",
                true,
            ),
            (
                "git@example.com:/owner/repo",
                "ssh://git@example.com/owner/repo",
                true,
            ),
            (
                "https://example.com/owner/repo",
                "ssh://example.com/owner/repo",
                false,
            ),
            (
                "ssh://git@example.com/owner/repo",
                "ssh://other@example.com/owner/repo",
                false,
            ),
            (
                "git@example.com:owner/repo",
                "other@example.com:owner/repo",
                false,
            ),
            (
                "git@example.com:owner/repo",
                "ssh://git@example.com/owner/repo",
                false,
            ),
            (
                "ssh://git@example.com:22/owner/repo",
                "ssh://git@example.com/owner/repo",
                false,
            ),
            (
                "https://example.com:443/owner/repo",
                "https://example.com/owner/repo",
                false,
            ),
            (
                "https://example.com/owner/repo",
                "https://other.example/owner/repo",
                false,
            ),
            (
                "https://example.com/owner/repo",
                "https://example.com/other/repo",
                false,
            ),
        ] {
            let left = RemoteUrl::new(left).unwrap();
            let right = RemoteUrl::new(right).unwrap();
            assert_eq!(left.same_repository(&right), expected);
            assert_eq!(right.same_repository(&left), expected);
        }
    }
}
