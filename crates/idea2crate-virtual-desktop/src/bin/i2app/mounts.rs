use crate::{
    Result,
    asset::{Asset, Assets},
};
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

pub const PREFIX: &str = "files/";
pub const MANIFEST: &str = "mounts.json";

pub type Files = BTreeMap<String, MountedFile>;

struct MountRoot {
    directory: Dir,
    path: PathBuf,
}

#[derive(Clone)]
pub struct MountedFile {
    root: Arc<MountRoot>,
    path: PathBuf,
}

impl MountedFile {
    pub fn source(&self) -> PathBuf {
        self.root.path.join(&self.path)
    }

    pub fn open_live(&self) -> io::Result<File> {
        let file = self.open_file()?;
        if file.metadata()?.nlink() != 1 {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                "mounted file has multiple links",
            ));
        }
        Ok(file.into_std())
    }

    fn open_file(&self) -> io::Result<cap_std::fs::File> {
        let leaf = self.path.file_name().ok_or(ErrorKind::InvalidInput)?;
        let mut directory = self.root.directory.try_clone()?;
        for part in self
            .path
            .parent()
            .ok_or(ErrorKind::InvalidInput)?
            .components()
        {
            directory = directory.open_dir_nofollow(part.as_os_str())?;
        }
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No).nonblock(true);
        let file = directory.open_with(leaf, &options)?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                "mounted path is not a file",
            ));
        }
        Ok(file)
    }
}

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

pub fn collect(mappings: &[FileMapping]) -> Result<Files> {
    let mut files = BTreeMap::new();
    for mapping in mappings {
        let source = &mapping.source;
        let kind = fs::symlink_metadata(source)?.file_type();
        if kind.is_symlink() {
            return Err(format!("file source is a symbolic link: {}", source.display()).into());
        }
        let source = source.canonicalize()?;
        let name = format!("{PREFIX}{}", mapping.logical);
        if kind.is_dir() {
            let root = mount_root(&source)?;
            visit(&root, &root.directory, Path::new(""), &name, &mut files)?;
        } else if kind.is_file() {
            let parent = source.parent().ok_or("missing mounted file directory")?;
            let leaf = source.file_name().ok_or("missing mounted filename")?;
            register(&mount_root(parent)?, PathBuf::from(leaf), name, &mut files)?;
        } else {
            return Err(
                format!("expected a regular file or directory: {}", source.display()).into(),
            );
        }
    }
    for name in files.keys() {
        if parents(name).any(|parent| files.contains_key(parent)) {
            return Err(format!("file path conflicts with another entry: {name}").into());
        }
    }
    Ok(files)
}

fn mount_root(path: &Path) -> io::Result<Arc<MountRoot>> {
    let base = path.ancestors().last().ok_or(ErrorKind::InvalidInput)?;
    let mut directory = Dir::open_ambient_dir(base, ambient_authority())?;
    for part in path
        .strip_prefix(base)
        .map_err(|_| ErrorKind::InvalidInput)?
        .components()
    {
        directory = directory.open_dir_nofollow(part.as_os_str())?;
    }
    Ok(Arc::new(MountRoot {
        directory,
        path: path.to_owned(),
    }))
}

fn visit(
    root: &Arc<MountRoot>,
    directory: &Dir,
    path: &Path,
    name: &str,
    files: &mut Files,
) -> Result<()> {
    for entry in directory.entries()? {
        let entry = entry?;
        let filename = entry.file_name();
        let filename = filename
            .to_str()
            .ok_or("resource filenames must be UTF-8")?;
        let kind = entry.file_type()?;
        if filename.starts_with('.') || (!kind.is_dir() && !kind.is_file()) {
            continue;
        }
        validate_path(filename)?;
        let child_path = path.join(filename);
        let child_name = format!("{name}/{filename}");
        if kind.is_dir() {
            let child_dir = directory.open_dir_nofollow(filename)?;
            visit(root, &child_dir, &child_path, &child_name, files)?;
        } else {
            register(root, child_path, child_name, files)?;
        }
    }
    Ok(())
}

fn register(root: &Arc<MountRoot>, path: PathBuf, name: String, files: &mut Files) -> Result<()> {
    let mounted = MountedFile {
        root: Arc::clone(root),
        path,
    };
    if files.insert(name.clone(), mounted).is_some() {
        return Err(format!("multiple sources for {name}").into());
    }
    Ok(())
}

fn parents(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('/').map(|(index, _)| &name[..index])
}

/// The live layer replaces packaged files at the same path and masks file/tree conflicts.
pub fn overlay(assets: &mut Assets, files: &Files) {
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

pub fn manifest(assets: &Assets, files: &Files, namespace: &str) -> Result<Asset> {
    let prefix = format!("{namespace}{PREFIX}");
    let packaged = assets
        .range(prefix.clone()..)
        .map_while(|(name, asset)| Some((name.strip_prefix(&prefix)?, asset.len())));
    let live = files
        .range(prefix.clone()..)
        .map_while(|(name, file)| Some((name.strip_prefix(&prefix)?, file)))
        .filter_map(|(name, file)| Some((name, file.open_live().ok()?.metadata().ok()?.len())));
    Ok(serde_json::to_vec(&packaged.chain(live).collect::<BTreeMap<_, _>>())?.into())
}

pub fn copy(assets: &mut Assets, mappings: &[FileMapping]) -> Result<()> {
    let files = collect(mappings)?;
    overlay(assets, &files);
    for (name, mounted) in files {
        let mut bytes = Vec::new();
        mounted.open_file()?.read_to_end(&mut bytes)?;
        assets.insert(name, bytes.into());
    }
    Ok(())
}
