use crate::{Result, asset::Assets};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
};

pub const PREFIX: &str = "files/";

#[derive(Clone)]
pub struct FileMapping {
    source: PathBuf,
    logical: String,
}

impl FileMapping {
    pub(super) fn parse(value: &str) -> Result<Self> {
        let (source, logical) = value
            .rsplit_once(':')
            .filter(|(source, logical)| !source.is_empty() && !logical.is_empty())
            .ok_or("expected SOURCE:LOGICAL_PATH")?;
        validate_path(logical)?;
        Ok(Self {
            source: PathBuf::from(source),
            logical: logical.into(),
        })
    }
}

pub fn validate_path(path: &str) -> io::Result<()> {
    if path.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || matches!(part, "." | "..") || part.ends_with(['.', ' ']))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("invalid relative file path {path:?}"),
        ));
    }
    Ok(())
}

pub fn collect(mappings: &[FileMapping]) -> Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    for mapping in mappings {
        let source = &mapping.source;
        if fs::symlink_metadata(source)?.is_symlink() {
            return Err(format!("file source is a symbolic link: {}", source.display()).into());
        }
        visit(
            &source.canonicalize()?,
            &format!("{PREFIX}{}", mapping.logical),
            &mut files,
        )?;
    }
    for name in files.keys() {
        if parents(name).any(|parent| files.contains_key(parent)) {
            return Err(format!("file path conflicts with another entry: {name}").into());
        }
    }
    Ok(files)
}

fn visit(path: &Path, name: &str, files: &mut BTreeMap<String, PathBuf>) -> Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let filename = entry.file_name();
            let filename = filename
                .to_str()
                .ok_or("resource filenames must be UTF-8")?;
            let kind = entry.file_type()?;
            if !filename.starts_with('.') && (kind.is_dir() || kind.is_file()) {
                validate_path(filename)?;
                visit(&entry.path(), &format!("{name}/{filename}"), files)?;
            }
        }
    } else if kind.is_file() {
        if files.insert(name.to_owned(), path.to_owned()).is_some() {
            return Err(format!("multiple sources for {name}").into());
        }
    } else {
        return Err(format!("expected a regular file or directory: {}", path.display()).into());
    }
    Ok(())
}

fn parents(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('/').map(|(index, _)| &name[..index])
}

/// The live layer replaces packaged files at the same path and masks file/tree conflicts.
pub fn overlay(assets: &mut Assets, files: &BTreeMap<String, PathBuf>) {
    if files.is_empty() {
        return;
    }
    assets.retain(|name, _| {
        if !name.starts_with(PREFIX) {
            return true;
        }
        let children = format!("{name}/");
        !(files.contains_key(name)
            || parents(name).any(|parent| files.contains_key(parent))
            || files
                .range(children.clone()..)
                .next()
                .is_some_and(|(path, _)| path.starts_with(&children)))
    });
}

pub fn copy(assets: &mut Assets, mappings: &[FileMapping]) -> Result<()> {
    let files = collect(mappings)?;
    overlay(assets, &files);
    for (name, path) in files {
        let mut bytes = Vec::new();
        open(&path)?.read_to_end(&mut bytes)?;
        assets.insert(name, bytes.into());
    }
    Ok(())
}

pub fn open(path: &Path) -> io::Result<File> {
    if path.canonicalize()? != path || !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            ErrorKind::NotFound,
            "mounted file was replaced",
        ));
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            ErrorKind::NotFound,
            "mounted path is not a file",
        ));
    }
    Ok(file)
}
