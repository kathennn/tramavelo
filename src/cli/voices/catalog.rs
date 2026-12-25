use crate::cli::{atomic, sequence, R};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) const VERSION: &str = "aosp-c5a33e4";
const ORIGIN: &str = "https://android.googlesource.com/platform/external/svox/+/c5a33e4fdc55b63d4aa33aecefcc91b63da921e7/pico/lang/";
pub(super) const ENGINE_NOTICE: &str = include_str!("../../../vendor/pico/notices/ENGINE.txt");
pub(super) const DATA_NOTICE: &str = include_str!("../../../vendor/pico/notices/RESOURCES.txt");
const LICENSE: &str = "AOSP Apache-2.0 notices; binary voice data redistributable, data source not included (Debian non-free)";

pub(super) struct Voice {
    pub id: &'static str,
    pub name: &'static str,
    pub language: &'static str,
    pub notice: &'static str,
    pub assets: [Asset; 2],
}
pub(super) struct Asset {
    file: &'static str,
    size: usize,
    sha256: &'static str,
    embedded: Option<&'static [u8]>,
}
macro_rules! asset {
    ($file:literal, $size:literal, $digest:literal, bundled) => {
        Asset {
            file: $file,
            size: $size,
            sha256: $digest,
            embedded: Some(include_bytes!(concat!(
                "../../../vendor/pico/starter/",
                $file
            ))),
        }
    };
    ($file:literal, $size:literal, $digest:literal) => {
        Asset {
            file: $file,
            size: $size,
            sha256: $digest,
            embedded: None,
        }
    };
}
macro_rules! voice {
    ($id:literal, $name:literal, $lang:literal, $ta:expr, $sg:expr) => {
        Voice {
            id: $id,
            name: $name,
            language: $lang,
            notice: include_str!(concat!("../../../vendor/pico/notices/", $lang, ".txt")),
            assets: [$ta, $sg],
        }
    };
}
pub(super) const VOICES: &[Voice] = &[
    voice!(
        "pico-en-us",
        "Pico English (US)",
        "en-US",
        asset!(
            "en-US_ta.bin",
            650668,
            "3a2a4d23de2a44dbbff50f69dcb9486be53b6d0a871d77cdc35f45c3e25e82aa",
            bundled
        ),
        asset!(
            "en-US_lh0_sg.bin",
            777396,
            "d6946526696d9eb085f7b23b1fbdf7a9986caca658b645e9eb73c6514fd4789d",
            bundled
        )
    ),
    voice!(
        "pico-en-gb",
        "Pico English (UK)",
        "en-GB",
        asset!(
            "en-GB_ta.bin",
            412248,
            "57998f6423236dea25cd572a73b13f371e64155840e31b571eba7fca0b521b7e",
            bundled
        ),
        asset!(
            "en-GB_kh0_sg.bin",
            584436,
            "8f9f5d13a920a9f3371517178d42ce89b835f1e587760c2db280beb593c388fa",
            bundled
        )
    ),
    voice!(
        "pico-es-es",
        "Pico español (España)",
        "es-ES",
        asset!(
            "es-ES_ta.bin",
            256744,
            "b18c60baf249466bf8785d333d8cb4cf1f6b62e5545986f621c66568f1851961",
            bundled
        ),
        asset!(
            "es-ES_zl0_sg.bin",
            605280,
            "82e724d3c788767ec95f0d22b0ab738e677ad397f26ec0bbbf2c07aafdf29000",
            bundled
        )
    ),
    voice!(
        "pico-fr-fr",
        "Pico français (France)",
        "fr-FR",
        asset!(
            "fr-FR_ta.bin",
            381936,
            "d9da5eb3cd7aac7071ab8ff7fee8d716f58572ee5393c1f0a8db946d6bf32f97"
        ),
        asset!(
            "fr-FR_nk0_sg.bin",
            833236,
            "85e2d63cf9f5522ea2a483d25ddd1cb0c6bfeecc39c92884aecfe7d3f179837a"
        )
    ),
    voice!(
        "pico-de-de",
        "Pico Deutsch (Deutschland)",
        "de-DE",
        asset!(
            "de-DE_ta.bin",
            440732,
            "df292826754713d5efb6c95d60582c17753e95856b4c735c3150db722b2c218a"
        ),
        asset!(
            "de-DE_gl0_sg.bin",
            634996,
            "39147b816d08bbbe64b23797804cf691a761ab73a7689ca9e2b6f87ace722654"
        )
    ),
    voice!(
        "pico-it-it",
        "Pico italiano (Italia)",
        "it-IT",
        asset!(
            "it-IT_ta.bin",
            252044,
            "9b243c3470660293691d0d4e000901d7c5d0fa71976b33986e92e93a860ade33"
        ),
        asset!(
            "it-IT_cm0_sg.bin",
            628268,
            "c48be4dc1f5a3c77a3dc4c8a457949b69bc433d674fac4fac91d49c01770e7e4"
        )
    ),
];

#[derive(Serialize)]
pub(super) struct Row {
    pub id: &'static str,
    pub name: &'static str,
    pub language: &'static str,
    pub status: &'static str,
    pub version: &'static str,
    pub installed_bytes: usize,
    pub download_bytes: usize,
    pub license: &'static str,
}

