//! Read, validate and write the .i2app package format.
mod bindings;

use crate::{
    Result,
    asset::{Asset, Assets},
    cli::{BindingOptions, PackOptions},
    mounts,
};
use bindings::{read_bindings, read_wasm_bindings};
use idea2crate_virtual_desktop::DESKTOP_API_VERSION;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read, Seek},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const FORMAT_VERSION: u32 = 1;
pub(super) const EXTENSION: &str = "i2app";
pub(super) const INSTALLABLE_FORMAT: u32 = 2;
pub const MAX_INSTALL_BYTES: u64 = 96 * 1024 * 1024;
pub(super) const MANIFEST: &str = "version.json";
// WebAssembly core binary magic and version, separate from the package format version.
const WASM_HEADER: &[u8; 8] = b"\0asm\x01\0\0\0";
pub const SITE_INDEX: &str = "site/index.html";
const THREAD_MODULE: &str = "i2app-threads.mjs";

#[derive(Deserialize, Serialize)]
pub(super) struct Version {
    format_version: u32,
    pub(super) entry: String,
    packer_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    app_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wasm_bindgen_version: Option<String>,
    #[serde(default, skip_serializing_if = "Runtime::is_web")]
    pub(super) runtime: Runtime,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    application: Option<Application>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Application {
    pub app_id: String,
    pub name: String,
    pub host_api: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub desktop_settings: bool,
    #[serde(default)]
    pub screen_capture: bool,
}

#[derive(Serialize)]
pub struct InstallInfo {
    #[serde(flatten)]
    pub application: Application,
    pub app_version: String,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Runtime {
    #[default]
    Web,
    Emscripten,
}

impl Runtime {
    pub fn is_web(&self) -> bool {
        matches!(self, Self::Web)
    }

    fn wasm_name(self, stem: &str) -> String {
        match self {
            Self::Web => format!("{stem}_bg.wasm"),
            Self::Emscripten => format!("{stem}.wasm"),
        }
    }

    fn preloaded_data(self, stem: &str) -> Option<String> {
        matches!(self, Self::Emscripten).then(|| format!("{stem}.data"))
    }
}

pub struct Bundle {
    pub entry: String,
    pub assets: Assets,
    pub runtime: Runtime,
}

impl Bundle {
    pub(super) fn thread_runtime_paths(&self) -> Result<BTreeSet<String>> {
        let mut paths = BTreeSet::new();
        if !self.runtime.is_web() {
            return Ok(paths);
        }
        // A built site can keep its generated bindings in a versioned subdirectory.
        for (name, script) in &self.assets {
            let Some(stem) = name.strip_suffix(".js") else {
                continue;
            };
            if !self.assets.contains_key(&format!("{stem}_bg.wasm")) {
                continue;
            }
            let source = script.contents()?;
            if std::str::from_utf8(&source).is_ok_and(|source| {
                source.contains("\"./i2app-threads.mjs\"")
                    || source.contains("'./i2app-threads.mjs'")
            }) {
                let prefix = name.rsplit_once('/').map_or("", |(parent, _)| parent);
                let path = if prefix.is_empty() {
                    THREAD_MODULE.to_owned()
                } else {
                    format!("{prefix}/{THREAD_MODULE}")
                };
                paths.insert(path);
            }
        }
        Ok(paths)
    }

    pub(super) fn application(&self) -> Option<Application> {
        serde_json::from_slice::<Version>(&self.assets.get(MANIFEST)?.contents().ok()?)
            .ok()?
            .application
    }

