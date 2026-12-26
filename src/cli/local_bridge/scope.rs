use super::{Fault, Result};
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, File, OpenOptions},
};
#[cfg(feature = "native-media")]
use std::io::Write;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

const MAX_ASSET: u64 = 96 << 20;
const MAX_TOTAL: u64 = 384 << 20;
const MAX_FILES: usize = 4_096;

pub(super) fn relative(value: &str) -> Result<PathBuf> {
    if value.is_empty() || value.len() > 384 || value.contains('\\') {
        return Err(Fault::scope());
    }
    let mut local = PathBuf::new();
    for name in value.split('/') {
        if !valid_component(name) {
            return Err(Fault::scope());
        }
        local.push(name);
    }
    Ok(local)
}

fn valid_component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 120
        || name == "."
        || name == ".."
        || name.starts_with([' ', '.'])
        || name.ends_with([' ', '.'])
        || name.chars().any(|ch| {
            ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

fn anchored_dir(root: &Path) -> Result<(Dir, PathBuf)> {
    if !root.is_absolute()
        || !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
    {
        return Err(Fault::scope());
    }
    #[cfg(windows)]
    if !matches!(root.components().next(), Some(std::path::Component::Prefix(prefix))
        if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(Fault::scope());
    }
    let root = root.canonicalize().map_err(|_| Fault::scope())?;
    let dir = Dir::open_ambient_dir(&root, ambient_authority()).map_err(|_| Fault::scope())?;
    Ok((dir, root))
}

fn identity(dir: &Dir) -> Result<(u64, u64)> {
    let metadata = dir.dir_metadata().map_err(|_| Fault::scope())?;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(not(windows))]
fn under_identity(descendant: &Path, ancestor: &Dir) -> Result<bool> {
    let id = identity(ancestor)?;
    for path in descendant.ancestors() {
        if !path.is_absolute() {
            break;
        }
        let candidate =
            Dir::open_ambient_dir(path, ambient_authority()).map_err(|_| Fault::scope())?;
        if identity(&candidate)? == id {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(windows)]
fn overlapping(input: &Path, read: &Dir, output: &Path, write: &Dir) -> Result<bool> {
    // Both names are handle-resolved canonical paths. Compare whole components so
    // case variants cannot turn a parent into a separate folder. Do not open the
    // ancestors (in particular, a drive root need not be readable by the owner).
    let normalize = |path: &Path| path.to_string_lossy().to_lowercase().replace('/', "\\");
    let input = PathBuf::from(normalize(input));
    let output = PathBuf::from(normalize(output));
    Ok(input.starts_with(&output)
        || output.starts_with(&input)
        || identity(read)? == identity(write)?)
}

#[cfg(not(windows))]
fn overlapping(input: &Path, read: &Dir, output: &Path, write: &Dir) -> Result<bool> {
    Ok(under_identity(input, write)? || under_identity(output, read)?)
}

fn inside(root: &Dir, path: &Path) -> Result<Dir> {
    let mut dir = root.try_clone().map_err(|_| Fault::scope())?;
    for part in path.iter() {
        dir = dir
            .open_dir_nofollow(Path::new(part))
            .map_err(|_| Fault::scope())?;
    }
    Ok(dir)
}

fn open_file(dir: &Dir, path: &Path) -> Result<File> {
    let (parent, name) = path
        .parent()
        .zip(path.file_name())
        .ok_or_else(Fault::scope)?;
    let dir = inside(dir, parent)?;
    let metadata = dir.symlink_metadata(name).map_err(|_| Fault::scope())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(Fault::scope());
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    cap_std::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
    let file = dir.open_with(name, &options).map_err(|_| Fault::scope())?;
    let metadata = file.metadata().map_err(|_| Fault::scope())?;
    if !metadata.is_file() {
        return Err(Fault::scope());
    }
    if cap_fs_ext::MetadataExt::nlink(&metadata) != 1 {
        return Err(Fault::scope());
    }
    Ok(file)
}

pub(super) struct Scope {
    input: Dir,
    #[cfg(feature = "native-media")]
    output: Dir,
    #[cfg(feature = "native-media")]
    output_name: PathBuf,
    _work: TempDir,
    pub(super) root: PathBuf,
    total: u64,
    files: usize,
}

impl Scope {
    pub(super) fn new(project: &Path, output: &Path) -> Result<(Self, Vec<u8>)> {
        if !project.is_absolute() || project.extension().and_then(|s| s.to_str()) != Some("json") {
            return Err(Fault::scope());
        }
        let name = relative(
            project
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(Fault::scope)?,
        )?;
        let (input, input_name) = anchored_dir(project.parent().ok_or_else(Fault::scope)?)
            .map_err(|_| {
                Fault::new(
                    "project_scope_unavailable",
                    "Could not open the approved project directory.",
                )
            })?;
        let (output, output_name) = anchored_dir(output).map_err(|_| {
            Fault::new(
                "output_scope_unavailable",
                "Could not open the approved output directory.",
            )
        })?;
        if overlapping(&input_name, &input, &output_name, &output).map_err(|_| {
            Fault::new(
                "scope_check_failed",
                "Could not compare the approved directories.",
            )
        })? {
            return Err(Fault::new(
                "invalid_scope",
                "Choose separate, non-overlapping project and output directories.",
            ));
        }
        let work = tempfile::Builder::new()
            .prefix("tramavelo-local-")
            .tempdir()
            .map_err(|_| {
                Fault::new(
                    "working_folder_unavailable",
                    "Could not create the private working directory.",
                )
            })?;
        let root = work.path().join("project");
        fs::create_dir(&root).map_err(|_| {
            Fault::new(
                "working_folder_unavailable",
                "Could not create the private working directory.",
            )
        })?;
        // The timeline compiler canonicalizes every asset before checking its prefix.
        // Use the same representation for the root (including Windows verbatim paths).
        let root = root.canonicalize().map_err(|_| {
            Fault::new(
                "working_folder_unavailable",
                "Could not resolve the private working directory.",
            )
        })?;
        let mut bytes = Vec::new();
        open_file(&input, &name)
            .map_err(|_| {
                Fault::new(
                    "project_read_denied",
                    "Could not open the approved project file.",
                )
            })?
            .take((1 << 20) + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Fault::io())?;
        if bytes.len() > 1 << 20 {
            return Err(Fault::budget());
        }
        Ok((
            Self {
                input,
                #[cfg(feature = "native-media")]
                output,
                #[cfg(feature = "native-media")]
                output_name,
                _work: work,
                root,
                total: 0,
                files: 0,
            },
            bytes,
        ))
    }

    pub(super) fn file(&mut self, rel: &str) -> Result<PathBuf> {
        let rel = relative(rel)?;
        let dest = self.root.join(&rel);
        // Already staged files are immutable for this session.
        if dest.is_file() {
            return Ok(dest);
        }
        if self.files >= MAX_FILES || self.total >= MAX_TOTAL {
            return Err(Fault::budget());
        }
        let mut file = open_file(&self.input, &rel)?;
        let limit = MAX_ASSET.min(MAX_TOTAL - self.total);
        if file.metadata().map_err(|_| Fault::io())?.len() > limit {
            return Err(Fault::budget());
        }
        fs::create_dir_all(dest.parent().ok_or_else(Fault::scope)?).map_err(|_| Fault::io())?;
        let mut staged = tempfile::NamedTempFile::new_in(dest.parent().ok_or_else(Fault::scope)?)
            .map_err(|_| Fault::io())?;
        let count =
            io::copy(&mut (&mut file).take(limit + 1), &mut staged).map_err(|_| Fault::io())?;
        if count > limit {
            return Err(Fault::budget());
        }
        staged.persist_noclobber(&dest).map_err(|_| Fault::io())?;
        self.files += 1;
        self.total += count;
        Ok(dest)
    }

    #[cfg(feature = "native-media")]
    pub(super) fn work(&self) -> &Path {
        self._work.path()
    }

    #[cfg(feature = "native-media")]
    pub(super) fn publish(&self, source: &Path, name: &str, suffix: &str) -> Result<PathBuf> {
        let dest = relative(name)?;
        if dest.components().count() != 1
            || dest.extension().and_then(|s| s.to_str()) != Some(suffix)
        {
            return Err(Fault::scope());
        }
        let (present, _) = anchored_dir(&self.output_name)?;
        if identity(&present)? != identity(&self.output)? {
            return Err(Fault::scope());
        }
        if self.output.symlink_metadata(&dest).is_ok() {
            return Err(Fault::exists());
        }
        let random = tempfile::NamedTempFile::new_in(self.work()).map_err(|_| Fault::io())?;
        let temp = random.path().file_name().ok_or_else(Fault::io)?;
        let mut options = OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        let mut dest_file = self
            .output
            .open_with(temp, &options)
            .map_err(|_| Fault::io())?;
        let copy = (|| {
            let mut input = fs::File::open(source)?;
            io::copy(&mut input, &mut dest_file)?;
            dest_file.flush()?;
            dest_file.sync_all()?;
            Ok::<(), io::Error>(())
        })();
        drop(dest_file);
        let result = copy.and_then(|_| {
            let (present, _) = anchored_dir(&self.output_name)
                .map_err(|_| io::Error::new(io::ErrorKind::PermissionDenied, "output moved"))?;
            if !matches!((identity(&present), identity(&self.output)), (Ok(a), Ok(b)) if a == b) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "output moved",
                ));
            }
            self.output.hard_link(temp, &self.output, &dest)
        });
        let _ = self.output.remove_file(temp);
        match result {
            Ok(()) => Ok(self.output_name.join(dest)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(Fault::exists()),
            Err(_) => Err(Fault::io()),
        }
    }
}
