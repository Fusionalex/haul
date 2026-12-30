//! DLC containers, JDownloader's encrypted link lists. The last 88 characters of the file are a
//! key only JDownloader's service can open: it gets those, never the links, and answers with the
//! key of the rest, wrapped for the program that asks. Format, service and program key are as in
//! pyLoad's `containers/DLC.py`; the fields of the XML as in JDownloader's `container/D.java`.

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use aes::cipher::{block_padding::NoPadding, BlockModeDecrypt, KeyIvInit};
use anyhow::{anyhow, Context, Result};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::Engine as _;
use serde::Deserialize;

use crate::api::{ApiError, ApiResult, App};
use crate::engine::{parse_links, AddLinks, Engine};

type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

const SERVICE: &str = "https://service.jdownloader.org/dlcrypt/service.php";
/// The program the service wraps the key for, and what opens it: pyLoad's, which other open
/// source programs use too.
const PROGRAM: &str = "pylo";
const PROGRAM_KEY: &[u8; 16] = b"cb99b5cbc24db398";
const PROGRAM_IV: &[u8; 16] = b"9bc24cb995cb8db3";
/// What the service sends instead of a key to who asks too often.
const LIMIT_REACHED: &str = "2YVhzRFdjR2dDQy9JL25aVXFjQ1RPZ";
/// The format's version since 2008: every field is base64.
const VERSION: &str = "20_02_2008";
const KEY_LEN: usize = 88;
const MAX_FILE: usize = 8 * 1024 * 1024;
const MAX_ANSWER: usize = 8 * 1024;

/// Generators differ in whether they pad base64.
const B64: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

pub fn routes() -> Router<Arc<App>> {
    Router::new().route(
        "/links/dlc",
        post(add_container).layer(DefaultBodyLimit::max(MAX_FILE)),
    )
}

/// A container with what the user chose for all of its packages.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddContainer {
    /// The content of the `.dlc` file.
    container: String,
    /// Names packages that have no name of their own.
    file_name: Option<String>,
    start: Option<bool>,
    password: Option<String>,
    proxy: Option<i64>,
}

async fn add_container(
    State(app): State<Arc<App>>,
    Json(req): Json<AddContainer>,
) -> ApiResult<Json<serde_json::Value>> {
    let ids = add(&app.engine, req, SERVICE)
        .await
        .map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    Ok(Json(serde_json::json!({ "packageIds": ids })))
}

async fn add(engine: &Arc<Engine>, req: AddContainer, service: &str) -> Result<Vec<i64>> {
    let container = Container::parse(&req.container)?;
    let key = fetch_key(service, &container.key).await?;
    let packages = container.open(&key)?;
    let file_name = req.file_name.as_deref().map(|n| {
        let stem = n.len().saturating_sub(4);
        match n.get(stem..) {
            Some(end) if end.eq_ignore_ascii_case(".dlc") => &n[..stem],
            _ => n,
        }
    });
    let mut ids = Vec::new();
    for package in packages {
        let id = engine
            .add_links(AddLinks {
                links: package.links.join("\n"),
                package_name: package.name.or(file_name.map(str::to_string)),
                passwords: Some(package.passwords.join("\n")),
                password: req.password.clone(),
                start: req.start.unwrap_or_default(),
                proxy: req.proxy,
                ..Default::default()
            })
            .await?;
        ids.push(id);
    }
    tracing::info!(packages = ids.len(), "DLC container added");
    Ok(ids)
}

fn invalid() -> anyhow::Error {
    anyhow!(crate::msg!("server_dlc_invalid"))
}

/// The two parts of the file, still encrypted.
struct Container {
    data: Vec<u8>,
    key: String,
}

#[derive(Debug, PartialEq)]
struct Package {
    name: Option<String>,
    passwords: Vec<String>,
    links: Vec<String>,
}

impl Container {
    fn parse(text: &str) -> Result<Self> {
        let text: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '\u{feff}')
            .collect();
        if !text.chars().all(|c| is_base64(c) || c == '=') || text.len() <= KEY_LEN {
            return Err(invalid());
        }
        let (data, key) = text.split_at(text.len() - KEY_LEN);
        let data = B64.decode(data).map_err(|_| invalid())?;
        if data.is_empty() || data.len() % 16 != 0 {
            return Err(invalid());
        }
        Ok(Self {
            data,
            key: key.to_string(),
        })
    }

    fn open(self, key: &[u8; 16]) -> Result<Vec<Package>> {
        // Inside is base64 again. Generators fill the last block with spaces, zeros or PKCS#7, some
        // with two of them: whatever is no base64 goes.
        let inner: String = decrypt(self.data, key, key)?
            .into_iter()
            .map(char::from)
            .filter(|c| is_base64(*c))
            .collect();
        let xml = B64
            .decode(inner)
            .ok()
            .and_then(|xml| String::from_utf8(xml).ok())
            .ok_or_else(invalid)?;
        packages(&xml)
    }
}

fn is_base64(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '+' || c == '/'
}

fn decrypt(mut data: Vec<u8>, key: &[u8; 16], iv: &[u8; 16]) -> Result<Vec<u8>> {
    let plain = Aes128CbcDec::new(key.into(), iv.into())
        .decrypt_padded::<NoPadding>(&mut data)
        .map_err(|_| invalid())?;
    Ok(plain.to_vec())
}

