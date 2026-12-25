//! Experimental Vulkan primary-visibility path. Material shading is shared with CPU.
use super::R;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GpuAdapter {
    pub name: String,
    pub device_type: String,
    pub vendor: u32,
    pub device: u32,
    pub driver: String,
    pub driver_info: String,
    pub software: bool,
}

pub struct GpuRenderer {
    info: GpuAdapter,
    #[cfg(feature = "gpu")]
    native: native::Kernel,
}

impl GpuRenderer {
    /// Select a native Vulkan adapter; software rendering requires an explicit opt-in.
    pub fn new(software: bool) -> R<Self> {
        #[cfg(feature = "gpu")]
        return native::open(software);
        #[cfg(not(feature = "gpu"))]
        {
            let _ = software;
            Err("GPU support was not built into this executable; build with `cargo build --release --locked --features gpu`, or use --device cpu".into())
        }
    }

    pub fn adapter(&self) -> &GpuAdapter {
        &self.info
    }
}

#[cfg(feature = "gpu")]
pub(super) use native::{hits_from_ids, GpuFrame, TileKind};

#[cfg(feature = "gpu")]
mod native {
    use super::super::{
        coverage_offsets, edge, tile_box, Alpha, Asset, Binner, Hit, Tri, View, TILE,
    };
    use super::{GpuAdapter, GpuRenderer, R};
    use bytemuck::{Pod, Zeroable};
    use std::{
        mem,
        sync::{mpsc, Mutex, MutexGuard},
    };
    use wgpu::{
        util::{BufferInitDescriptor, DeviceExt},
        *,
    };

    pub(in crate::render) const TILES_PER_BATCH: usize = 16;
    const WORKGROUP: u32 = 64; // keep in sync with visibility.wgsl
                               // Bound shader work before submitting a batch. Count a triangle check
                               // for every sample, including early exits on triangle bounding boxes.
    const MAX_BATCH_CHECKS: usize = 48_000_000;

