use super::{expect, R};
use serde_json::{json, Value};

pub(super) const BIN_LIMIT: usize = 32 * 1024 * 1024;
#[derive(Default)]
pub(super) struct Buffer {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}
impl Buffer {
    fn append(
        &mut self,
        words: impl Iterator<Item = [u8; 4]>,
        count: usize,
        ty: &str,
        component: u32,
        target: Option<u32>,
    ) -> R<usize> {
        let offset = self.data.len();
        for word in words {
            expect(
                self.data.len() < BIN_LIMIT,
                "generated binary buffer exceeds 32 MiB",
            )?;
            self.data.extend_from_slice(&word);
        }
        let len = self.data.len() - offset;
        let index = self.views.len();
        let mut view = json!({"buffer":0,"byteLength":len,"byteOffset":offset});
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.views.push(view);
        let acc = self.accessors.len();
        self.accessors
            .push(json!({"bufferView":index,"componentType":component,"count":count,"type":ty}));
        Ok(acc)
    }
    /// Appends raw bytes (an embedded image) as a plain buffer view.
    pub fn blob(&mut self, bytes: &[u8]) -> R<usize> {
        let offset = self.data.len();
        expect(
            offset + bytes.len() <= BIN_LIMIT,
            "generated binary buffer exceeds 32 MiB",
        )?;
        self.data.extend_from_slice(bytes);
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let index = self.views.len();
        self.views
            .push(json!({"buffer":0,"byteLength":bytes.len(),"byteOffset":offset}));
        Ok(index)
    }
    pub fn vectors<const N: usize>(
        &mut self,
        rows: &[[f32; N]],
        target: Option<u32>,
        bounds: bool,
    ) -> R<usize> {
        let ty = match N {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            _ => unreachable!("internal accessor width"),
        };
        let a = self.append(
            rows.iter().flatten().map(|f| f.to_le_bytes()),
            rows.len(),
            ty,
            5126,
            target,
        )?;
        if bounds {
            let component = |fun: fn(f32, f32) -> f32| {
                (0..N)
                    .map(|i| rows.iter().map(|v| v[i]).reduce(fun).unwrap())
                    .collect::<Vec<_>>()
            };
            self.accessors[a]["min"] = json!(component(f32::min));
            self.accessors[a]["max"] = json!(component(f32::max));
        }
        Ok(a)
    }
    pub fn indices(&mut self, ix: &[u32]) -> R<usize> {
        self.append(
            ix.iter().map(|i| i.to_le_bytes()),
            ix.len(),
            "SCALAR",
            5125,
            Some(34963),
        )
    }
    pub fn finish(self, mut doc: Value) -> R<Vec<u8>> {
        doc["buffers"] = json!([{"byteLength":self.data.len()}]);
        doc["bufferViews"] = json!(self.views);
        doc["accessors"] = json!(self.accessors);
        let mut description = serde_json::to_vec(&doc)?;
        while description.len() % 4 != 0 {
            description.push(b' ');
        }
        expect(
            description.len() <= 4 * 1024 * 1024,
            "generated GLB description exceeds 4 MiB",
        )?;
        let mut out = Vec::with_capacity(28 + description.len() + self.data.len());
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&((28 + description.len() + self.data.len()) as u32).to_le_bytes());
        for (name, bytes) in [(b"JSON", description), (b"BIN\0", self.data)] {
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(name);
            out.extend_from_slice(&bytes);
        }
        Ok(out)
    }
}
