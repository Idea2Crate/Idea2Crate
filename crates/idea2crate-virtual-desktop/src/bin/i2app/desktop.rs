//! Resolve applications once. The caller supplies their contents and public URLs.
use crate::{Result, asset::Assets, cli::AppInputs, embedded, package};
use idea2crate_virtual_desktop::DESKTOP_API_VERSION;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const BUILT_IN_APPS: &[&str] = &[
    "org.idea2crate.app-manager",
    "org.idea2crate.files",
    "org.idea2crate.notes",
    "org.idea2crate.settings",
    "org.idea2crate.task-manager",
];

pub struct Desktop {
    pub assets: Assets,
    pub single_development_app: bool,
    pub attributes: String,
}

pub fn build(
    input: &AppInputs,
    open: impl Fn(&Path) -> Result<package::Bundle>,
    mut publish: impl FnMut(&str, bool, package::Bundle) -> Result<(String, Assets)>,
) -> Result<Desktop> {
    enum Source {
        Bundled,
        Launch,
        Shortcut,
    }
    let paths = input
        .apps
        .iter()
        .map(|path| (path, Source::Launch))
        .chain(input.no_open.iter().map(|path| (path, Source::Shortcut)));
    let multiple = input.apps.len() + input.no_open.len() > 1;
    if multiple && paths.clone().any(|(path, _)| !package::is_package(path)) {
        return Err("multiple app inputs require .i2app packages".into());
    }

    // Resolve replacements before exposing any files from a bundled app.
    let defaults = bundled_apps()?;
    let mut installed = BTreeMap::new();
    let mut development = Vec::new();
    let mut startup = Vec::new();
    for (path, source) in defaults
        .iter()
        .map(|path| (path, Source::Bundled))
        .chain(paths)
    {
        let explicit = !matches!(source, Source::Bundled);
        let bundle =
            open(path).map_err(|error| format!("could not open {}: {error}", path.display()))?;
        let id = if let Some(info) = &bundle.install {
            let id = info.application.app_id.clone();
            installed.insert(id.clone(), (path, explicit, bundle));
            id
        } else if explicit {
            let id = format!("@{}", development.len());
            development.push((id.clone(), (path, true, bundle)));
            id
        } else {
            return Err(format!(
                "repackage {} with --app-id, --name, and --app-version to install it",
                path.display()
            )
            .into());
        };
        match source {
            Source::Launch if !startup.contains(&id) => startup.push(id),
            Source::Shortcut if startup.contains(&id) => {
                return Err(format!(
                    "conflicting startup options for {id}: both positional and --no-open"
                )
                .into());
            }
            _ => {}
        }
    }

    for name in &input.open {
        let id = BUILT_IN_APPS
            .iter()
            .copied()
            .find(|id| {
                (*id == name || id.strip_prefix("org.idea2crate.") == Some(name))
                    && matches!(installed.get(*id), Some((_, false, _)))
            })
            .ok_or_else(|| format!("--open: no bundled application {name:?}"))?;
        if !startup.iter().any(|app| app == id) {
            startup.push(id.to_owned());
        }
    }
    let single_development_app = !multiple && !development.is_empty();
    let mut assets = embedded::workspace();
    let mut packages = Vec::new();
    let mut dev_entries = Vec::new();
    for (id, (path, explicit, mut bundle)) in installed.into_iter().chain(development) {
        let (entries, mut entry) = if let Some(info) = bundle.install.take() {
            let mut entry = serde_json::to_value(info)?;
            entry["preinstalled"] = (!explicit && BUILT_IN_APPS.contains(&id.as_str())).into();
            (&mut packages, entry)
        } else {
            (&mut dev_entries, development_app(&id, path))
        };
        entry["entry"] = bundle.entry.clone().into();
        bundle
            .assets
            .insert("app-worker.mjs".into(), embedded::APP_WORKER.into());
        let (url, resources) = publish(&id, explicit, bundle)?;
        for (name, resource) in resources {
            assets.insert(format!("{url}{name}"), resource);
        }
        if let Some(icon) = entry["icon"].as_str() {
            entry["icon_url"] = format!("{url}{icon}").into();
        }
        entry["url"] = url.into();
        entries.push(entry);
    }
    let catalog =
        serde_json::json!({"packages": packages, "development": dev_entries, "startup": startup});
    assets.insert("catalog.json".into(), serde_json::to_vec(&catalog)?.into());
    let mut attributes = String::new();
    if input.no_system_clipboard {
        attributes.push_str(" data-no-system-clipboard");
    }
    Ok(Desktop {
        assets,
        single_development_app,
        attributes,
    })
}

impl Desktop {
    pub fn page(mut self, entry: &'static [u8], links: &str) -> Assets {
        self.assets.insert("entry.mjs".into(), entry.into());
        let html = embedded::WORKSPACE_HTML
            .replace("{{VERSION}}", env!("CARGO_PKG_VERSION"))
            .replace("{{HOST_API}}", DESKTOP_API_VERSION)
            .replace("{{FORMAT}}", &package::FORMAT_VERSION.to_string())
            .replace("{{OPTIONS}}", &self.attributes)
            .replace("{{LINKS}}", links);
        self.assets
            .insert("index.html".into(), html.into_bytes().into());
        self.assets
    }
}

fn development_app(id: &str, path: &Path) -> serde_json::Value {
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.trim().is_empty())
        .unwrap_or("Web App")
        .replace('_', " ");
    serde_json::json!({
        "app_id": id, "name": name, "host_api": DESKTOP_API_VERSION, "desktop_settings": false
    })
}

fn bundled_apps() -> Result<Vec<PathBuf>> {
    let directory = std::env::current_exe()?.with_file_name("apps");
    if !directory.try_exists()? {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if package::is_package(&path) && entry.file_type()?.is_file() {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}