    fn with_version(
        mut self,
        app_version: Option<String>,
        wasm_bindgen_version: Option<String>,
        application: Option<Application>,
    ) -> Result<Self> {
        let version = Version {
            format_version: if application.is_some() {
                INSTALLABLE_FORMAT
            } else {
                FORMAT_VERSION
            },
            entry: self.entry.clone(),
            packer_version: env!("CARGO_PKG_VERSION").to_owned(),
            app_version,
            wasm_bindgen_version,
            runtime: self.runtime,
            application,
        };
        if version.application.is_some() {
            install_info(&version, &self.assets)?;
        }
        self.assets
            .insert(MANIFEST.into(), serde_json::to_vec_pretty(&version)?.into());
        Ok(self)
    }
}

pub fn pack(options: PackOptions) -> Result<()> {
    let output_path = match options.output {
        Some(path) => path,
        None if options.site => return Err("pack --site requires --output <app.i2app>".into()),
        None => options.source.with_extension(EXTENSION),
    };
    if output_path.extension() != Some(OsStr::new(EXTENSION)) {
        return Err("output path must end in .i2app".into());
    }
    let (mut bundle, wasm_bindgen_version) = if options.site {
        (
            read_site(&options.source)?,
            options.bindings.wasm_bindgen_version,
        )
    } else {
        match options.source.extension().and_then(OsStr::to_str) {
            Some("wasm") => {
                let (bundle, version) =
                    read_wasm_bindings(&options.source, &options.bindings, false)?;
                (bundle, Some(version))
            }
            Some("js") => (
                read_bindings(&options.source, read_asset)?,
                options.bindings.wasm_bindgen_version,
            ),
            _ => return Err("expected .wasm, .js, or --site with a built site directory".into()),
        }
    };
    let application = if let Some(app_id) = options.app_id {
        let application = Application {
            app_id,
            name: options
                .name
                .ok_or("an installable bundle requires --name")?,
            host_api: DESKTOP_API_VERSION.to_owned(),
            icon: options.icon.as_ref().map(|_| "icon.png".to_owned()),
            desktop_settings: options.desktop_settings,
            screen_capture: options.screen_capture,
        };
        if let Some(icon) = options.icon {
            bundle.assets.insert("icon.png".into(), read_asset(&icon)?);
        }
        Some(application)
    } else {
        None
    };
    for path in bundle.thread_runtime_paths()? {
        bundle.assets.remove(&path);
    }
    let mut bundle = bundle.with_version(options.app_version, wasm_bindgen_version, application)?;
    mounts::copy(&mut bundle.assets, &options.copy.files)?;

    let parent = output_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    let mut archive = ZipWriter::new(output.as_file_mut());
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, asset) in bundle.assets {
        archive.start_file(name, stored)?;
        io::copy(&mut asset.reader(), &mut archive)?;
    }
    archive.finish()?;
    output
        .persist(&output_path)
        .map_err(|error| format!("could not write {}: {error}", output_path.display()))?;
    Ok(())
}

pub fn read_site(source: &Path) -> Result<Bundle> {
    let mut assets = BTreeMap::new();
    collect_files(source, "site", is_site_asset, read_asset, &mut assets)?;
    if !assets.contains_key(SITE_INDEX) {
        return Err("site directory must contain index.html".into());
    }
    Ok(Bundle {
        entry: SITE_INDEX.to_owned(),
        assets,
        runtime: Runtime::Web,
    })
}

pub fn open(path: &Path, bindings: &BindingOptions, strip_names: bool) -> Result<Bundle> {
    match path.extension().and_then(OsStr::to_str) {
        Some("wasm") => {
            let (bundle, version) = read_wasm_bindings(path, bindings, strip_names)?;
            bundle.with_version(None, Some(version), None)
        }
        Some("js") => read_bindings(path, read_asset)?.with_version(
            None,
            bindings.wasm_bindgen_version.clone(),
            None,
        ),
        _ => read_bundle(path),
    }
}

fn read_bundle(path: &Path) -> Result<Bundle> {
    Ok(read_archive(&Asset::file(File::open(path)?)?, false)?.0)
}

pub fn open_for_serve(path: &Path, bindings: &BindingOptions) -> Result<Bundle> {
    match path.extension().and_then(OsStr::to_str) {
        Some("wasm") => open(path, bindings, false),
        Some("js") => read_bindings(path, open_asset)?.with_version(
            None,
            bindings.wasm_bindgen_version.clone(),
            None,
        ),
        _ => Ok(read_archive(&Asset::file(File::open(path)?)?, true)?.0),
    }
}

pub fn open_catalog(path: &Path) -> Result<(Asset, Bundle, InstallInfo)> {
    let archive = Asset::file(File::open(path)?)?;
    if archive.len() > MAX_INSTALL_BYTES {
        return Err("bundle exceeds the desktop install limit".into());
    }
    let (bundle, install) = read_archive(&archive, true)?;
    let info = install
        .ok_or("repackage this app with --app-id, --name, and --app-version to install it")?;
    Ok((archive, bundle, info))
}

pub fn is_installable(path: &Path) -> Result<bool> {
    if path.extension() != Some(OsStr::new(EXTENSION)) {
        return Ok(false);
    }
    let mut archive = ZipArchive::new(File::open(path)?)?;
    Ok(read_version(&mut archive)?.format_version == INSTALLABLE_FORMAT)
}

fn read_version(source: &mut ZipArchive<impl Read + Seek>) -> Result<Version> {
    let manifest = source
        .by_name(MANIFEST)
        .map_err(|error| format!("could not read {MANIFEST}: {error}"))?;
    let invalid_manifest = |error| format!("invalid {MANIFEST}: {error}");
    let metadata: serde_json::Value =
        serde_json::from_reader(manifest).map_err(invalid_manifest)?;
    let format_version = metadata["format_version"]
        .as_u64()
        .ok_or("version.json must contain an integer format_version")?;
    if ![FORMAT_VERSION, INSTALLABLE_FORMAT]
        .map(u64::from)
        .contains(&format_version)
    {
        return Err(format!(
            "unsupported bundle format {format_version}; supported formats are {FORMAT_VERSION} and {INSTALLABLE_FORMAT}"
        )
        .into());
    }
    let metadata: Version = serde_json::from_value(metadata).map_err(invalid_manifest)?;
    if metadata.format_version == FORMAT_VERSION && metadata.application.is_some() {
        return Err("application metadata requires format 2".into());
    }
    Ok(metadata)
}

fn read_archive(source: &Asset, on_demand: bool) -> Result<(Bundle, Option<InstallInfo>)> {
    let mut archive = ZipArchive::new(source.reader())?;
    let metadata = read_version(&mut archive)?;
    let runtime = metadata.runtime;
    let entry = metadata.entry.clone();
    let bindings = if entry == SITE_INDEX {
        if !runtime.is_web() {
            return Err("Emscripten bundle entry must name a root-level JS file".into());
        }
        None
    } else {
        let stem = entry
            .strip_suffix(".js")
            .filter(|stem| !stem.is_empty() && !stem.contains(['/', '\\']))
            .ok_or("version.json entry must name a root-level JS file or site/index.html")?;
        Some((
            runtime.wasm_name(stem),
            format!("{stem}_bg.js"),
            runtime.preloaded_data(stem),
        ))
    };
    let mut assets = BTreeMap::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index)?;
        let name = file.name()?.into_owned();
        let mount = name.strip_prefix(mounts::PREFIX);
        let valid = mount.is_some_and(|path| mounts::validate_path(path).is_ok())
            || name == MANIFEST
            || metadata
                .application
                .as_ref()
                .and_then(|app| app.icon.as_deref())
                == Some(name.as_str())
            || match &bindings {
                Some((wasm, glue, data)) => {
                    name == entry
                        || &name == wasm
                        || &name == glue
                        || (runtime.is_web() && name == THREAD_MODULE)
                        || data.as_deref() == Some(name.as_str())
                        || (name.starts_with("snippets/") && is_js(Path::new(&name)))
                }
                None => name.strip_prefix("site/").is_some_and(|name| {
                    !name.contains('\\')
                        && name
                            .split('/')
                            .all(|part| !part.is_empty() && !part.starts_with('.'))
                        && is_site_asset(Path::new(name))
                }),
            };
        if !valid
            || file.enclosed_name().is_none()
            || !file.is_file()
            || file.compression() != CompressionMethod::Stored
            || file.size() != file.compressed_size()
        {
            return Err(format!("unexpected bundle entry {name:?}").into());
        }
        let offset = file.data_start().ok_or("missing bundle entry offset")?;
        let asset = source.slice(offset, file.size())?;
        if !on_demand || name == "icon.png" {
            // Reading through ZipFile checks the checksum for package inspection
            // and export. A locally served ZIP can instead seek into a stored entry.
            io::copy(&mut file, &mut io::sink())?;
        }
        if mount.is_none() {
            validate_wasm_header(Path::new(&name), &asset)?;
        }
        if assets.insert(name.clone(), asset).is_some() {
            return Err(format!("duplicate bundle entry {name:?}").into());
        }
    }
    if !assets.contains_key(&entry) {
        return Err(format!("bundle is missing {entry}").into());
    }
    if let Some((wasm, _, _)) = bindings
        && !assets.contains_key(&wasm)
    {
        return Err(format!("bundle is missing {wasm}").into());
    }
    let install = (metadata.format_version == INSTALLABLE_FORMAT)
        .then(|| install_info(&metadata, &assets))
        .transpose()?;
    Ok((
        Bundle {
            entry,
            assets,
            runtime,
        },
        install,
    ))
}

