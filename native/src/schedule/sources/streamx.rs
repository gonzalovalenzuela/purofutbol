use super::{event, parse, rows, time};
use crate::{
    model::{Event, sport},
    net,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use url::Url;

#[derive(Deserialize)]
struct StreamX {
    title: String,
    category: String,
    date: String,
    time: String,
    link: String,
    #[serde(flatten)]
    metadata: BTreeMap<String, Value>,
}

fn protected(metadata: &BTreeMap<String, Value>) -> bool {
    ["drm", "isDRM", "is_drm", "protected"]
        .iter()
        .filter_map(|name| metadata.get(*name))
        .any(|value| {
            value.as_bool() == Some(true)
                || value.as_u64() == Some(1)
                || value.as_str().is_some_and(|value| {
                    matches!(
                        value.trim().to_lowercase().as_str(),
                        "true" | "1" | "si" | "sí" | "yes" | "drm"
                    )
                })
        })
        || metadata
            .get("protection")
            .and_then(Value::as_str)
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("drm"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::merge;
    use serde_json::json;

    #[test]
    fn converts_lima_time_and_merges_public_players_for_the_same_match() {
        let primary = json!({
            "title": "Copa Chile: Coquimbo Unido vs Universidad Chile",
            "category": "Fútbol",
            "date": "2026-12-03",
            "time": "16:00",
            "status": "En vivo",
            "link": "https://streamx723.sbs/global1.php?channel=tntsportscl"
        });
        let mut second = primary.clone();
        second["title"] = json!("Copa Chile: Coquimbo Unido vs Universidad de Chile");
        second["link"] = json!("/global1.php?channel=alternativa");
        let mut offsite = primary.clone();
        offsite["link"] = json!("https://example.com/global1.php?channel=tntsportscl");
        let mut drm = primary.clone();
        drm["isDRM"] = json!(true);
        let mut invalid_time = primary.clone();
        invalid_time["time"] = json!("25:00");
        let raw = json!([primary, second, offsite, drm, invalid_time]);

        let events = merge(streamx(&raw.to_string()).unwrap());
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].starts_at.to_rfc3339(),
            "2026-12-03T21:00:00+00:00"
        );
        assert_eq!(events[0].references.len(), 2);
        assert!(!events[0].live_hint);
    }
}

// El reproductor público global1 y la zona de Lima son los que usa la agenda de StreamX.
pub fn streamx(raw: &str) -> net::Result<Vec<Event>> {
    let origin = Url::parse("https://streamx723.sbs/").expect("origen de StreamX");
    Ok(rows(parse(raw)?, |row: StreamX| {
        if protected(&row.metadata) {
            return None;
        }
        let link = origin.join(row.link.trim()).ok()?;
        if !net::valid_https(&link)
            || link.origin() != origin.origin()
            || link.path() != "/global1.php"
        {
            return None;
        }
        {
            let mut params = link.query_pairs();
            let (key, channel) = params.next()?;
            if key != "channel"
                || channel.is_empty()
                || channel.len() > 80
                || !channel
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                || params.next().is_some()
            {
                return None;
            }
        }
        let mut event = event(
            &row.title,
            None,
            time(&row.date, &row.time, -5)?,
            "streamx",
            vec![link.into()],
        )?;
        if event.sport == "otros" {
            event.sport = sport(&row.category);
        }
        Some(event)
    }))
}
