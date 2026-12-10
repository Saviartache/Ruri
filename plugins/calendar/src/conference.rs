use url::Url;

pub(super) fn extract(text: &str) -> Option<Url> {
    text.split(|c: char| c.is_whitespace() || "<>\"'()".contains(c))
        .filter(|s| s.starts_with("https://") && s.len() <= 4096)
        .find_map(|s| allowed(s.trim_end_matches(['.', ',', ';'])))
}

fn allowed(raw: &str) -> Option<Url> {
    if raw.contains(['\\', '\0']) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let path = url.path();
    let valid = match url.host_str()? {
        "meet.google.com" => {
            path.len() == 13
                && path.bytes().enumerate().all(|(i, c)| match i {
                    0 => c == b'/',
                    4 | 9 => c == b'-',
                    _ => c.is_ascii_lowercase(),
                })
        }
        "teams.microsoft.com" | "teams.live.com" | "teams.cloud.microsoft" => {
            path.starts_with("/l/meetup-join/") || path.starts_with("/meet/")
        }
        "telemost.yandex.ru" | "telemost.yandex.com" => path.starts_with("/j/"),
        host if host == "zoom.us" || host.ends_with(".zoom.us") => {
            path.starts_with("/j/") || path.starts_with("/my/") || path.starts_with("/wc/join/")
        }
        host if host.ends_with(".webex.com") => path.starts_with("/meet/"),
        _ => false,
    };
    valid.then_some(url)
}