pub fn inspect_install(source: &Asset) -> Result<(Bundle, InstallInfo)> {
    if source.len() > MAX_INSTALL_BYTES {
        return Err("bundle exceeds the desktop install limit".into());
    }
    let (bundle, install) = read_archive(source, false)?;
    let info = install
        .ok_or("repackage this app with --app-id, --name, and --app-version to install it")?;
    Ok((bundle, info))
}

fn install_info(version: &Version, assets: &Assets) -> Result<InstallInfo> {
    let application = version
        .application
        .clone()
        .ok_or("missing application metadata")?;
    let id = application.app_id.as_bytes();
    if id.len() > 120
        || !id.first().is_some_and(u8::is_ascii_alphanumeric)
        || !id.last().is_some_and(u8::is_ascii_alphanumeric)
        || !id.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
        })
    {
        return Err("app_id must use lowercase ASCII letters, digits, dots or hyphens".into());
    }
    if application.name.trim().is_empty()
        || application.name.chars().count() > 80
        || application.name.chars().any(char::is_control)
    {
        return Err("application name must contain 1 to 80 display characters".into());
    }
    let app_version = version.app_version.clone().ok_or("missing app_version")?;
    if app_version.trim().is_empty()
        || app_version.len() > 80
        || app_version.chars().any(char::is_control)
    {
        return Err("invalid app_version".into());
    }
    if version.entry == SITE_INDEX {
        return Err("desktop installation requires a generated application .js entry".into());
    }
    let parse = |api: &str| -> Option<(u32, u32)> {
        let (major, minor) = api.split_once('.')?;
        Some((major.parse().ok()?, minor.parse().ok()?))
    };
    let (major, minor) =
        parse(&application.host_api).ok_or("invalid host_api; expected major.minor")?;
    let (supported_major, supported_minor) =
        parse(DESKTOP_API_VERSION).expect("valid desktop version");
    if major != supported_major || minor > supported_minor {
        return Err(format!(
            "requires Virtual Desktop API {}; this desktop supports {DESKTOP_API_VERSION}",
            application.host_api
        )
        .into());
    }
    if let Some(icon) = &application.icon
        && (icon != "icon.png"
            || !assets.get(icon).is_some_and(|asset| {
                asset.len() <= 512 * 1024
                    && asset
                        .contents()
                        .is_ok_and(|data| data.starts_with(b"\x89PNG\r\n\x1a\n"))
            }))
    {
        return Err("application icon must be a PNG of at most 512 KiB".into());
    }
    Ok(InstallInfo {
        application,
        app_version,
    })
}

