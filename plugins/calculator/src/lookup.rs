use ruri_plugin_sdk::Settings;
use url::Url;

pub fn destination(input: &str, settings: &Settings) -> Option<(&'static str, Url)> {
    let enabled = |name| settings.get(name).is_some_and(|s| s == "true");
    let q = input.trim();
    if q.is_empty() || q.len() > 256 || q.contains(char::is_control) {
        return None;
    }
    if enabled("travel")
        && let Some((from, to)) = q.split_once(" to ")
    {
        if from.trim().is_empty() || to.trim().is_empty() {
            return None;
        }
        let mut url = Url::parse("https://www.google.com/maps/dir/").ok()?;
        url.query_pairs_mut()
            .append_pair("api", "1")
            .append_pair("origin", from)
            .append_pair("destination", to);
        return Some(("Travel time · Google Maps", url));
    }
    let lower = q.to_lowercase();
    let weather = lower.starts_with("weather ") || lower.starts_with("погода ");
    let stock = q
        .strip_prefix('$')
        .is_some_and(|s| (1..=8).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphabetic()));
    let flight = q.is_ascii()
        && (4..=7).contains(&q.len())
        && q[..2].bytes().all(|c| c.is_ascii_alphabetic())
        && q[2..].trim_start().bytes().all(|c| c.is_ascii_digit());
    let (label, query) = if enabled("stocks") && stock {
        ("Stock quote · Google", format!("{} stock price", &q[1..]))
    } else if enabled("flights") && flight {
        ("Flight status · Google", format!("flight {q}"))
    } else if enabled("weather") && weather {
        ("Weather · Google", q.to_owned())
    } else {
        return None;
    };
    let mut url = Url::parse("https://www.google.com/search").ok()?;
    url.query_pairs_mut().append_pair("q", &query);
    Some((label, url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_queries_cannot_change_the_destination() {
        let mut settings = Settings::new();
        assert!(destination("weather Berlin", &settings).is_none());
        settings.insert("weather".into(), "true".into());
        let (_, url) = destination("weather London&url=file:///a", &settings).unwrap();
        assert_eq!(url.host_str(), Some("www.google.com"));
        assert_eq!(url.query_pairs().count(), 1);
        assert!(destination("file:///a", &settings).is_none());
    }
}
