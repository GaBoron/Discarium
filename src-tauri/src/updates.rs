use anyhow::{Context, Result, ensure};
use reqwest::{StatusCode, blocking::Response, header::LOCATION};
use semver::Version;
use serde::Serialize;

const RELEASES: &str = "https://github.com/GaBoron/Discarium/releases";
const UNAVAILABLE: &str = "暂时无法连接 GitHub";
const INVALID: &str = "无法识别发布版本";

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Update {
    Unpublished,
    Current,
    Available { tag: String, asset: bool },
}

fn version(tag: &str) -> Result<Version> {
    let value = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let number = Version::parse(value).ok().context(INVALID)?;
    ensure!(number.pre.is_empty() && number.build.is_empty(), INVALID);
    Ok(number)
}

// Only accept this repository's stable tags, never a URL supplied by the webview.
pub fn release_url(tag: Option<&str>, download: bool) -> Result<String> {
    let Some(tag) = tag else {
        ensure!(!download, INVALID);
        return Ok(RELEASES.to_owned());
    };
    let number = version(tag)?;
    if download {
        Ok(format!("{RELEASES}/download/{tag}/Discarium-{number}.exe"))
    } else {
        Ok(format!("{RELEASES}/tag/{tag}"))
    }
}

pub fn inspect(
    location: &str,
    current: &str,
    probe: impl FnOnce(&str) -> Result<bool>,
) -> Result<Update> {
    if location.trim_end_matches('/') == RELEASES {
        return Ok(Update::Unpublished);
    }
    let tag = location
        .strip_prefix(RELEASES)
        .and_then(|path| path.strip_prefix("/tag/"))
        .context(INVALID)?;
    if version(tag)? <= version(current)? {
        return Ok(Update::Current);
    }
    let url = release_url(Some(tag), true)?;
    Ok(Update::Available {
        tag: tag.to_owned(),
        asset: probe(&url).unwrap_or(false),
    })
}

fn redirect(response: &Response) -> Result<&str> {
    ensure!(response.status().is_redirection(), UNAVAILABLE);
    response
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .context(UNAVAILABLE)
}

pub fn check() -> Result<Update> {
    // The shared client disables redirects. Read the tag without downloading
    // release pages or following the binary's signed storage URL.
    let client = crate::online::client()?;
    let latest = client
        .head(format!("{RELEASES}/latest"))
        .send()
        .ok()
        .context(UNAVAILABLE)?;
    inspect(redirect(&latest)?, env!("CARGO_PKG_VERSION"), |url| {
        let response = client.head(url).send()?;
        match response.status() {
            StatusCode::OK => Ok(true),
            StatusCode::NOT_FOUND => Ok(false),
            _ => {
                Ok(redirect(&response)?
                    .starts_with("https://release-assets.githubusercontent.com/"))
            }
        }
    })
}

pub fn open(tag: Option<&str>, download: bool) -> Result<()> {
    let url = release_url(tag, download)?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(url)
            .spawn()
            .ok()
            .context("无法打开发布链接")?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        anyhow::bail!("无法打开发布链接")
    }
}