pub(super) fn read_asset(path: &Path) -> Result<Asset> {
    Ok(open_asset(path)?.contents()?.into_owned().into())
}

fn open_asset(path: &Path) -> Result<Asset> {
    let error_at = |error| format!("could not read {}: {error}", path.display());
    if !fs::symlink_metadata(path).map_err(error_at)?.is_file() {
        return Err(format!("expected a regular file at {}", path.display()).into());
    }
    let asset = Asset::file(File::open(path).map_err(error_at)?)?;
    validate_wasm_header(path, &asset)?;
    Ok(asset)
}

fn validate_wasm_header(path: &Path, asset: &Asset) -> Result<()> {
    if path.extension() == Some(OsStr::new("wasm")) {
        let mut header = [0; WASM_HEADER.len()];
        if asset.len() < header.len() as u64 || {
            asset.reader().read_exact(&mut header)?;
            &header != WASM_HEADER
        } {
            return Err(format!(
                "{} has an invalid WebAssembly header; rebuild the WASM file and repack the app",
                path.display()
            )
            .into());
        }
    }
    Ok(())
}

fn collect_files(
    path: &Path,
    prefix: &str,
    accept: fn(&Path) -> bool,
    load: fn(&Path) -> Result<Asset>,
    assets: &mut Assets,
) -> Result<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(format!("expected a directory at {}", path.display()).into());
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() || (kind.is_file() && accept(&path)) {
            let name = entry.file_name();
            let name = name
                .to_str()
                .filter(|name| !name.contains('\\'))
                .ok_or("expected a UTF-8 asset filename")?;
            if name.starts_with('.') {
                continue;
            }
            let name = format!("{prefix}/{name}");
            if kind.is_dir() {
                collect_files(&path, &name, accept, load, assets)?;
            } else {
                assets.insert(name, load(&path)?);
            }
        }
    }
    Ok(())
}

fn is_js(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|value| value.to_str()),
        Some("js" | "mjs")
    )
}

pub(super) fn is_site_asset(path: &Path) -> bool {
    is_js(path)
        || matches!(
            path.extension().and_then(|value| value.to_str()),
            Some(
                "html"
                    | "css"
                    | "wasm"
                    | "bin"
                    | "data"
                    | "json"
                    | "ttf"
                    | "otf"
                    | "woff"
                    | "woff2"
                    | "png"
                    | "webp"
                    | "svg"
                    | "jpg"
                    | "jpeg"
                    | "gif"
                    | "ico"
                    | "txt"
            )
        )
}
