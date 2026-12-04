use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallRequest {
    pub directory: String,
    pub language: String,
}
pub const TERMS_URL: &str = "https://tia-launcher.serenetia.com/terms";
pub const PRIVACY_URL: &str = "https://tia-launcher.serenetia.com/privacy";

pub const LANGUAGES: &[&str] = &["en", "id", "zh-CN", "ko", "ja", "jv"];
pub fn validate_install_path(path: &str) -> Result<()> {
    ensure!(
        path.len() < 240 && path.len() > 3,
        "Choose a folder for Tia Launcher."
    );
    let bytes = path.as_bytes();
    ensure!(
        bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\',
        "Choose a folder on a local Windows drive."
    );
    ensure!(
        !path
            .chars()
            .any(|c| c.is_control() || "\"<>|?*".contains(c)),
        "The folder name contains unsupported characters."
    );
    ensure!(
        !path[3..].contains(':') && !path.split('\\').any(|part| matches!(part, "." | "..")),
        "Choose an absolute installation folder."
    );
    ensure!(
        path[3..].chars().any(|c| c != '\\' && c != ' '),
        "Choose a folder instead of the entire drive."
    );
    Ok(())
}
pub fn encode_ini(entries: &[(&str, &str)]) -> Result<Vec<u8>> {
    let mut text = String::from("[Setup]\r\n");
    for (key, value) in entries {
        ensure!(
            !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric()),
            "Invalid setup key"
        );
        ensure!(!value.contains(['\r', '\n', '\0']), "Invalid setup value");
        text.push_str(&format!("{key}={value}\r\n"));
    }
    Ok(std::iter::once(0xfeff)
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect())
}
pub fn decode_ini(bytes: &[u8]) -> Result<HashMap<String, String>> {
    ensure!(bytes.len() <= 65536, "Invalid installer state");
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        ensure!(bytes.len() % 2 == 0, "Invalid installer state");
        let units: Vec<_> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units)?
    } else {
        String::from_utf8(bytes.to_vec())?
    };
    let mut fields = HashMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with(';'))
    {
        if line == "[Setup]" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            bail!("Invalid installer state");
        };
        ensure!(
            fields.insert(key.to_owned(), value.to_owned()).is_none(),
            "Duplicate setup key"
        );
    }
    Ok(fields)
}
impl InstallRequest {
    pub fn encode(&self) -> Result<Vec<u8>> {
        validate_install_path(&self.directory)?;
        ensure!(
            LANGUAGES.contains(&self.language.as_str()),
            "Unsupported installer language"
        );
        encode_ini(&[
            ("Action", "install"),
            ("Directory", &self.directory),
            ("Language", &self.language),
        ])
    }
}

pub fn advance_phase<'a>(current: &'a str, observed: Option<&'a str>) -> &'a str {
    match (current, observed) {
        ("ready", Some(next @ ("installing" | "complete" | "failed"))) => next,
        ("installing", Some(next @ ("complete" | "failed"))) => next,
        _ => current,
    }
}

pub struct SetupConfig {
    pub directory: String,
    pub language: String,
    pub version: String,
    pub existing: bool,
    pub uninstall: bool,
    pub parent: u32,
    pub required_bytes: u64,
}

impl SetupConfig {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        use anyhow::Context;
        let fields = decode_ini(bytes)?;
        let get = |key| fields.get(key).map(String::as_str);
        let operation = get("Operation").context("Missing setup operation")?;
        ensure!(
            matches!(operation, "install" | "uninstall"),
            "Invalid setup operation"
        );
        Ok(Self {
            directory: get("Directory")
                .context("Missing installation folder")?
                .into(),
            language: get("Language")
                .filter(|value| LANGUAGES.contains(value))
                .unwrap_or("en")
                .into(),
            version: get("Version").unwrap_or_default().into(),
            existing: get("Existing") == Some("1"),
            uninstall: operation == "uninstall",
            parent: get("Parent")
                .context("Missing installer process")?
                .parse()
                .context("Invalid installer process ID (Parent)")?,
            required_bytes: get("RequiredKB")
                .context("Missing package size")?
                .parse::<u64>()
                .context("Invalid package size (RequiredKB)")?
                .saturating_mul(1024),
        })
    }

    pub fn request(
        &self,
        request: &InstallRequest,
        accepted_terms: bool,
        remove_games: bool,
        free_bytes: Option<u64>,
    ) -> Result<Vec<u8>> {
        validate_install_path(&request.directory)?;
        ensure!(
            LANGUAGES.contains(&request.language.as_str()),
            "Unsupported installer language"
        );
        if self.uninstall || self.existing {
            ensure!(
                request.directory == self.directory,
                "Keep the existing launcher folder."
            );
        } else {
            ensure!(
                accepted_terms,
                "Accept the Terms of Service before installing."
            );
        }
        if !self.uninstall {
            ensure!(
                free_bytes.is_none_or(|free| free >= self.required_bytes),
                "There is not enough free space. Choose another drive."
            );
        }
        encode_ini(&[
            (
                "Action",
                if self.uninstall {
                    "uninstall"
                } else {
                    "install"
                },
            ),
            ("Directory", &request.directory),
            ("Language", &request.language),
            (
                "RemoveGames",
                if self.uninstall && remove_games {
                    "1"
                } else {
                    "0"
                },
            ),
        ])
    }
}