/// Asks the service for the key of a container.
async fn fetch_key(service: &str, key: &str) -> Result<[u8; 16]> {
    let answer = ask(service, key).await.map_err(|e| {
        tracing::warn!("DLC key service: {e:#}");
        anyhow!(crate::msg!("server_dlc_serviceFailed"))
    })?;
    let wrapped = answer
        .split_once("<rc>")
        .and_then(|(_, rest)| rest.split_once("</rc>"))
        .map(|(key, _)| key.trim())
        .unwrap_or_default();
    if wrapped == LIMIT_REACHED {
        return Err(anyhow!(crate::msg!("server_dlc_limit")));
    }
    unwrap_key(wrapped).ok_or_else(|| anyhow!(crate::msg!("server_dlc_noKey")))
}

async fn ask(service: &str, key: &str) -> Result<String> {
    let query = [("srcType", "dlc"), ("destType", PROGRAM), ("data", key)];
    let mut answer = crate::release::own_client()
        .get(url::Url::parse_with_params(service, query)?)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        // The address holds the container's key: nothing for the log.
        .map_err(reqwest::Error::without_url)?;
    // Its answer to a key it cannot open.
    if answer.status() == StatusCode::INTERNAL_SERVER_ERROR {
        return Ok(String::new());
    }
    answer
        .error_for_status_ref()
        .map_err(reqwest::Error::without_url)?;
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(reqwest::Error::without_url)? {
        body.extend_from_slice(&chunk);
        anyhow::ensure!(body.len() <= MAX_ANSWER, "the answer is too long");
    }
    String::from_utf8(body).context("the answer is no text")
}

fn unwrap_key(wrapped: &str) -> Option<[u8; 16]> {
    let block = B64.decode(wrapped).ok()?.get(..16)?.to_vec();
    decrypt(block, PROGRAM_KEY, PROGRAM_IV)
        .ok()?
        .try_into()
        .ok()
}

#[derive(Deserialize)]
struct XmlDlc {
    #[serde(default)]
    header: XmlHeader,
    content: XmlContent,
}

#[derive(Default, Deserialize)]
struct XmlHeader {
    #[serde(rename = "dlcxmlversion", default)]
    version: String,
}

#[derive(Deserialize)]
struct XmlContent {
    #[serde(rename = "package", default)]
    packages: Vec<XmlPackage>,
}

#[derive(Deserialize)]
struct XmlPackage {
    #[serde(rename = "@name", default)]
    name: String,
    #[serde(rename = "@passwords", default)]
    passwords: String,
    #[serde(rename = "file", default)]
    files: Vec<XmlFile>,
}

#[derive(Deserialize)]
struct XmlFile {
    #[serde(rename = "url", default)]
    urls: Vec<String>,
    /// Before `VERSION` passwords were with the files.
    #[serde(rename = "password", default)]
    passwords: Vec<String>,
}

impl XmlDlc {
    /// Whether the fields are plain text, as in the first version of the format. That one has no
    /// number, but its links show it: base64 has no colon. Guessing for each field alone would
    /// change a password like `YWJj`, which is base64 too.
    fn is_plain(&self) -> bool {
        let mut files = self.content.packages.iter().flat_map(|p| &p.files);
        decoded(&self.header.version) != VERSION
            && files.any(|f| f.urls.iter().any(|u| u.contains("://")))
    }
}

/// The packages with links Haul can load.
fn packages(xml: &str) -> Result<Vec<Package>> {
    let xml = xml.trim_matches(|c: char| c.is_whitespace() || c == '\0' || c == '\u{feff}');
    let dlc: XmlDlc = quick_xml::de::from_str(xml).map_err(|_| invalid())?;
    let field = if dlc.is_plain() { plain } else { decoded };
    let packages: Vec<Package> = dlc
        .content
        .packages
        .into_iter()
        .map(|p| {
            let urls: Vec<String> = p
                .files
                .iter()
                .flat_map(|f| &f.urls)
                .map(|u| field(u))
                .collect();
            let mut all = passwords(&field(&p.passwords));
            for more in p.files.iter().flat_map(|f| &f.passwords) {
                for password in passwords(&field(more)) {
                    if !all.contains(&password) {
                        all.push(password);
                    }
                }
            }
            Package {
                // "n.A." is JDownloader's own word for a package without a name.
                name: Some(field(&p.name)).filter(|n| !n.is_empty() && n != "n.A."),
                passwords: all,
                links: parse_links(&urls.join("\n")),
            }
        })
        .filter(|p| !p.links.is_empty())
        .collect();
    if packages.is_empty() {
        return Err(anyhow!(crate::msg!("server_links_noneValid")));
    }
    Ok(packages)
}

fn plain(raw: &str) -> String {
    raw.trim().to_string()
}

/// A base64 field; what is none is taken as it is.
fn decoded(raw: &str) -> String {
    let raw = raw.trim();
    B64.decode(raw)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| raw.to_string())
        .trim()
        .to_string()
}

/// One password as it is, or several as `{"one", "two"}`.
fn passwords(text: &str) -> Vec<String> {
    static BETWEEN: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r#""\s*,\s*""#).unwrap());
    let list = text
        .strip_prefix('{')
        .and_then(|t| t.strip_suffix('}'))
        .and_then(|t| t.trim().strip_prefix('"'))
        .and_then(|t| t.strip_suffix('"'));
    let all: Vec<&str> = match list {
        Some(list) => BETWEEN.split(list).collect(),
        None => vec![text],
    };
    all.into_iter()
        .filter(|p| !p.trim().is_empty())
        .map(str::to_string)
        .collect()
}
