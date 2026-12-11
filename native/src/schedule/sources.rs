mod agenda18;
pub(super) use agenda18::agenda18;
mod pirlo;
pub(super) use pirlo::pirlo;
mod angulo;
pub(super) use angulo::angulo;
mod adstrim;
pub(super) use adstrim::adstrim;
mod streamx;
pub(super) use streamx::streamx;
mod calendar;
pub(super) use calendar::calendar;
mod operator;
pub(super) use operator::operator;

use crate::{
    model::{Event, sport},
    net,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeSet, sync::LazyLock};
use url::Url;

#[derive(Deserialize)]
struct Root {
    data: Vec<Value>,
}

fn parse<T: serde::de::DeserializeOwned>(raw: &str) -> net::Result<T> {
    serde_json::from_str(raw).map_err(|e| e.to_string())
}

fn rows<T: serde::de::DeserializeOwned>(
    values: Vec<Value>,
    make: impl Fn(T) -> Option<Event>,
) -> Vec<Event> {
    values
        .into_iter()
        .take(5000)
        .filter_map(|value| serde_json::from_value::<T>(value).ok())
        .filter_map(make)
        .collect()
}

fn time(date: &str, time: &str, hours: i32) -> Option<DateTime<Utc>> {
    let date = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(date.trim(), "%d/%m/%Y"))
        .ok()?;
    let time = NaiveTime::parse_from_str(time.trim(), "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(time.trim(), "%H:%M"))
        .ok()?;
    FixedOffset::east_opt(hours * 3600)?
        .from_local_datetime(&date.and_time(time))
        .single()
        .map(|time| time.to_utc())
}

fn event(
    title: &str,
    league: Option<String>,
    at: DateTime<Utc>,
    provider: &str,
    references: Vec<String>,
) -> Option<Event> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() || title.chars().count() > 240 {
        return None;
    }
    static TEAMS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\s+(?:vs\.?|v\.)\s+").unwrap());
    let (prefix, matchup) = title
        .split_once(": ")
        .map_or((None, title.as_str()), |(name, pair)| {
            (Some(name.to_owned()), pair)
        });
    let teams = TEAMS.split(matchup).collect::<Vec<_>>();
    let (home, away) = if teams.len() == 2 {
        (Some(teams[0].to_owned()), Some(teams[1].to_owned()))
    } else {
        (None, None)
    };
    let league = prefix.or(league);
    let sport = sport(&format!(
        "{} {title}",
        league.as_deref().unwrap_or_default()
    ));
    let mut event = Event {
        key: String::new(),
        title,
        starts_at: at,
        league,
        home,
        away,
        sport,
        live_hint: false,
        declared: references.len(),
        references,
        signals: Vec::new(),
        sources: BTreeSet::from([provider.to_owned()]),
    };
    event.key = event.identity();
    Some(event)
}

fn video_reference(raw: &str) -> bool {
    fn is_https(text: &str) -> bool {
        Url::parse(text).is_ok_and(|url| net::valid_https(&url))
    }
    fn decode(value: &str) -> Option<String> {
        if value.len() > 4096 {
            return None;
        }
        let bytes = STANDARD
            .decode(value)
            .or_else(|_| STANDARD_NO_PAD.decode(value))
            .ok()?;
        String::from_utf8(bytes).ok()
    }
    let raw = raw.trim();
    if is_https(raw) {
        return true;
    }
    let candidate = decode(raw);
    let reference = candidate.as_deref().unwrap_or(raw);
    if is_https(reference) {
        return true;
    }
    if let Some(query) = reference.strip_prefix("/embed/eventos.html?") {
        return url::form_urlencoded::parse(query.as_bytes())
            .find(|(name, _)| name == "r")
            .and_then(|(_, value)| decode(&value))
            .is_some_and(|decoded| is_https(&decoded));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_public_fixtures() {
        let a = agenda18(include_str!("../../../fixtures/guide/agenda18-a.json")).unwrap();
        assert_eq!(a[0].starts_at.to_rfc3339(), "2026-11-30T03:00:00+00:00");
        let b = pirlo(include_str!("../../../fixtures/guide/pirlo.json")).unwrap();
        assert_eq!(b[0].home.as_deref(), Some("Corinthians"));
        let c = angulo(
            include_str!("../../../fixtures/guide/angulo.js.txt"),
            "2026-11-29T23:40:00Z".parse().unwrap(),
        )
        .unwrap();
        assert_eq!(c[0].home.as_deref(), Some("Internacional"));
        let d = adstrim(include_str!("../../../fixtures/guide/adstrim.json")).unwrap();
        assert_eq!(d[0].key, "espn:3096");
        assert!(calendar().unwrap().len() > 100);
    }

    #[test]
    fn counts_encoded_links_as_references() {
        let value = STANDARD.encode(crate::config::config().media.demo.as_bytes());
        assert!(video_reference(&value));
        assert!(video_reference(&format!("/embed/eventos.html?r={value}")));
        assert!(!video_reference("not-url"));
    }
}
