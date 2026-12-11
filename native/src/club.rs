use crate::{
    config::{ClubCoverage, config},
    model::{Event, day, team_key},
    net,
};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

pub struct Calendar {
    pub fixtures: Vec<Fixture>,
    pub updated_at: DateTime<Utc>,
}

pub struct Fixture {
    pub day: NaiveDate,
    pub kickoff: Option<DateTime<Utc>>,
    pub home: String,
    pub away: String,
    pub is_home: bool,
    pub live: bool,
    pub competition: String,
    pub phase: Option<&'static str>,
    id: String,
}

impl Fixture {
    pub fn visible(&self, now: DateTime<Utc>) -> bool {
        self.kickoff.map_or_else(
            || self.day >= day(now),
            |kickoff| kickoff >= now || (self.live && now - kickoff < Duration::hours(4)),
        )
    }

    pub fn coverage(&self) -> Option<&'static ClubCoverage> {
        config()
            .club
            .coverage
            .iter()
            .find(|coverage| coverage.event_id == self.id && coverage.day == self.day)
    }

    pub fn transmissions<'a>(&self, agenda: impl IntoIterator<Item = &'a Event>) -> Option<Event> {
        let home = team_key(&self.home);
        let away = team_key(&self.away);
        let mut matches = agenda.into_iter().filter(|event| {
            (!event.references.is_empty() || !event.signals.is_empty())
                && matches!(event.sport.as_str(), "futbol" | "otros")
                && day(event.starts_at) == self.day
                && self
                    .kickoff
                    .is_none_or(|kickoff| (event.starts_at - kickoff).abs() <= Duration::hours(2))
                && event
                    .home
                    .as_deref()
                    .is_some_and(|name| team_key(name) == home)
                && event
                    .away
                    .as_deref()
                    .is_some_and(|name| team_key(name) == away)
        });
        let first = matches.next();
        let published = self
            .coverage()
            .map_or(&[][..], |coverage| coverage.references.as_slice());
        if first.is_none() && published.is_empty() {
            return None;
        }
        let mut event = Event {
            key: first.map_or_else(|| format!("espn:{}", self.id), |event| event.key.clone()),
            title: format!("{} vs {}", self.home, self.away),
            starts_at: self
                .kickoff
                .or_else(|| first.map(|event| event.starts_at))?,
            league: Some(self.competition.clone()),
            home: Some(self.home.clone()),
            away: Some(self.away.clone()),
            sport: "futbol".into(),
            live_hint: self.live,
            sources: Default::default(),
            declared: 0,
            references: Vec::new(),
            signals: Vec::new(),
        };
        for candidate in first.into_iter().chain(matches) {
            event.sources.extend(candidate.sources.iter().cloned());
            event
                .references
                .extend(candidate.references.iter().cloned());
            event.signals.extend(candidate.signals.iter().cloned());
            event.live_hint |= candidate.live_hint;
        }
        event.references.extend(published.iter().cloned());
        let mut references = HashSet::new();
        event
            .references
            .retain(|url| references.insert(url.clone()));
        let mut streams = HashSet::new();
        event
            .signals
            .retain(|signal| streams.insert((signal.kind.clone(), signal.embed_url.clone())));
        event.declared = event.references.len();
        Some(event)
    }
}