    #[repr(C)]
    #[derive(Clone, Copy, Pod, Zeroable)]
    struct GpuTriangle {
        a: [f32; 4],
        b: [f32; 4],
        c: [f32; 4],
        bounds: [u32; 4],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Pod, Zeroable)]
    struct Params {
        viewport: [u32; 4],
        tile_info: [u32; 4],
        jitter: [[f32; 4]; 25],
    }

    pub(super) struct Kernel {
        device: Device,
        queue: Queue,
        pipeline: ComputePipeline,
        scope_lock: Mutex<()>,
    }

    fn scoped<T>(dev: &Device, f: impl FnOnce() -> R<T>) -> R<T> {
        dev.push_error_scope(ErrorFilter::OutOfMemory);
        dev.push_error_scope(ErrorFilter::Internal);
        dev.push_error_scope(ErrorFilter::Validation);
        let result = f();
        let mut fail = None;
        for _ in 0..3 {
            if let Some(err) = pollster::block_on(dev.pop_error_scope()) {
                fail = Some(err);
            }
        }
        if let Some(err) = fail {
            return Err(
                format!("experimental Vulkan render failed: {err}; try --device cpu").into(),
            );
        }
        result
    }

    pub(super) fn open(software: bool) -> R<GpuRenderer> {
        let instance = Instance::new(&InstanceDescriptor {
            backends: Backends::VULKAN,
            ..Default::default()
        });
        let adapter = instance.enumerate_adapters(Backends::VULKAN).into_iter()
            .filter(|a| {
                let t = a.get_info().device_type;
                if software { t == DeviceType::Cpu } else {
                    matches!(t, DeviceType::DiscreteGpu | DeviceType::IntegratedGpu | DeviceType::VirtualGpu)
                }
            })
            .max_by_key(|a| match a.get_info().device_type {
                DeviceType::DiscreteGpu => 3,
                DeviceType::IntegratedGpu => 2,
                DeviceType::VirtualGpu => 1,
                _ => 0,
            }).ok_or(if software {
                "no Vulkan CPU software adapter found; --gpu-software requires a software Vulkan driver such as Mesa lavapipe"
            } else {
                "no Vulkan GPU adapter found; check your GPU driver or run --device cpu. Software Vulkan is available only with --gpu-software for testing"
            })?;
        let identity = adapter.get_info();
        let al = adapter.limits();
        // Request only the core compute limits we need and never assume device capacity.
        let mut limits = Limits::downlevel_defaults().using_resolution(al.clone());
        limits.max_storage_buffer_binding_size = al.max_storage_buffer_binding_size.min(128 << 20);
        limits.max_buffer_size = al.max_buffer_size.min(256 << 20);
        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("Tramavelo experimental Vulkan"),
            required_features: Features::empty(),
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|e| format!("cannot initialize Vulkan adapter: {e}; try --device cpu"))?;
        let pipeline = scoped(&device, || {
            let module = device.create_shader_module(ShaderModuleDescriptor {
                label: Some("Tramavelo primary visibility"),
                source: ShaderSource::Wgsl(include_str!("gpu/visibility.wgsl").into()),
            });
            Ok(device.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("Tramavelo primary visibility"),
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            }))
        })?;
        Ok(GpuRenderer {
            info: GpuAdapter {
                name: identity.name,
                device_type: format!("{:?}", identity.device_type),
                vendor: identity.vendor,
                device: identity.device,
                driver: identity.driver,
                driver_info: identity.driver_info,
                software,
            },
            native: Kernel {
                device,
                queue,
                pipeline,
                scope_lock: Mutex::new(()),
            },
        })
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::render) enum TileKind {
        Empty,
        OpaqueGpu,
        MaskCpu,
    }

    struct Buffers {
        tri: Buffer,
        span: Buffer,
        index: Buffer,
    }
    pub(in crate::render) struct GpuFrame<'a, const N: usize> {
        kernel: &'a Kernel,
        _guard: MutexGuard<'a, ()>,
        buffers: Option<Buffers>,
        pub(in crate::render) kinds: Vec<TileKind>,
        checks: Vec<usize>,
        width: usize,
        height: usize,
    }

    impl<'a, const N: usize> GpuFrame<'a, N> {
        pub(in crate::render) fn new(
            gpu: &'a GpuRenderer,
            view: &View,
            tris: &[Tri],
            bins: &Binner,
            asset: &Asset,
        ) -> R<Self> {
            let kernel = &gpu.native;
            let guard = kernel
                .scope_lock
                .lock()
                .map_err(|_| "Vulkan renderer is not available after an earlier failure")?;
            let limit = kernel.device.limits().max_storage_buffer_binding_size as usize;
            let mut indices = Vec::<u32>::new();
            let mut spans = Vec::<[u32; 2]>::with_capacity(bins.list.len());
            let mut kinds = Vec::with_capacity(bins.list.len());
            let mut checks = Vec::with_capacity(bins.list.len());
            for ids in &bins.list {
                let start = indices.len() as u32;
                let tile = if ids
                    .iter()
                    .any(|&i| matches!(asset.materials[tris[i].mat].alpha, Alpha::Mask(_)))
                {
                    // Preserve alpha texture sampling and depth order for the entire tile.
                    TileKind::MaskCpu
                } else {
                    for &i in ids {
                        if matches!(asset.materials[tris[i].mat].alpha, Alpha::Blend) {
                            continue;
                        }
                        if indices.len() >= limit / mem::size_of::<u32>() {
                            return Err(
                                "GPU tile index buffer exceeds adapter capacity; use --device cpu"
                                    .into(),
                            );
                        }
                        indices.push(i as u32);
                    }
                    let n = indices.len() - start as usize;
                    if n > MAX_BATCH_CHECKS / (TILE * TILE * N) {
                        return Err(
                            "a tile exceeds the experimental GPU triangle budget; use --device cpu"
                                .into(),
                        );
                    }
                    if n == 0 {
                        TileKind::Empty
                    } else {
                        TileKind::OpaqueGpu
                    }
                };
                kinds.push(tile);
                checks.push((indices.len() - start as usize) * TILE * TILE * N);
                spans.push([start, indices.len() as u32]);
            }
            let buffers = if indices.is_empty() {
                None
            } else {
                if tris.len() > (limit / mem::size_of::<GpuTriangle>()).min(u32::MAX as usize - 1)
                    || mem::size_of_val(spans.as_slice()) > limit
                {
                    return Err(
                        "GPU triangle or tile buffer exceeds adapter capacity; use --device cpu"
                            .into(),
                    );
                }
                let packed: Vec<GpuTriangle> = tris
                    .iter()
                    .map(|t| GpuTriangle {
                        a: t.pos[0].extend(t.area).to_array(),
                        b: t.pos[1].extend(0.).to_array(),
                        c: t.pos[2].extend(0.).to_array(),
                        bounds: t.bbox.map(|x| x as u32),
                    })
                    .collect();
                Some(scoped(&kernel.device, || {
                    let storage = |label, data| {
                        kernel.device.create_buffer_init(&BufferInitDescriptor {
                            label: Some(label),
                            contents: data,
                            usage: BufferUsages::STORAGE,
                        })
                    };
                    Ok(Buffers {
                        tri: storage("triangles", bytemuck::cast_slice(&packed)),
                        span: storage("tile spans", bytemuck::cast_slice(&spans)),
                        index: storage("triangle indices", bytemuck::cast_slice(&indices)),
                    })
                })?)
            };
            Ok(Self {
                kernel,
                _guard: guard,
                buffers,
                kinds,
                checks,
                width: view.w,
                height: view.h,
            })
        }

        pub(in crate::render) fn batch_len(&self, start: usize) -> usize {
            let mut total = 0;
            self.checks[start..]
                .iter()
                .take(TILES_PER_BATCH)
                .take_while(|&&work| {
                    total += work;
                    total <= MAX_BATCH_CHECKS
                })
                .count()
        }

        pub(in crate::render) fn dispatch(&self, first: usize, n: usize) -> R<Vec<u32>> {
            let buffers = self
                .buffers
                .as_ref()
                .ok_or("no GPU triangles to dispatch")?;
            let Kernel {
                device,
                queue,
                pipeline,
                ..
            } = self.kernel;
            let stride = TILE * TILE * N;
            let bytes = (n * stride * mem::size_of::<u32>()) as u64;
            if n == 0
                || n > TILES_PER_BATCH
                || bytes > u64::from(device.limits().max_storage_buffer_binding_size)
            {
                return Err(
                    "experimental GPU readback exceeds adapter capacity; use --device cpu".into(),
                );
            }
            scoped(device, || {
                let mut params = Params::zeroed();
                params.viewport = [
                    self.width as u32,
                    self.height as u32,
                    self.width.div_ceil(TILE) as u32,
                    first as u32,
                ];
                params.tile_info = [N as u32, n as u32, TILE as u32, 0];
                for (p, j) in params.jitter.iter_mut().zip(coverage_offsets::<N>()) {
                    *p = [j.x, j.y, 0., 0.];
                }
                let uniform = device.create_buffer_init(&BufferInitDescriptor {
                    label: Some("visibility parameters"),
                    contents: bytemuck::bytes_of(&params),
                    usage: BufferUsages::UNIFORM,
                });
                let out = device.create_buffer(&BufferDescriptor {
                    label: Some("visibility winners"),
                    size: bytes,
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                });
                let copy = device.create_buffer(&BufferDescriptor {
                    label: Some("visibility readback"),
                    size: bytes,
                    usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let layout = pipeline.get_bind_group_layout(0);
                let group = device.create_bind_group(&BindGroupDescriptor {
                    label: Some("visibility bindings"),
                    layout: &layout,
                    entries: &[&buffers.tri, &buffers.span, &buffers.index, &out, &uniform]
                        .into_iter()
                        .enumerate()
                        .map(|(i, b)| BindGroupEntry {
                            binding: i as u32,
                            resource: b.as_entire_binding(),
                        })
                        .collect::<Vec<_>>(),
                });
                let mut encoder =
                    device.create_command_encoder(&CommandEncoderDescriptor::default());
                {
                    let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.dispatch_workgroups((stride as u32).div_ceil(WORKGROUP), n as u32, 1);
                }
                encoder.copy_buffer_to_buffer(&out, 0, &copy, 0, bytes);
                let submission = queue.submit([encoder.finish()]);
                let slice = copy.slice(..);
                let (tx, rx) = mpsc::sync_channel(1);
                slice.map_async(MapMode::Read, move |result| {
                    let _ = tx.send(result);
                });
                device.poll(PollType::WaitForSubmissionIndex(submission))?;
                rx.try_recv()
                    .map_err(|_| "no visibility buffer returned by the Vulkan driver")??;
                let view = slice.get_mapped_range();
                let result = bytemuck::cast_slice(&view).to_vec();
                drop(view);
                copy.unmap();
                Ok(result)
            })
        }
    }

    /// Recompute the winning triangle's interpolants on the CPU so the rest of
    /// the material and color pipeline uses exactly the same arithmetic as before.
    pub(in crate::render) fn hits_from_ids<const N: usize>(
        view: &View,
        tris: &[Tri],
        tile: usize,
        ids: &[u32],
    ) -> Result<Vec<Hit>, String> {
        let (x0, y0, w, h) = tile_box(tile, view.w, view.h);
        let mut hits = Vec::with_capacity(w * h * N);
        let jitter = coverage_offsets::<N>();
        for y in 0..h {
            for x in 0..w {
                for (s, j) in jitter.iter().enumerate() {
                    let encoded = ids[(y * TILE + x) * N + s];
                    if encoded == 0 {
                        hits.push(Hit::default());
                        continue;
                    }
                    let id = encoded - 1;
                    let t = tris
                        .get(id as usize)
                        .ok_or("invalid triangle ID returned by Vulkan")?;
                    let [a, b, c] = t.pos;
                    let fx = (x0 + x) as f32 + j.x;
                    let fy = (y0 + y) as f32 + j.y;
                    let u = edge(b, c, fx, fy) * t.area;
                    let v = edge(c, a, fx, fy) * t.area;
                    let q = 1. - u - v;
                    let inv = u * a.z + v * b.z + q * c.z;
                    hits.push(Hit { inv, u, v, id });
                }
            }
        }
        Ok(hits)
    }
}
