mod sources;

use crate::{
    config::config,
    model::{Event, day, merge},
    net,
};
use chrono::{DateTime, Days, Utc};
use std::{fs, thread};
use url::Url;

#[derive(Default)]
pub struct Agenda {
    pub events: Vec<Event>,
    pub unavailable: Vec<String>,
    later_transmissions: Vec<Event>,
}

impl Agenda {
    pub fn transmission_events(&self) -> impl Iterator<Item = &Event> {
        self.events.iter().chain(&self.later_transmissions)
    }
}

fn load_remote(
    addresses: &[String],
    parse: impl Fn(&str) -> net::Result<Vec<Event>> + Sync,
) -> net::Result<Vec<Event>> {
    thread::scope(|scope| {
        let pending: Vec<_> = addresses
            .iter()
            .map(|address| {
                let parse = &parse;
                scope.spawn(move || {
                    let url = Url::parse(address).map_err(|e| e.to_string())?;
                    parse(&net::text(&url, 1_000_000)?)
                })
            })
            .collect();
        let mut valid_empty = false;
        for task in pending {
            if let Ok(Ok(events)) = task.join() {
                if !events.is_empty() {
                    return Ok(events);
                }
                valid_empty = true;
            }
        }
        if valid_empty {
            Ok(Vec::new())
        } else {
            Err("Ningún endpoint respondió con su contrato".into())
        }
    })
}

pub fn live(now: DateTime<Utc>) -> Agenda {
    let config = config();
    thread::scope(|scope| {
        let jobs = [
            (
                "agenda18",
                scope.spawn(|| load_remote(&config.endpoints.agenda18, sources::agenda18)),
            ),
            (
                "pirlo",
                scope.spawn(|| load_remote(&config.endpoints.pirlo, sources::pirlo)),
            ),
            (
                "angulotv",
                scope.spawn(|| {
                    load_remote(&config.endpoints.angulotv.scripts, |input| {
                        sources::angulo(input, now)
                    })
                }),
            ),
            (
                "adstrim",
                scope.spawn(|| load_remote(&config.endpoints.adstrim, sources::adstrim)),
            ),
            (
                "streamx",
                scope.spawn(|| load_remote(&config.endpoints.streamx, sources::streamx)),
            ),
            (
                "operadores",
                scope.spawn(|| -> net::Result<Vec<Event>> {
                    if config.media.catalogs.is_empty() {
                        return Ok(Vec::new());
                    }
                    let jobs = config
                        .media
                        .catalogs
                        .iter()
                        .map(|address| {
                            scope.spawn(move || {
                                let url = Url::parse(address).map_err(|e| e.to_string())?;
                                sources::operator(&net::text(&url, 1_000_000)?)
                            })
                        })
                        .collect::<Vec<_>>();
                    let mut successful = false;
                    let mut events = Vec::new();
                    for job in jobs {
                        if let Ok(Ok(rows)) = job.join() {
                            successful = true;
                            events.extend(rows);
                        }
                    }
                    if successful {
                        Ok(events)
                    } else {
                        Err("Catálogos de operadores sin respuesta".into())
                    }
                }),
            ),
        ];
        let mut all = sources::calendar().unwrap_or_default();
        let mut unavailable = Vec::new();
        for (name, job) in jobs {
            match job.join() {
                Ok(Ok(events)) => all.extend(events),
                _ => unavailable.push(name.into()),
            }
        }
        let today = day(now);
        let end = today.checked_add_days(Days::new(7)).unwrap_or(today);
        let mut agenda = Agenda {
            unavailable,
            ..Agenda::default()
        };
        for event in merge(all) {
            let date = day(event.starts_at);
            if (today..end).contains(&date) {
                agenda.events.push(event);
            } else if date >= end && (!event.references.is_empty() || !event.signals.is_empty()) {
                agenda.later_transmissions.push(event);
            }
        }
        agenda
    })
}

pub fn offline(path: &str) -> net::Result<Agenda> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    use std::io::Read;
    let mut input = String::new();
    file.take(1_000_001)
        .read_to_string(&mut input)
        .map_err(|e| e.to_string())?;
    if input.len() > 1_000_000 {
        return Err("Archivo demasiado grande".into());
    }
    Ok(Agenda {
        events: merge(sources::operator(&input)?),
        ..Agenda::default()
    })
}
