use serde::Deserialize;
use std::path::{Component, Path};
use std::sync::OnceLock;

const MANIFEST_URL: &str =
    "https://github.com/Vanthanyx/Nana-Releases/releases/latest/download/manifest.json";

const ALLOWED_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "cdn.modrinth.com",
];

pub const PACK_FOLDERS: &[&str] = &["mods", "resourcepacks", "shaderpacks"];

#[derive(Deserialize)]
pub struct Manifest {
    pub version: String,
    pub minecraft: String,
    pub fabric: String,
    pub server: Option<Server>,
    pub files: Vec<FileEntry>,
}

#[derive(Deserialize)]
pub struct Server {
    pub name: String,
    pub address: String,
}

#[derive(Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub url: String,
}

pub fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("Nana/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default()
    })
}

pub async fn fetch() -> Result<Manifest, String> {
    let offline = "Couldn't reach the update server. Check your internet connection.";
    let bytes = client()
        .get(MANIFEST_URL)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| offline)?
        .bytes()
        .await
        .map_err(|_| offline)?;
    let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let manifest: Manifest =
        serde_json::from_slice(json).map_err(|_| "The update server sent a broken manifest.")?;
    manifest.validate()?;
    Ok(manifest)
}

impl Manifest {
    fn validate(&self) -> Result<(), String> {
        let bad = |why: &str| Err(format!("The update server sent a bad manifest ({why})."));
        let mut seen = std::collections::HashSet::new();
        for f in &self.files {
            if !is_pack_path(&f.path) {
                return bad("file outside mods, resourcepacks or shaderpacks");
            }
            if !seen.insert(f.path.to_ascii_lowercase()) {
                return bad("duplicate file");
            }
            if !is_allowed_url(&f.url) {
                return bad("download is not from GitHub or Modrinth");
            }
            if f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return bad("invalid hash");
            }
        }
        if let Some(s) = &self.server {
            if s.address.is_empty() || s.address.len() > 255 || s.name.len() > 255 {
                return bad("invalid server");
            }
        }
        Ok(())
    }
}

pub fn is_pack_path(path: &str) -> bool {
    let mut parts = Path::new(path).components();
    let top_ok = matches!(parts.next(), Some(Component::Normal(top))
        if PACK_FOLDERS.iter().any(|f| top.eq_ignore_ascii_case(f)));
    let rest: Vec<_> = parts.collect();
    top_ok
        && !rest.is_empty()
        && rest.iter().all(|c| matches!(c, Component::Normal(_)))
        && !path.ends_with(".part")
}

fn is_allowed_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https" && u.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_paths() {
        assert!(is_pack_path("mods/sodium.jar"));
        assert!(is_pack_path("resourcepacks/pack.zip"));
        assert!(is_pack_path("shaderpacks/a b.zip"));
        assert!(is_pack_path("Mods/x.jar"));
        assert!(!is_pack_path("mods"));
        assert!(!is_pack_path("mods/"));
        assert!(!is_pack_path("options.txt"));
        assert!(!is_pack_path("saves/world/level.dat"));
        assert!(!is_pack_path("mods/../options.txt"));
        assert!(!is_pack_path("../mods/x.jar"));
        assert!(!is_pack_path("C:\\mods\\x.jar"));
        assert!(!is_pack_path("\\mods\\x.jar"));
        assert!(!is_pack_path("mods/x.jar.part"));
    }

    #[test]
    fn urls() {
        assert!(is_allowed_url(
            "https://github.com/o/r/releases/download/v1/a.jar"
        ));
        assert!(is_allowed_url(
            "https://cdn.modrinth.com/data/AANobbMI/versions/x/sodium.jar"
        ));
        assert!(!is_allowed_url("http://cdn.modrinth.com/a.jar"));
        assert!(!is_allowed_url("https://github.com.evil.com/a.jar"));
        assert!(!is_allowed_url("https://example.com/a.jar"));
    }
}