pub(super) fn lookup(id: &str) -> R<&'static Voice> {
    VOICES
        .iter()
        .find(|voice| voice.id == id)
        .ok_or_else(|| format!("unknown voice {id:?}; run voices list").into())
}

pub(super) fn data_root(override_path: Option<&str>) -> Option<PathBuf> {
    if let Some(path) = override_path {
        return (!path.is_empty()).then(|| PathBuf::from(path));
    }
    if let Some(path) = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Some(path.join("tramavelo/voices"));
    }
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(".local/share/tramavelo/voices"))
}

fn read_exact_size(path: &Path, size: usize) -> R<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() != size as u64 {
        return Err("voice pack has an invalid file type or size".into());
    }
    let mut bytes = Vec::with_capacity(size);
    fs::File::open(path)?
        .take(size as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() != size {
        return Err("voice pack changed while reading".into());
    }
    Ok(bytes)
}

impl Asset {
    fn encoded(&self) -> usize {
        self.size.div_ceil(3) * 4
    }
    fn validate(&self, data: &[u8]) -> R<()> {
        if data.len() != self.size || format!("{:x}", Sha256::digest(data)) != self.sha256 {
            return Err(format!(
                "voice data failed length or checksum verification: {}",
                self.file
            )
            .into());
        }
        Ok(())
    }
    fn download(&self, agent: &ureq::Agent) -> R<Vec<u8>> {
        let url = format!("{ORIGIN}{}?format=TEXT", self.file);
        let mut response = agent.get(&url).call()?;
        let mut encoded = Vec::with_capacity(self.encoded());
        response
            .body_mut()
            .as_reader()
            .take(self.encoded() as u64 + 1)
            .read_to_end(&mut encoded)?;
        if encoded.len() != self.encoded() {
            return Err("voice download has an unexpected encoded size".into());
        }
        let data = STANDARD.decode(encoded)?;
        self.validate(&data)?;
        Ok(data)
    }
}

impl Voice {
    fn included(&self) -> bool {
        self.assets[0].embedded.is_some()
    }
    fn size(&self) -> usize {
        self.assets.iter().map(|asset| asset.size).sum()
    }
    fn path(&self, root: &Path) -> PathBuf {
        root.join(format!("{}-{VERSION}.pack", self.id))
    }
    fn verified_pack(&self, root: &Path) -> R<Vec<u8>> {
        let bytes = read_exact_size(&self.path(root), self.size())?;
        let boundary = self.assets[0].size;
        self.assets[0].validate(&bytes[..boundary])?;
        self.assets[1].validate(&bytes[boundary..])?;
        Ok(bytes)
    }
    pub fn row(&self, root: Option<&Path>) -> Row {
        let status = if self.included() {
            "included"
        } else if let Some(root) = root {
            match fs::symlink_metadata(self.path(root)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => "optional",
                Ok(_) if self.verified_pack(root).is_ok() => "installed",
                _ => "invalid_pack",
            }
        } else {
            "optional"
        };
        Row {
            id: self.id,
            name: self.name,
            language: self.language,
            status,
            version: VERSION,
            installed_bytes: self.size(),
            download_bytes: if self.included() {
                0
            } else {
                self.assets.iter().map(Asset::encoded).sum()
            },
            license: LICENSE,
        }
    }
    pub fn materialize(&self, root: Option<&Path>, scratch: &Path) -> R<[PathBuf; 2]> {
        let paths = self.assets.each_ref().map(|asset| scratch.join(asset.file));
        if self.included() {
            for (asset, path) in self.assets.iter().zip(&paths) {
                fs::write(path, asset.embedded.ok_or("incomplete bundled voice")?)?;
            }
        } else {
            let root = root.ok_or("no voice data directory; provide --data-dir")?;
            let pack = self.verified_pack(root).map_err(|error| {
                format!(
                    "optional voice {} is unavailable ({error}); run voices pack install {}",
                    self.id, self.id
                )
            })?;
            let (ta, sg) = pack.split_at(self.assets[0].size);
            fs::write(&paths[0], ta)?;
            fs::write(&paths[1], sg)?;
        }
        Ok(paths)
    }
    pub fn install(&self, root: &Path) -> R<()> {
        if self.included() {
            return Err("this voice is included; no pack download is needed".into());
        }
        let path = self.path(root);
        if sequence::exists(&path)? {
            self.verified_pack(root).map_err(|err| {
                format!("existing pack is invalid ({err}); remove it before installing")
            })?;
            return Ok(());
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        let mut bytes = self.assets[0].download(&agent)?;
        bytes.extend(self.assets[1].download(&agent)?);
        fs::create_dir_all(root)?;
        atomic(&path, false, |stage| Ok(fs::write(stage, bytes)?))
    }
    pub fn remove(&self, root: &Path) -> R<()> {
        if self.included() {
            return Err("cannot remove an included voice".into());
        }
        Ok(fs::remove_file(self.path(root))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_starter_models_match_the_pinned_data() {
        assert_eq!(VOICES.iter().filter(|v| v.included()).count(), 3);
        for asset in VOICES
            .iter()
            .flat_map(|v| &v.assets)
            .filter(|a| a.embedded.is_some())
        {
            asset.validate(asset.embedded.unwrap()).unwrap();
        }
    }
}
