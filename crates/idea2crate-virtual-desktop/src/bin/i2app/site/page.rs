use crate::{Result, asset::Assets, embedded, mounts::validate_path, package, site::URL_COMPONENT};
use percent_encoding::utf8_percent_encode;
use std::path::Path;

pub fn render_export(
    name: &str,
    bindings: &str,
    download: Option<&str>,
    links: &[String],
    service_worker: bool,
    assets: &mut Assets,
) -> Result<String> {
    if name.trim().is_empty() {
        return Err("demo page name must not be empty".into());
    }
    if download.is_some_and(|url| !url.starts_with("https://")) {
        return Err("--download must be an HTTPS URL".into());
    }
    let stem = bindings
        .strip_suffix(".js")
        .ok_or("bindings must name the generated .js file")?;
    let wasm = asset_url(&format!("{stem}_bg.wasm"), assets)?;
    let bindings = asset_url(bindings, assets)?;
    let download =
        download.map_or_else(String::new, |url| anchor(Some("download"), name, None, url));
    let name = escape(name);
    let link_html = render_links(links, assets)?;
    let mut html = String::new();
    let mut rest = embedded::PUBLIC_PAGE;
    while let Some((text, marker)) = rest.split_once("{{") {
        let (key, remaining) = marker.split_once("}}").expect("complete template marker");
        html.push_str(text);
        html.push_str(match key {
            "APP_NAME" => &name,
            "APP_BINDINGS" => &bindings,
            "APP_WASM" => &wasm,
            "APP_DOWNLOAD" => &download,
            "APP_LINKS" => &link_html,
            "APP_ICON" if assets.contains_key("icon.png") => {
                r#"<link rel="icon" href="./icon.png">"#
            }
            "APP_ICON" => "",
            "APP_ISOLATION" if service_worker => " data-isolation",
            "APP_ISOLATION" => "",
            _ => unreachable!("unknown site template marker: {key}"),
        });
        rest = remaining;
    }
    html.push_str(rest);
    Ok(html)
}

pub(super) fn render_links(links: &[String], assets: &mut Assets) -> Result<String> {
    let mut link_html = String::new();
    for [label, target] in links.as_chunks::<2>().0 {
        let (label, label_zh) = label
            .split_once('|')
            .map_or((label.as_str(), None), |(en, zh)| (en, Some(zh)));
        if label.trim().is_empty() || label_zh.is_some_and(|label| label.trim().is_empty()) {
            return Err("--link labels must not be empty".into());
        }
        let href = if target.starts_with("https://") {
            target.clone()
        } else {
            let path = Path::new(target);
            let file = path
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.starts_with('.') && package::is_site_asset(path))
                .ok_or("--link requires an HTTPS URL or a supported public file")?;
            validate_path(file)?;
            let entry = format!("links/{file}");
            if assets.contains_key(&entry) {
                return Err(format!("duplicate site entry {entry:?}").into());
            }
            let href = format!("./links/{}", utf8_percent_encode(file, URL_COMPONENT));
            assets.insert(entry, package::read_asset(path)?);
            href
        };
        link_html.push_str(&anchor(None, label, label_zh, &href));
    }
    Ok(link_html)
}

fn anchor(id: Option<&str>, label: &str, label_zh: Option<&str>, href: &str) -> String {
    let id = id.map_or_else(String::new, |id| format!(r#" id="{}""#, escape(id)));
    let translation = label_zh
        .map(|label| format!(r#" data-label-zh="{}""#, escape(label)))
        .unwrap_or_default();
    format!(
        r#"<a{id}{translation} href="{}" target="_blank" rel="noopener">{}</a>"#,
        escape(href),
        escape(label),
    )
}

fn asset_url(path: &str, assets: &Assets) -> Result<String> {
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
        || !assets.contains_key(path)
    {
        return Err(format!("site asset is missing or invalid: {path:?}").into());
    }
    let encoded = path
        .split('/')
        .map(|part| utf8_percent_encode(part, URL_COMPONENT).to_string())
        .collect::<Vec<_>>()
        .join("/");
    Ok(format!("./{encoded}"))
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
