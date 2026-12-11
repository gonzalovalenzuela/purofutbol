use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::America::Santiago;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use url::Url;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub key: String,
    pub title: String,
    pub starts_at: DateTime<Utc>,
    pub league: Option<String>,
    pub home: Option<String>,
    pub away: Option<String>,
    pub sport: String,
    #[serde(default)]
    pub live_hint: bool,
    #[serde(default)]
    pub sources: BTreeSet<String>,
    #[serde(default)]
    pub declared: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    #[serde(default)]
    pub signals: Vec<Signal>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signal {
    pub id: String,
    pub label: String,
    pub embed_url: String,
    pub kind: String,
    pub weight: u16,
}

impl Signal {
    pub fn approved(&self) -> Option<Url> {
        let url = Url::parse(&self.embed_url).ok()?;
        (matches!(self.kind.as_str(), "direct" | "embed")
            && crate::config::config().media.permits(&url))
        .then_some(url)
    }
}

pub fn fold(value: &str) -> String {
    value
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn slug(value: &str) -> String {
    let value = fold(value);
    let mut words: Vec<&str> = value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    while words
        .last()
        .is_some_and(|word| ["cf", "fc", "sc", "club"].contains(word))
    {
        words.pop();
    }
    words.join("-")
}

pub(crate) fn team_key(name: &str) -> String {
    let key = slug(name);
    match key.as_str() {
        "u-de-chile" | "u-chile" | "universidad-chile" => "universidad-de-chile".into(),
        "u-la-calera" | "la-calera" | "union-calera" => "union-la-calera".into(),
        "coquimbo-u" => "coquimbo-unido".into(),
        _ => key,
    }
}

pub fn day(time: DateTime<Utc>) -> NaiveDate {
    time.with_timezone(&Santiago).date_naive()
}

pub fn sport(title: &str) -> String {
    let title = fold(title);
    for (name, labels) in [
        ("nba", &["nba", "basquet", "basketball"][..]),
        ("nfl", &["nfl", "super bowl"]),
        ("nhl", &["nhl", "hockey"]),
        ("f1", &["formula 1", "f1"]),
        ("tenis", &["tenis", "atp", "wta"]),
        ("ufc", &["ufc", "mma"]),
        (
            "futbol",
            &[
                "futbol",
                "soccer",
                "liga",
                "copa",
                "premier league",
                "champions",
                "brasileirao",
                "libertadores",
            ],
        ),
    ] {
        if labels.iter().any(|label| title.contains(label)) {
            return name.to_owned();
        }
    }
    "otros".into()
}

impl Event {
    pub fn identity(&self) -> String {
        let matchup = match (&self.home, &self.away) {
            (Some(home), Some(away)) => format!("{}|{}", team_key(home), team_key(away)),
            _ => slug(&self.title),
        };
        format!("{matchup}|{}", day(self.starts_at))
    }
}

pub fn merge(events: Vec<Event>) -> Vec<Event> {
    let mut aliases: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for event in &events {
        if event.key.starts_with("espn:") && event.home.is_some() && event.away.is_some() {
            aliases
                .entry(event.identity())
                .or_default()
                .insert(event.key.clone());
        }
    }
    let mut by_key: BTreeMap<String, Event> = BTreeMap::new();
    for mut event in events {
        let alias = event.identity();
        let espn = event.key.starts_with("espn:");
        if !espn {
            event.key = aliases
                .get(&alias)
                .filter(|keys| keys.len() == 1)
                .and_then(|keys| keys.first())
                .cloned()
                .unwrap_or(alias);
        }
        if let Some(previous) = by_key.remove(&event.key) {
            let (mut primary, other) = if espn {
                (event, previous)
            } else {
                (previous, event)
            };
            primary.sources.extend(other.sources);
            primary.signals.extend(other.signals);
            primary.references.extend(other.references);
            primary.declared += other.declared;
            primary.league = primary.league.or(other.league);
            primary.live_hint |= other.live_hint;
            if primary.sport == "otros" {
                primary.sport = other.sport;
            }
            by_key.insert(primary.key.clone(), primary);
        } else {
            by_key.insert(event.key.clone(), event);
        }
    }
    let mut result: Vec<_> = by_key.into_values().collect();
    result.sort_by_key(|event| (event.starts_at, event.key.clone()));
    result
}
