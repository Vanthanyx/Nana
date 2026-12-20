use serde::Deserialize;
use std::path::{Component, Path};
use std::sync::OnceLock;

const MANIFEST_URL: &str = "https://github.com/OWNER/REPO/releases/latest/download/manifest.json";

const ALLOWED_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[derive(Deserialize)]
pub struct Manifest {
    pub version: String,
    pub exe: String,
    pub files: Vec<FileEntry>,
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
        if !self.files.iter().any(|f| f.path == self.exe) {
            return bad("exe is not in the file list");
        }
        for f in &self.files {
            if !is_safe_path(&f.path) {
                return bad("unsafe file path");
            }
            if !is_allowed_url(&f.url) {
                return bad("download is not from GitHub");
            }
            if f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return bad("invalid hash");
            }
        }
        Ok(())
    }
}

pub fn is_safe_path(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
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
    fn paths() {
        assert!(is_safe_path("BananaSandwich.exe"));
        assert!(is_safe_path("data/level1.pak"));
        assert!(!is_safe_path(""));
        assert!(!is_safe_path("../evil.exe"));
        assert!(!is_safe_path("data/../../evil.exe"));
        assert!(!is_safe_path("C:\\Windows\\evil.exe"));
        assert!(!is_safe_path("C:evil.exe"));
        assert!(!is_safe_path("\\evil.exe"));
        assert!(!is_safe_path("./a.exe"));
    }

    #[test]
    fn urls() {
        assert!(is_allowed_url(
            "https://github.com/o/r/releases/download/v1/a.exe"
        ));
        assert!(!is_allowed_url("http://github.com/a.exe"));
        assert!(!is_allowed_url("https://github.com.evil.com/a.exe"));
        assert!(!is_allowed_url("https://example.com/a.exe"));
    }
}
