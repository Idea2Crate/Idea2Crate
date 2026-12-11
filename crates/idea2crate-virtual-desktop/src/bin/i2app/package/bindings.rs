//! Produce and load the files belonging to a WebAssembly entry.
use super::{Bundle, collect_snippets, read_asset};
use crate::{Result, asset::Asset, cli::BindingOptions};
use std::{collections::BTreeMap, fs, io, path::Path, process::Command, str};

const WEB_BUILD_HINT: &str =
    "build an eframe app for wasm32-unknown-unknown with the standard Virtual Desktop entry";

pub(super) fn read_wasm_bindings(
    source: &Path,
    bindings: &BindingOptions,
    strip_names: bool,
) -> Result<(Bundle, String)> {
    // wasm-bindgen treats dots in the output stem as file extensions.
    let stem = source
        .file_stem()
        .ok_or("expected a WASM filename")?
        .to_string_lossy()
        .replace(
            |character: char| !character.is_ascii_alphanumeric() && !matches!(character, '-' | '_'),
            "_",
        );
    let directory = tempfile::tempdir()?;
    let version = generate_bindings(source, directory.path(), &stem, bindings, strip_names)?;
    let bindings = read_bindings(&directory.path().join(format!("{stem}.js")), read_asset)?;
    directory.close()?;
    Ok((bindings, version))
}

fn generate_bindings(
    source: &Path,
    directory: &Path,
    stem: &str,
    bindings: &BindingOptions,
    strip_names: bool,
) -> Result<String> {
    let wasm_bindgen = &bindings.wasm_bindgen;
    let version = Command::new(wasm_bindgen)
        .arg("--version")
        .output()
        .map_err(|error| {
            format!(
                "could not run {}: {error}; select a matching wasm-bindgen with --wasm-bindgen PATH",
                wasm_bindgen.display()
            )
        })?;
    if !version.status.success() {
        return Err(format!(
            "wasm-bindgen --version failed: {}",
            String::from_utf8_lossy(&version.stderr).trim()
        )
        .into());
    }
    let version = str::from_utf8(&version.stdout)?
        .trim()
        .strip_prefix("wasm-bindgen ")
        .filter(|version| !version.is_empty())
        .ok_or("unexpected wasm-bindgen --version output")?;
    if let Some(expected) = &bindings.wasm_bindgen_version
        && version != expected
    {
        return Err(format!(
            "expected wasm-bindgen {expected}, found {version} at {}",
            wasm_bindgen.display()
        )
        .into());
    }

    let mut command = Command::new(wasm_bindgen);
    command.args([
        "--target",
        "web",
        "--no-typescript",
        "--split-linked-modules",
    ]);
    if strip_names {
        command.arg("--remove-name-section");
    }
    let status = command
        .arg("--out-dir")
        .arg(directory)
        .arg(format!("--out-name={stem}"))
        .arg("--")
        .arg(source)
        .status()?;
    if !status.success() {
        return Err(format!(
            "wasm-bindgen failed for {} ({status}); {WEB_BUILD_HINT}",
            source.display()
        )
        .into());
    }
    Ok(version.to_owned())
}

pub(super) fn read_bindings(source: &Path, load: fn(&Path) -> Result<Asset>) -> Result<Bundle> {
    let entry = source
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.contains('\\'))
        .ok_or("expected a UTF-8 filename for the generated JS entry")?;
    let stem = entry.strip_suffix(".js").expect("validated JS entry");
    let directory = source.parent().unwrap_or(Path::new(""));
    let wasm = format!("{stem}_bg.wasm");
    let glue = format!("{stem}_bg.js");
    let script = load(source)?;
    if !str::from_utf8(&script.contents()?)?
        .lines()
        .any(|line| line.trim_start().starts_with("export function start("))
    {
        return Err(format!(
            "{} does not export start() in wasm-bindgen web bindings; {WEB_BUILD_HINT}",
            source.display()
        )
        .into());
    }
    let wasm_asset = load(&directory.join(&wasm))?;
    let mut assets = BTreeMap::from([(entry.to_owned(), script), (wasm, wasm_asset)]);
    let path = directory.join(&glue);
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            assets.insert(glue, load(&path)?);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let snippets = directory.join("snippets");
    match fs::symlink_metadata(&snippets) {
        Ok(metadata) if metadata.is_dir() => {
            collect_snippets(&snippets, "snippets", load, &mut assets)?
        }
        Ok(_) => return Err(format!("expected a directory at {}", snippets.display()).into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    Ok(Bundle {
        entry: entry.to_owned(),
        assets,
        install: None,
    })
}
