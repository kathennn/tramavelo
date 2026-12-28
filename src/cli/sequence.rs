//! Immutable sequence identity and one durable receipt per committed frame.
use super::{atomic, R};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
};

pub(super) const MANIFEST: &str = "render-manifest.json";
const RECORDS: &str = ".tramavelo-frames";
const SCHEMA: u32 = 1;
const MAX_MANIFEST: u64 = 2_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Fingerprint {
    pub sha256: String,
    pub bytes: u64,
}

pub(super) fn fingerprint(path: &Path) -> R<Fingerprint> {
    if !fs::metadata(path)?.is_file() {
        return Err(format!("not a regular file: {}", path.display()).into());
    }
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let bytes = io::copy(&mut file, &mut hash)?;
    Ok(Fingerprint {
        bytes,
        sha256: format!("{:x}", hash.finalize()),
    })
}

pub(super) fn input_fingerprints(
    scene: &Path,
    flags: &[(&str, Option<&str>)],
) -> R<BTreeMap<String, Fingerprint>> {
    let mut result = BTreeMap::new();
    result.insert("scene".to_owned(), fingerprint(scene)?);
    for (name, path) in flags {
        if let Some(path) = path {
            result.insert((*name).to_owned(), fingerprint(Path::new(path))?);
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub schema: u32,
    pub renderer_package: String,
    pub renderer_binary: Fingerprint,
    pub input_files: BTreeMap<String, Fingerprint>,
    pub camera: String,
    pub camera_index: usize,
    pub clip: Option<String>,
    pub clip_index: Option<usize>,
    pub frames: Vec<(usize, f32)>,
    pub settings: Settings,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    pub width: usize,
    pub height: usize,
    pub fps: f32,
    pub coverage_samples: usize,
    pub shadows: usize,
    pub exposure: f32,
    pub backend_requested: String,
    pub backend_selected: String,
    pub png_format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_adapter: Option<tramavelo::render::GpuAdapter>,
}

impl Manifest {
    pub fn schema() -> u32 {
        SCHEMA
    }

    fn check(&self) -> R<()> {
        if self.schema != SCHEMA {
            return Err(format!("unsupported render manifest schema {}", self.schema).into());
        }
        let [first, last] = self.range()?;
        if self.frames.len() > 10_000
            || first > last
            || last > 999_999
            || self
                .frames
                .iter()
                .enumerate()
                .any(|(n, &(i, t))| i != first + n || !t.is_finite())
            || !self.settings.fps.is_finite()
            || !(1.0..=240.0).contains(&self.settings.fps)
            || !(16..=3_840).contains(&self.settings.width)
            || !(16..=3_840).contains(&self.settings.height)
            || self.settings.width * self.settings.height > 8_300_000
            || self.settings.png_format != "rgb8"
        {
            return Err("invalid frame range or output settings in render manifest".into());
        }
        Ok(())
    }

    pub fn range(&self) -> R<[usize; 2]> {
        let first = self
            .frames
            .first()
            .ok_or("render manifest has no frames")?
            .0;
        let last = self.frames.last().unwrap().0;
        Ok([first, last])
    }

    fn incompatibility(&self, other: &Self) -> Option<&'static str> {
        if self.renderer_binary != other.renderer_binary
            || self.renderer_package != other.renderer_package
        {
            Some("renderer binary/version")
        } else if self.input_files != other.input_files {
            Some("scene, motion overlay/assets, lighting, LUT, reference settings or timeline bytes")
        } else if (&self.camera, self.camera_index, &self.clip, self.clip_index)
            != (
                &other.camera,
                other.camera_index,
                &other.clip,
                other.clip_index,
            )
        {
            Some("camera or clip")
        } else if self.frames != other.frames {
            Some("requested frame indices or sample times")
        } else if self.settings != other.settings {
            Some("output settings or selected renderer backend")
        } else {
            None
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: u32,
    index: usize,
    manifest_sha256: String,
    file: Fingerprint,
}

pub(super) struct Sequence {
    pub spec: Manifest,
    identity: String,
    root: PathBuf,
}

fn is_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

pub(super) fn exists(path: &Path) -> R<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn read_regular(path: &Path, max: u64) -> R<Vec<u8>> {
    let m = path.symlink_metadata()?;
    if !m.is_file() || m.len() > max {
        return Err(format!("invalid metadata file: {}", path.display()).into());
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err("render metadata exceeds its size limit".into());
    }
    Ok(bytes)
}

fn read_json<T: DeserializeOwned>(path: &Path, max: u64) -> R<T> {
    Ok(serde_json::from_slice(&read_regular(path, max)?)?)
}

fn write_json(path: &Path, value: &impl Serialize) -> R<()> {
    atomic(path, false, |tmp| {
        let mut file = File::create(tmp)?;
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Ok(())
    })
}

impl Sequence {
    pub fn start(root: &Path, spec: Manifest, resume: bool) -> R<Self> {
        spec.check()?;
        if resume {
            let current = Self::open(root)?;
            if let Some(field) = spec.incompatibility(&current.spec) {
                return Err(format!("cannot resume: incompatible {field}; use the original settings or a new output directory").into());
            }
            current.ensure_records(true)?;
            Ok(current)
        } else {
            fs::create_dir_all(root)?;
            if !is_dir(root) {
                return Err("manifest output must be a real frame directory, not a symlink".into());
            }
            for entry in fs::read_dir(root)? {
                let entry = entry?;
                let name = entry.file_name();
                let tail = name
                    .to_str()
                    .and_then(|n| n.strip_prefix(".render-temp-"))
                    .and_then(|n| n.strip_suffix(".json"));
                let interrupted_manifest =
                    tail.and_then(|n| n.split_once('-')).is_some_and(|(a, b)| {
                        !a.is_empty()
                            && !b.is_empty()
                            && a.bytes().all(|c| c.is_ascii_digit())
                            && b.bytes().all(|c| c.is_ascii_digit())
                    }) && entry.file_type()?.is_file();
                if !interrupted_manifest {
                    return Err("manifest output directory is not empty; use --resume for its existing render, or choose a new directory".into());
                }
            }
            write_json(&root.join(MANIFEST), &spec)?;
            let current = Self::open(root)?;
            current.ensure_records(true)?;
            Ok(current)
        }
    }

    pub fn open(root: &Path) -> R<Self> {
        if !is_dir(root) {
            return Err("manifest output must be an existing real frame directory".into());
        }
        let path = root.join(MANIFEST);
        if !exists(&path)? {
            return Err(
                format!("{} not found; start with render --manifest", path.display()).into(),
            );
        }
        let bytes = read_regular(&path, MAX_MANIFEST)?;
        let spec: Manifest = serde_json::from_slice(&bytes)?;
        spec.check()?;
        Ok(Self {
            spec,
            identity: format!("{:x}", Sha256::digest(&bytes)),
            root: root.to_owned(),
        })
    }

    fn ensure_records(&self, create: bool) -> R<()> {
        let path = self.root.join(RECORDS);
        if create && !exists(&path)? {
            match fs::create_dir(&path) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
                _ => (),
            }
        }
        if !is_dir(&path) {
            return Err(format!("{} must be a real receipt directory", path.display()).into());
        }
        Ok(())
    }

    fn record_path(&self, index: usize) -> PathBuf {
        self.root
            .join(RECORDS)
            .join(format!("frame-{index:06}.json"))
    }

    pub fn frame_path(&self, index: usize) -> PathBuf {
        frame_path(&self.root, index)
    }

    /// A missing PNG can be regenerated. An unrecognized or altered PNG is never overwritten.
    pub fn verified(&self, index: usize) -> R<bool> {
        let path = self.frame_path(index);
        if !exists(&path)? {
            return Ok(false);
        }
        self.ensure_records(false)?;
        let result = (|| -> R<()> {
            if !path.symlink_metadata()?.is_file() {
                return Err("not a regular PNG file".into());
            }
            let record: Record = read_json(&self.record_path(index), 4_096)?;
            if record.schema != SCHEMA
                || record.index != index
                || record.manifest_sha256 != self.identity
                || record.file != fingerprint(&path)?
            {
                return Err("receipt or PNG hash does not match this render".into());
            }
            Ok(())
        })();
        result.map(|()| true).map_err(|error| format!("unverified frame {}: {error}; move that file aside and rerun without changing settings", path.display()).into())
    }

    pub fn save(&self, index: usize, rgb: &[u8]) -> R<()> {
        // Write the small receipt before linking the verified PNG into place.
        // After process death the receipt either precedes its PNG or agrees with it;
        // the former is safe to regenerate using the same build/settings.
        atomic(&self.frame_path(index), false, |tmp| {
            tramavelo::render::save(
                tmp,
                self.spec.settings.width,
                self.spec.settings.height,
                rgb,
            )?;
            File::open(tmp)?.sync_all()?;
            let record = Record {
                schema: SCHEMA,
                index,
                manifest_sha256: self.identity.clone(),
                file: fingerprint(tmp)?,
            };
            let path = self.record_path(index);
            if !exists(&path)? {
                write_json(&path, &record)?;
            }
            let old: Record = read_json(&path, 4_096)?;
            if old != record {
                return Err(format!("receipt for frame {index:06} disagrees with regenerated PNG; keep this directory and start a new render to investigate").into());
            }
            Ok(())
        })
    }
}

pub(super) fn frame_path(root: &Path, index: usize) -> PathBuf {
    root.join(format!("frame-{index:06}.png"))
}

pub(super) fn validate_png(path: &Path, decode: bool) -> R<(usize, usize)> {
    if !path.symlink_metadata()?.is_file() {
        return Err("not a regular PNG file".into());
    }
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
    let info = decoder.read_header_info()?;
    let (w, h) = (info.width as usize, info.height as usize);
    if !(16..=3840).contains(&w) || !(16..=3840).contains(&h) || w * h > 8_300_000 {
        return Err("PNG dimensions outside supported video limits".into());
    }
    if decode {
        let mut reader = decoder.read_info()?;
        if reader.info().animation_control.is_some() {
            return Err("use a still PNG, not animated PNG".into());
        }
        let size = reader
            .output_buffer_size()
            .ok_or("PNG exceeds decoder limits")?;
        let mut pixels = vec![0; size];
        reader.next_frame(&mut pixels)?;
        reader.finish()?;
    }
    Ok((w, h))
}