#[derive(Deserialize)]
struct Feed {
    status: String,
    events: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiFixture {
    id: String,
    date: String,
    time_valid: Option<bool>,
    league: League,
    competitions: Vec<Competition>,
}

#[derive(Deserialize)]
struct League {
    slug: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Competition {
    date: Option<String>,
    time_valid: Option<bool>,
    status: Status,
    competitors: Vec<Competitor>,
    #[serde(default)]
    notes: Vec<Phase>,
}

#[derive(Deserialize)]
struct Status {
    #[serde(rename = "type")]
    detail: StatusType,
}

#[derive(Deserialize)]
struct StatusType {
    name: String,
    state: String,
    completed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Competitor {
    id: String,
    home_away: String,
    team: Team,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Team {
    display_name: String,
}

#[derive(Deserialize)]
struct Phase {
    headline: String,
}

pub fn load() -> net::Result<Calendar> {
    let club = &config().club;
    let url = Url::parse(&club.fixtures).map_err(|error| error.to_string())?;
    let text = net::text(&url, 2_000_000)?;
    parse(&text, &club.team_id, Utc::now())
}

pub fn crest() -> net::Result<Vec<u8>> {
    let url = Url::parse(&config().club.crest).map_err(|error| error.to_string())?;
    let response = net::get(&url, None)?;
    if !response.status().is_success() {
        return Err(format!("Escudo no disponible (HTTP {})", response.status()));
    }
    net::body(response, 512 * 1024)
}

fn parse(text: &str, team_id: &str, now: DateTime<Utc>) -> net::Result<Calendar> {
    let feed: Feed = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if feed.status != "success" {
        return Err("La API del calendario devolvió un error".into());
    }

    let had_events = !feed.events.is_empty();
    let events: Vec<ApiFixture> = feed
        .events
        .into_iter()
        .take(250)
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect();
    if had_events && events.is_empty() {
        return Err("La API devolvió partidos con un formato desconocido".into());
    }
    let mut seen = HashSet::new();
    let mut fixtures = Vec::new();
    for event in events {
        if let Some(fixture) = event.fixture(team_id) {
            if fixture.visible(now) && seen.insert(event.id) {
                fixtures.push(fixture);
            }
        }
    }
    fixtures.sort_by_key(|fixture| (fixture.day, fixture.kickoff.is_none(), fixture.kickoff));
    Ok(Calendar {
        fixtures,
        updated_at: now,
    })
}

impl ApiFixture {
    fn fixture(&self, team_id: &str) -> Option<Fixture> {
        let game = self.competitions.first()?;
        let status = &game.status.detail;
        if status.completed
            || !matches!(status.state.as_str(), "pre" | "in")
            || matches!(
                status.name.as_str(),
                "STATUS_POSTPONED" | "STATUS_CANCELED" | "STATUS_CANCELLED" | "STATUS_SUSPENDED"
            )
        {
            return None;
        }

        let home = game
            .competitors
            .iter()
            .find(|team| team.home_away == "home")?;
        let away = game
            .competitors
            .iter()
            .find(|team| team.home_away == "away")?;
        let is_home = home.id == team_id;
        if !is_home && away.id != team_id {
            return None;
        }
        let raw_date = game.date.as_deref().unwrap_or(&self.date);
        let kickoff = if game.time_valid.or(self.time_valid) == Some(false) {
            None
        } else {
            raw_date.parse::<DateTime<Utc>>().ok().or_else(|| {
                NaiveDateTime::parse_from_str(raw_date, "%Y-%m-%dT%H:%MZ")
                    .ok()
                    .map(|time| time.and_utc())
            })
        };
        let match_day = match kickoff {
            Some(time) => day(time),
            None => raw_date.get(..10)?.parse::<NaiveDate>().ok()?,
        };
        let competition = match self.league.slug.as_str() {
            "chi.1" => "Liga de Primera".into(),
            _ => self.league.name.clone(),
        };
        let phase = game
            .notes
            .iter()
            .find_map(|note| match note.headline.as_str() {
                "1st Leg" => Some("Ida"),
                "2nd Leg" => Some("Vuelta"),
                _ => None,
            });

        Some(Fixture {
            day: match_day,
            kickoff,
            home: home.team.display_name.clone(),
            away: away.team.display_name.clone(),
            is_home,
            live: status.state == "in",
            competition,
            phase,
            id: self.id.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::America::Santiago;
    use serde_json::json;

    fn event(id: &str, date: &str, named_status: &str, time_valid: bool) -> Value {
        json!({
            "id": id, "date": date, "timeValid": time_valid,
            "league": {"slug": "chi.1", "name": "Chilean Primera División"},
            "competitions": [{
                "status": {"type": {"state": "pre", "name": named_status, "completed": false}},
                "competitors": [
                    {"id": "4139", "homeAway": "home", "team": {"displayName": "Universidad de Chile"}},
                    {"id": "10144", "homeAway": "away", "team": {"displayName": "Unión La Calera"}}
                ]
            }]
        })
    }

    #[test]
    fn filters_and_sorts_upcoming_club_fixtures() {
        let confirmed = event("123", "2026-12-06T21:00Z", "STATUS_SCHEDULED", true);
        let unknown_time = event("124", "2026-12-03T00:00Z", "STATUS_SCHEDULED", false);
        let postponed = event("125", "2026-12-01T22:00Z", "STATUS_POSTPONED", true);
        let past = event("126", "2026-11-28T22:00Z", "STATUS_SCHEDULED", true);
        let mut other_club = event("127", "2026-12-01T22:00Z", "STATUS_SCHEDULED", true);
        other_club["competitions"][0]["competitors"][0]["id"] = json!("999");
        let text = json!({"status":"success", "events":[confirmed.clone(),past,postponed,other_club,unknown_time,confirmed]});
        let now = "2026-11-30T02:30:00Z".parse().unwrap();
        let calendar = parse(&text.to_string(), "4139", now).unwrap();

        assert_eq!(calendar.fixtures.len(), 2);
        assert_eq!(calendar.fixtures[0].day.to_string(), "2026-12-03");
        assert_eq!(calendar.fixtures[0].kickoff, None);
        assert_eq!(
            calendar.fixtures[1]
                .kickoff
                .unwrap()
                .with_timezone(&Santiago)
                .format("%H:%M")
                .to_string(),
            "18:00"
        );
        assert!(calendar.fixtures[1].is_home);
        assert_eq!(calendar.fixtures[1].competition, "Liga de Primera");
    }

    #[test]
    fn keeps_a_club_match_visible_while_it_is_live() {
        let mut playing = event("123", "2026-12-06T21:00Z", "STATUS_IN_PROGRESS", true);
        playing["competitions"][0]["status"]["type"]["state"] = json!("in");
        let now = "2026-12-06T21:30:00Z".parse().unwrap();
        let feed = json!({"status":"success", "events":[playing]});
        let calendar = parse(&feed.to_string(), "4139", now).unwrap();
        assert!(calendar.fixtures[0].live);
        assert!(calendar.fixtures[0].visible(now));
        assert!(!calendar.fixtures[0].visible(now + Duration::hours(4)));
    }

    #[test]
    fn combines_agenda_sources_for_the_correct_club_fixture() {
        let game = event("123", "2026-12-06T21:00Z", "STATUS_SCHEDULED", true);
        let now = "2026-12-01T21:00:00Z".parse().unwrap();
        let agenda_event = |home: &str, away: &str, time: &str, path: &str| {
            serde_json::from_value::<Event>(json!({
                "key": format!("{home}/{away}/{time}/{path}"),
                "title": format!("{home} vs {away}"),
                "startsAt": time, "home": home, "away": away, "sport": "futbol",
                "references": [format!("https://example.com/{path}")]
            }))
            .unwrap()
        };
        let start = "2026-12-06T21:00:00Z";
        let correct = agenda_event("U. de Chile", "La Calera", start, "primera");
        let cases = [
            agenda_event(
                "Universidad de Chile",
                "Coquimbo Unido",
                start,
                "otro-rival",
            ),
            agenda_event(
                "Unión La Calera",
                "Universidad de Chile",
                start,
                "localia-inversa",
            ),
            agenda_event(
                "U de Chile",
                "Unión La Calera",
                "2026-12-07T21:00:00Z",
                "otra-fecha",
            ),
            agenda_event(
                "U de Chile",
                "Unión La Calera",
                "2026-12-06T17:00:00Z",
                "otro-horario",
            ),
            correct.clone(),
            correct,
            agenda_event("Universidad de Chile", "Unión La Calera", start, "segunda"),
        ];
        let feed = json!({"status":"success", "events":[game]});
        let calendar = parse(&feed.to_string(), "4139", now).unwrap();
        let fixture = &calendar.fixtures[0];
        assert!(fixture.transmissions(&cases[..4]).is_none());
        let matched = fixture.transmissions(&cases).unwrap();
        assert_eq!(matched.title, "Universidad de Chile vs Unión La Calera");
        assert_eq!(
            matched.references,
            ["https://example.com/primera", "https://example.com/segunda"]
        );
        assert_eq!(matched.declared, 2);
    }

    #[test]
    fn published_coverage_requires_the_exact_fixture_and_date() {
        let coverage = &config().club.coverage[0];
        let mut game = event(
            &coverage.event_id,
            "2026-12-03T21:00Z",
            "STATUS_SCHEDULED",
            true,
        );
        let now = "2026-12-01T21:00:00Z".parse().unwrap();
        let feed = json!({"status":"success", "events":[game.clone()]});
        let calendar = parse(&feed.to_string(), "4139", now).unwrap();
        let published = calendar.fixtures[0].coverage().unwrap();
        assert!(!published.video.is_empty());
        let fallback = calendar.fixtures[0].transmissions([]).unwrap();
        assert_eq!(fallback.references, published.references);
        assert_eq!(
            calendar.fixtures[0]
                .transmissions([&fallback])
                .unwrap()
                .declared,
            1
        );

        game["date"] = json!("2026-12-04T21:00Z");
        let feed = json!({"status":"success", "events":[game]});
        let calendar = parse(&feed.to_string(), "4139", now).unwrap();
        assert!(calendar.fixtures[0].coverage().is_none());
        assert!(calendar.fixtures[0].transmissions([]).is_none());
    }
}
