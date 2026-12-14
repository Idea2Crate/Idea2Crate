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
    collections::BTreeMap,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read, Seek},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

pub(super) const FORMAT_VERSION: u32 = 2;
pub(super) const EXTENSION: &str = "i2app";
pub const MAX_INSTALL_BYTES: u64 = 96 * 1024 * 1024;
pub(super) const MANIFEST: &str = "version.json";
// WebAssembly core binary magic and version, separate from the package format version.
const WASM_HEADER: &[u8; 8] = b"\0asm\x01\0\0\0";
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
}

#[derive(Clone, Serialize)]
pub struct InstallInfo {
    #[serde(flatten)]
    pub application: Application,
    pub app_version: String,
}

#[derive(Clone)]
pub struct Bundle {
    pub entry: String,
    pub assets: Assets,
    pub install: Option<InstallInfo>,
}

impl Bundle {
    pub(super) fn thread_runtime_path(&self) -> String {
        self.entry.rsplit_once('/').map_or_else(
            || THREAD_MODULE.to_owned(),
            |(parent, _)| format!("{parent}/{THREAD_MODULE}"),
        )
    }

    fn with_version(
        mut self,
        app_version: Option<String>,
        wasm_bindgen_version: Option<String>,
        application: Option<Application>,
    ) -> Result<Self> {
        let version = Version {
            format_version: FORMAT_VERSION,
            entry: self.entry.clone(),
            packer_version: env!("CARGO_PKG_VERSION").to_owned(),
            app_version,
            wasm_bindgen_version,
            application,
        };
        self.install = version
            .application
            .is_some()
            .then(|| install_info(&version, &self.assets))
            .transpose()?;
        self.assets
            .insert(MANIFEST.into(), serde_json::to_vec_pretty(&version)?.into());
        Ok(self)
    }
}

pub fn pack(options: PackOptions) -> Result<()> {
    let output_path = options
        .output
        .unwrap_or_else(|| options.source.with_extension(EXTENSION));
    if output_path.extension() != Some(OsStr::new(EXTENSION)) {
        return Err("output path must end in .i2app".into());
    }
    let (mut bundle, wasm_bindgen_version) =
        load_bindings(&options.source, &options.bindings, false, read_asset)?;
    let application = if let Some(app_id) = options.app_id {
        let application = Application {
            app_id,
            name: options
                .name
                .ok_or("an installable bundle requires --name")?,
            host_api: DESKTOP_API_VERSION.to_owned(),
            icon: options.icon.as_ref().map(|_| "icon.png".to_owned()),
            desktop_settings: options.desktop_settings,
        };
        if let Some(icon) = options.icon {
            bundle.assets.insert("icon.png".into(), read_asset(&icon)?);
        }
        Some(application)
    } else {
        None
    };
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
    if bundle.install.is_some() && output.as_file().metadata()?.len() > MAX_INSTALL_BYTES {
        return Err("bundle exceeds the desktop install limit".into());
    }
    output
        .persist(&output_path)
        .map_err(|error| format!("could not write {}: {error}", output_path.display()))?;
    Ok(())
}

fn load_bindings(
    path: &Path,
    bindings: &BindingOptions,
    strip_names: bool,
    load: fn(&Path) -> Result<Asset>,
) -> Result<(Bundle, Option<String>)> {
    match path.extension().and_then(OsStr::to_str) {
        Some("wasm") => {
            let (bundle, version) = read_wasm_bindings(path, bindings, strip_names)?;
            Ok((bundle, Some(version)))
        }
        Some("js") => Ok((
            read_bindings(path, load)?,
            bindings.wasm_bindgen_version.clone(),
        )),
        _ => Err("expected .wasm or .js with wasm-bindgen web bindings".into()),
    }
}

pub fn open(path: &Path, bindings: &BindingOptions, on_demand: bool) -> Result<Bundle> {
    if path.extension() == Some(OsStr::new(EXTENSION)) {
        return read_archive(path, on_demand);
    }
    let load = if on_demand { open_asset } else { read_asset };
    let (bundle, version) = load_bindings(path, bindings, !on_demand, load)?;
    bundle.with_version(None, version, None)
}

pub fn open_catalog(path: &Path) -> Result<Bundle> {
    let bundle = read_archive(path, true)?;
    if bundle.install.is_none() {
        return Err(
            "repackage this app with --app-id, --name, and --app-version to install it".into(),
        );
    }
    Ok(bundle)
}

fn read_version(source: &mut ZipArchive<impl Read + Seek>) -> Result<Version> {
    let manifest = source
        .by_name(MANIFEST)
        .map_err(|error| format!("could not read {MANIFEST}: {error}"))?;
    let metadata: Version = serde_json::from_reader(manifest)
        .map_err(|error| format!("invalid {MANIFEST}: {error}"))?;
    let format_version = metadata.format_version;
    if format_version != FORMAT_VERSION {
        return Err(format!(
            "unsupported bundle format {format_version}; repack the application with this version of i2app"
        )
        .into());
    }
    Ok(metadata)
}

fn read_archive(path: &Path, on_demand: bool) -> Result<Bundle> {
    let source = Asset::file(File::open(path)?)?;
    let mut archive = ZipArchive::new(source.reader())?;
    let metadata = read_version(&mut archive)?;
    if metadata.application.is_some() && source.len() > MAX_INSTALL_BYTES {
        return Err("bundle exceeds the desktop install limit".into());
    }
    let stem = metadata
        .entry
        .strip_suffix(".js")
        .filter(|stem| !stem.is_empty() && !stem.contains(['/', '\\']))
        .ok_or("version.json entry must name a root-level JS file")?;
    let wasm = format!("{stem}_bg.wasm");
    let glue = format!("{stem}_bg.js");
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
            || name == metadata.entry
            || name == wasm
            || name == glue
            || (name.starts_with("snippets/") && is_js(Path::new(&name)));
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
        if !on_demand {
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
    for name in [&metadata.entry, &wasm] {
        if !assets.contains_key(name) {
            return Err(format!("bundle is missing {name}").into());
        }
    }
    let install = metadata
        .application
        .is_some()
        .then(|| install_info(&metadata, &assets))
        .transpose()?;
    Ok(Bundle {
        entry: metadata.entry,
        assets,
        install,
    })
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
    let parse = |api: &str| -> Option<(u32, u32)> {
        let (major, minor) = api.split_once('.')?;
        if !major
            .bytes()
            .chain(minor.bytes())
            .all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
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
                let mut signature = [0; 8];
                asset.len() <= 512 * 1024
                    && asset.reader().read_exact(&mut signature).is_ok()
                    && &signature == b"\x89PNG\r\n\x1a\n"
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

fn collect_snippets(
    path: &Path,
    prefix: &str,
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
        if kind.is_dir() || (kind.is_file() && is_js(&path)) {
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
                collect_snippets(&path, &name, load, assets)?;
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
