use chrono::NaiveDate;
use serde::Deserialize;
use std::sync::OnceLock;
use url::Url;

#[derive(Deserialize)]
pub struct Config {
    pub endpoints: Endpoints,
    pub media: Media,
    pub club: Club,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Club {
    pub team_id: String,
    pub fixtures: String,
    pub crest: String,
    #[serde(default)]
    pub coverage: Vec<ClubCoverage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClubCoverage {
    pub event_id: String,
    pub day: NaiveDate,
    pub video: String,
    #[serde(default)]
    pub references: Vec<String>,
}

#[derive(Deserialize)]
pub struct Endpoints {
    pub agenda18: Vec<String>,
    pub pirlo: Vec<String>,
    pub angulotv: Angulo,
    pub adstrim: Vec<String>,
    pub streamx: Vec<String>,
}

#[derive(Deserialize)]
pub struct Angulo {
    pub scripts: Vec<String>,
}

#[derive(Deserialize)]
pub struct Media {
    pub catalogs: Vec<String>,
    approved: Vec<Approval>,
    pub demo: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Approval {
    origin: String,
    path_prefix: String,
}

impl Media {
    pub fn permits(&self, url: &Url) -> bool {
        if !crate::net::valid_https(url) || url.query().is_some() {
            return false;
        }
        let path = url.path();
        if path.contains('%') || path.contains('\\') {
            return false;
        }
        self.approved.iter().any(|approval| {
            approval.path_prefix.ends_with('/')
                && url.origin().ascii_serialization() == approval.origin
                && path.starts_with(&approval.path_prefix)
        })
    }
}

pub fn config() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| {
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/sources.json")))
            .expect("configuración generada")
    })
}

pub fn data_dir() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let base = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library")
            .join("Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".local").join("share"))
            })?
    };
    Some(base.join("PuroFutbolNative"))
}
