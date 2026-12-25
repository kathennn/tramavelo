use super::R;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, io::Read, path::Path};

pub(super) const MAX_INPUT: u64 = 512 * 1024;
const MAX_EXPANDED: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spec {
    schema: u32,
    pub id: String,
    title: String,
    description: String,
    #[serde(default)]
    fields: BTreeMap<String, Field>,
    #[serde(default)]
    pub assets: BTreeMap<String, String>,
    projects: BTreeMap<String, Project>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    kind: Kind,
    content: Value,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Motion,
    Scene,
    Timeline,
}
pub(super) struct Artifact {
    pub name: String,
    pub kind: Kind,
    pub data: Vec<u8>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
enum Field {
    Text {
        default: String,
        max_chars: usize,
    },
    Integer {
        default: i64,
        min: i64,
        max: i64,
    },
    Rgba {
        default: [u8; 4],
    },
    Choice {
        default: String,
        options: Vec<String>,
    },
    Boolean {
        default: bool,
    },
}
impl Field {
    fn default(&self) -> Value {
        match self {
            Self::Text { default, .. } | Self::Choice { default, .. } => json!(default),
            Self::Integer { default, .. } => json!(default),
            Self::Rgba { default } => json!(default),
            Self::Boolean { default } => json!(default),
        }
    }
    fn accepts(&self, v: &Value) -> bool {
        match self {
            Self::Text { max_chars, .. } => v.as_str().is_some_and(|s| text(s, *max_chars)),
            Self::Integer { min, max, .. } => {
                v.as_i64().is_some_and(|n| (*min..=*max).contains(&n))
            }
            Self::Rgba { .. } => v.as_array().is_some_and(|a| {
                a.len() == 4 && a.iter().all(|x| x.as_u64().is_some_and(|x| x <= 255))
            }),
            Self::Choice { options, .. } => {
                v.as_str().is_some_and(|s| options.iter().any(|x| x == s))
            }
            Self::Boolean { .. } => v.is_boolean(),
        }
    }
    fn valid(&self) -> bool {
        (match self {
            Self::Text { max_chars, .. } => (1..=240).contains(max_chars),
            Self::Integer { min, max, .. } => min <= max && *min >= -1_000_000 && *max <= 1_000_000,
            Self::Choice { options, .. } => {
                (1..=12).contains(&options.len())
                    && options.iter().all(|item| id(item))
                    && options
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        == options.len()
            }
            _ => true,
        }) && self.accepts(&self.default())
    }
    fn cases(&self) -> Option<Vec<&str>> {
        match self {
            Self::Choice { options, .. } => Some(options.iter().map(String::as_str).collect()),
            Self::Boolean { .. } => Some(vec!["false", "true"]),
            _ => None,
        }
    }
}
fn text(s: &str, max: usize) -> bool {
    s.chars().count() <= max && !s.trim().is_empty() && !s.chars().any(char::is_control)
}
pub(super) fn id(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 48
        && v.as_bytes()[0].is_ascii_lowercase()
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}
fn path(v: &str) -> bool {
    v.starts_with("assets/")
        && v.len() <= 160
        && v.split('/').count() <= 5
        && v.split('/').all(|p| {
            !p.is_empty()
                && !p.starts_with('.')
                && !p.ends_with('.')
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        })
        && Path::new(v)
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| matches!(x, "png" | "jpg" | "jpeg" | "ttf" | "otf" | "json"))
}
pub(super) fn ensure(ok: bool, error: impl Into<String>) -> R<()> {
    if ok {
        Ok(())
    } else {
        Err(error.into().into())
    }
}
pub(super) fn read_limited(path: &Path, max: u64) -> R<Vec<u8>> {
    let meta = path.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= max,
        format!(
            "{} must be a regular file within the {max}-byte budget",
            path.display()
        ),
    )?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    ensure(
        bytes.len() as u64 <= max,
        format!("{} exceeded its size budget while reading", path.display()),
    )?;
    Ok(bytes)
}
impl Spec {
    pub fn parse(bytes: &[u8]) -> R<Self> {
        ensure(bytes.len() as u64 <= MAX_INPUT, "template exceeds 512 KiB")?;
        let spec: Self = serde_json::from_slice(bytes)?;
        ensure(
            spec.schema == 1
                && id(&spec.id)
                && text(&spec.title, 80)
                && text(&spec.description, 240),
            "expected schema 1, a valid template ID, title and description",
        )?;
        ensure(
            spec.fields.len() <= 40
                && spec.assets.len() <= 32
                && (1..=4).contains(&spec.projects.len()),
            "template supports up to 40 fields, 32 assets and 1..=4 project files",
        )?;
        for (k, v) in &spec.fields {
            ensure(
                id(k) && v.valid(),
                format!("invalid declaration or default for template field {k:?}"),
            )?;
        }
        for (k, v) in &spec.assets {
            ensure(id(k)&&path(v),format!("asset {k:?} needs a supported project-local assets/ path without '.', '..', URLs or absolute paths"))?;
        }
        for (name, p) in &spec.projects {
            ensure(
                name.strip_suffix(".json").is_some_and(id),
                format!("invalid project filename {name:?}; use a simple JSON basename"),
            )?;
            spec.syntax(&p.content, 0)
                .map_err(|e| format!("project {name}: {e}"))?;
        }
        Ok(spec)
    }
    fn syntax(&self, node: &Value, depth: usize) -> R<()> {
        ensure(depth <= 48, "template project exceeds 48 levels")?;
        match node {
            Value::Array(a) => {
                for v in a {
                    self.syntax(v, depth + 1)?;
                }
            }
            Value::Object(o) => {
                if !o.keys().any(|k| k.starts_with('$')) {
                    for v in o.values() {
                        self.syntax(v, depth + 1)?;
                    }
                } else if let Some(v) = o.get("$field") {
                    ensure(
                        o.len() == 1 && v.as_str().is_some_and(|k| self.fields.contains_key(k)),
                        "unknown $field or invalid field marker",
                    )?;
                } else if let Some(v) = o.get("$asset") {
                    ensure(
                        o.len() == 1 && v.as_str().is_some_and(|k| self.assets.contains_key(k)),
                        "unknown $asset or invalid asset marker",
                    )?;
                } else if let Some(v) = o.get("$text") {
                    let a = v
                        .as_array()
                        .filter(|a| (1..=16).contains(&a.len()) && o.len() == 1)
                        .ok_or("$text needs 1..=16 parts")?;
                    for v in a {
                        self.syntax(v, depth + 1)?;
                    }
                } else if let Some(v) = o.get("$select") {
                    let choices = v
                        .as_str()
                        .and_then(|id| self.fields.get(id))
                        .and_then(Field::cases)
                        .ok_or("$select needs a choice or boolean field")?;
                    let cases = o
                        .get("cases")
                        .and_then(Value::as_object)
                        .filter(|c| {
                            o.len() == 2
                                && c.len() == choices.len()
                                && choices.iter().all(|&k| c.contains_key(k))
                        })
                        .ok_or("$select requires exactly one case for every field option")?;
                    for v in cases.values() {
                        self.syntax(v, depth + 1)?;
                    }
                } else {
                    return Err("unsupported template marker (templates are data only)".into());
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn evaluate(&self, v: &Value, values: &BTreeMap<String, Value>) -> R<Value> {
        Ok(match v {
            Value::Array(a) => Value::Array(
                a.iter()
                    .map(|v| self.evaluate(v, values))
                    .collect::<R<Vec<_>>>()?,
            ),
            Value::Object(o) if o.contains_key("$field") => {
                values[o["$field"].as_str().unwrap()].clone()
            }
            Value::Object(o) if o.contains_key("$asset") => {
                json!(self.assets[o["$asset"].as_str().unwrap()])
            }
            Value::Object(o) if o.contains_key("$select") => {
                let choice = &values[o["$select"].as_str().unwrap()];
                let k = choice.as_str().unwrap_or_else(|| {
                    if choice == &Value::Bool(true) {
                        "true"
                    } else {
                        "false"
                    }
                });
                self.evaluate(&o["cases"][k], values)?
            }
            Value::Object(o) if o.contains_key("$text") => {
                let mut text = String::new();
                for item in o["$text"].as_array().unwrap() {
                    match self.evaluate(item, values)? {
                        Value::String(s) => text.push_str(&s),
                        Value::Number(n) if n.is_i64() => text.push_str(&n.to_string()),
                        _ => return Err("$text parts must resolve to text or integers".into()),
                    }
                    ensure(text.len() <= 1024, "expanded $text exceeds 1,024 bytes")?;
                }
                json!(text)
            }
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, v)| Ok((k.clone(), self.evaluate(v, values)?)))
                    .collect::<R<_>>()?,
            ),
            other => other.clone(),
        })
    }
    pub fn render(&self, overrides: &BTreeMap<String, Value>) -> R<Vec<Artifact>> {
        let mut values: BTreeMap<_, _> = self
            .fields
            .iter()
            .map(|(k, f)| (k.clone(), f.default()))
            .collect();
        for (k, v) in overrides {
            let f = self
                .fields
                .get(k)
                .ok_or_else(|| format!("unknown template field {k:?}"))?;
            ensure(f.accepts(v),format!("invalid value for template field {k:?}; check its type and bounds in the catalog"))?;
            values.insert(k.clone(), v.clone());
        }
        self.projects
            .iter()
            .map(|(name, project)| {
                let mut data =
                    serde_json::to_vec_pretty(&self.evaluate(&project.content, &values)?)?;
                ensure(
                    data.len() < MAX_EXPANDED,
                    "expanded template project exceeds 1 MiB",
                )?;
                data.push(b'\n');
                Ok(Artifact {
                    name: name.clone(),
                    kind: project.kind,
                    data,
                })
            })
            .collect()
    }
    pub fn describe(&self, origin: &str) -> Value {
        json!({"id":self.id,"title":self.title,"description":self.description,"origin":origin,"fields":self.fields,"projects":self.projects.iter().map(|(name,p)|json!({"file":name,"kind":p.kind})).collect::<Vec<_>>()})
    }
}
