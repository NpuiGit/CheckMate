//! Scopes computed on the GPU (compute shaders, `scopes.wgsl`): the image is already on the graphics card,
//! so counting its samples there costs the processor nothing and never slows playback down. The results
//! are written into four textures that egui draws like any image. `scopes.rs` keeps the CPU version as a
//! fallback for cards without compute shaders.

use eframe::egui_wgpu::{self, wgpu};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Waveform texture width (largest sample grid width) and levels.
pub const WF_W: u32 = 512;
const WF_LEVELS: u32 = 512;
const VEC_N: u32 = 256;
const HIST_N: u32 = 256;
const HIST_W: u32 = 512;
const HIST_H: u32 = 3 * 128;

/// egui ids of the scope textures.
#[derive(Clone, Copy)]
pub struct Textures {
    pub waveform: egui::TextureId,
    pub parade: egui::TextureId,
    pub vector: egui::TextureId,
    pub histogram: egui::TextureId,
}

static TEXTURES: OnceLock<Textures> = OnceLock::new();

/// The scope textures, None if the scopes are computed on the CPU.
pub fn textures() -> Option<Textures> {
    TEXTURES.get().copied()
}

/// Last values read back from the GPU: key of the analysed image, fractions of the samples above and below
/// the display range.
static OUT_OF_RANGE: Mutex<Option<(String, f32, f32)>> = Mutex::new(None);

/// Fractions of the samples out of the display range, with the key of their image (they arrive a frame or
/// two after the scopes).
pub fn out_of_range() -> Option<(String, f32, f32)> {
    OUT_OF_RANGE.lock().ok()?.clone()
}

/// Reading back the out-of-range counts (8 bytes), without ever waiting for the GPU.
enum Readback {
    Idle,
    /// copy recorded for this image key and sample count; mapped once submitted (next frame)
    Copied(String, u32),
    /// mapping asked: 0 pending, 1 done, 2 failed
    Mapping(String, u32, Arc<AtomicU8>),
}

/// Bind group layout of the viewer (`viewer.wgsl` group 0), for the given stages.
pub fn viewer_layout(device: &wgpu::Device, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayout {
    let tex_entry = |binding: u32, filterable: bool, dim: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: dim,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("viewer"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: vis,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            tex_entry(1, true, wgpu::TextureViewDimension::D2),
            tex_entry(2, true, wgpu::TextureViewDimension::D2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: vis,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            tex_entry(4, false, wgpu::TextureViewDimension::D2),
            tex_entry(5, false, wgpu::TextureViewDimension::D3),
            tex_entry(6, false, wgpu::TextureViewDimension::D3),
        ],
    })
}

/// What the scopes analyse: the viewer's bindings with the image as `tex_a` and its slot as `slot_a`.
pub struct Source<'a> {
    /// `Params` of viewer.wgsl (only `slot_a` matters)
    pub params: &'a [u8],
    pub image: &'a wgpu::TextureView,
    pub image_size: [u32; 2],
    pub dummy_tex: &'a wgpu::TextureView,
    pub sampler: &'a wgpu::Sampler,
    pub curves: &'a wgpu::TextureView,
    pub lut: &'a wgpu::TextureView,
    pub dummy_lut: &'a wgpu::TextureView,
    /// sample grid (columns ≤ WF_W, rows)
    pub grid: [u32; 2],
    /// display with Rec.2020 primaries: BT.2020 Y'CbCr in the vectorscope
    pub wide: bool,
}

struct Out {
    tex: wgpu::Texture,
    bind: wgpu::BindGroup,
}

pub struct ScopesGpu {
    view_layout: wgpu::BindGroupLayout,
    bufs_bind: wgpu::BindGroup,
    params: wgpu::Buffer,
    viewer_params: wgpu::Buffer,
    wf: wgpu::Buffer,
    vc: wgpu::Buffer,
    hist: wgpu::Buffer,
    accum: wgpu::ComputePipeline,
    hist_norm: wgpu::ComputePipeline,
    wave: wgpu::ComputePipeline,
    parade: wgpu::ComputePipeline,
    vector: wgpu::ComputePipeline,
    hist_draw: wgpu::ComputePipeline,
    /// waveform, parade, vectorscope, histogram
    out: [Out; 4],
    /// key of the last analysed image (see scopes.rs)
    key: String,
    /// out-of-range counts: staging buffer, state, key of the image last copied
    staging: wgpu::Buffer,
    readback: Readback,
    counted_key: String,
    samples: u32,
}

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl ScopesGpu {
    /// None if the GPU (or the driver) has no compute shaders, or too few storage bindings.
    pub fn new(device: &wgpu::Device, adapter: &wgpu::Adapter) -> Option<ScopesGpu> {
        if !adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS) {
            return None;
        }
        let l = device.limits();
        if l.max_storage_buffers_per_shader_stage < 4 || l.max_storage_textures_per_shader_stage < 1 {
            return None;
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scopes"),
            source: wgpu::ShaderSource::Wgsl(format!("{}\n{}", crate::gpu::SHADER, include_str!("scopes.wgsl")).into()),
        });
        let view_layout = viewer_layout(device, wgpu::ShaderStages::COMPUTE);
        let bufs_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scopes_bufs"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage_entry(1),
                storage_entry(2),
                storage_entry(3),
                storage_entry(4),
            ],
        });
        let out_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scopes_out"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scopes"),
            bind_group_layouts: &[Some(&view_layout), Some(&bufs_layout), Some(&out_layout)],
            immediate_size: 0,
        });
        let pipe = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| {
            device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
        };
        let storage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        let uniform = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
        let params = buffer("scopes_params", 32, uniform);
        let viewer_params = buffer("scopes_viewer_params", crate::gpu::PARAMS_SIZE as u64, uniform);
        let wf = buffer("scopes_wf", 3 * WF_LEVELS as u64 * WF_W as u64 * 4, storage);
        let vc = buffer("scopes_vc", (VEC_N * VEC_N) as u64 * 16, storage);
        // + 2 counters: samples above / below the display range
        let hist = buffer("scopes_hist", 3 * HIST_N as u64 * 4 + 8, storage | wgpu::BufferUsages::COPY_SRC);
        let staging = buffer("scopes_staging", 8, wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
        let hnorm = buffer("scopes_hnorm", 3 * HIST_N as u64 * 4, wgpu::BufferUsages::STORAGE);
        let bufs_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scopes_bufs"),
            layout: &bufs_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: vc.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: hist.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: hnorm.as_entire_binding() },
            ],
        });
        let out = [(WF_W, WF_LEVELS), (WF_W, WF_LEVELS), (VEC_N, VEC_N), (HIST_W, HIST_H)].map(|(w, h)| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("scope"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scope_out"),
                layout: &out_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
            });
            Out { tex, bind }
        });
        Some(ScopesGpu {
            accum: pipe("cs_accum"),
            hist_norm: pipe("cs_hist_norm"),
            wave: pipe("cs_wave"),
            parade: pipe("cs_parade"),
            vector: pipe("cs_vector"),
            hist_draw: pipe("cs_hist_draw"),
            view_layout,
            bufs_bind,
            params,
            viewer_params,
            wf,
            vc,
            hist,
            out,
            key: String::new(),
            staging,
            readback: Readback::Idle,
            counted_key: String::new(),
            samples: 0,
        })
    }

    /// Registers the four textures with egui (once, at start-up).
    pub fn register(&self, device: &wgpu::Device, renderer: &mut egui_wgpu::Renderer) {
        let mut id = |i: usize| {
            renderer.register_native_texture(
                device,
                &self.out[i].tex.create_view(&Default::default()),
                wgpu::FilterMode::Linear,
            )
        };
        let t = Textures { waveform: id(0), parade: id(1), vector: id(2), histogram: id(3) };
        let _ = TEXTURES.set(t);
    }

    /// Records the analysis of `src` into the four textures, unless `key` is the image already analysed.
    pub fn run(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        src: &Source,
        key: &str,
    ) {
        self.poll_readback(device);
        if self.key != key {
            self.key = key.to_string();
            self.analyse(device, queue, enc, src);
        }
        // out-of-range counts of the image shown: copied when the staging buffer is free
        if matches!(self.readback, Readback::Idle) && self.counted_key != self.key {
            enc.copy_buffer_to_buffer(&self.hist, 3 * HIST_N as u64 * 4, &self.staging, 0, 8);
            self.counted_key = self.key.clone();
            self.readback = Readback::Copied(self.key.clone(), self.samples);
        }
    }

    /// Advances the read back of the counts: asks for the mapping once the copy was submitted, reads it
    /// once mapped. Never blocks.
    fn poll_readback(&mut self, device: &wgpu::Device) {
        match std::mem::replace(&mut self.readback, Readback::Idle) {
            Readback::Idle => {}
            Readback::Copied(key, n) => {
                let state = Arc::new(AtomicU8::new(0));
                let s2 = state.clone();
                self.staging.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    s2.store(if r.is_ok() { 1 } else { 2 }, Ordering::Release);
                });
                self.readback = Readback::Mapping(key, n, state);
            }
            Readback::Mapping(key, n, state) => {
                let _ = device.poll(wgpu::PollType::Poll);
                match state.load(Ordering::Acquire) {
                    0 => self.readback = Readback::Mapping(key, n, state),
                    1 => {
                        let v: [u32; 2] = match self.staging.slice(..).get_mapped_range() {
                            Ok(m) => bytemuck::pod_read_unaligned(&m[..8]),
                            Err(_) => [0, 0],
                        };
                        self.staging.unmap();
                        let n = n.max(1) as f32;
                        if let Ok(mut o) = OUT_OF_RANGE.lock() {
                            *o = Some((key, v[0] as f32 / n, v[1] as f32 / n));
                        }
                    }
                    // failed: counted again with the next image
                    _ => self.counted_key.clear(),
                }
            }
        }
    }

    fn analyse(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, src: &Source) {
        let grid = [src.grid[0].clamp(1, WF_W), src.grid[1].max(1)];
        self.samples = grid[0] * grid[1];
        let mut p = Vec::with_capacity(32);
        for v in [src.image_size[0] as f32, src.image_size[1] as f32] {
            p.extend_from_slice(&v.to_le_bytes());
        }
        for v in [grid[0], grid[1], src.wide as u32, 0, 0, 0] {
            p.extend_from_slice(&v.to_le_bytes());
        }
        queue.write_buffer(&self.params, 0, &p);
        queue.write_buffer(&self.viewer_params, 0, src.params);
        let view_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scopes_view"),
            layout: &self.view_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.viewer_params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(src.image) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(src.dummy_tex) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(src.sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(src.curves) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(src.lut) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(src.dummy_lut) },
            ],
        });
        for b in [&self.wf, &self.vc, &self.hist] {
            enc.clear_buffer(b, 0, None);
        }
        let mut cp =
            enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("scopes"), timestamp_writes: None });
        cp.set_bind_group(0, &view_bind, &[]);
        cp.set_bind_group(1, &self.bufs_bind, &[]);
        // any output for the passes that write none
        cp.set_bind_group(2, &self.out[0].bind, &[]);
        cp.set_pipeline(&self.accum);
        cp.dispatch_workgroups(grid[0].div_ceil(16), grid[1].div_ceil(16), 1);
        cp.set_pipeline(&self.hist_norm);
        cp.dispatch_workgroups(3, 1, 1);
        for (i, pipe, (w, h)) in [
            (0, &self.wave, (WF_W, WF_LEVELS)),
            (1, &self.parade, (WF_W, WF_LEVELS)),
            (2, &self.vector, (VEC_N, VEC_N)),
            (3, &self.hist_draw, (HIST_W, HIST_H)),
        ] {
            cp.set_bind_group(2, &self.out[i].bind, &[]);
            cp.set_pipeline(pipe);
            cp.dispatch_workgroups(w.div_ceil(16), h.div_ceil(16), 1);
        }
    }

    /// Forgets the last analysed image (the next `run` recomputes).
    #[cfg(test)]
    fn reset(&mut self) {
        self.key.clear();
    }
}

/// Paint callback of the scopes window: runs the analysis before the frame is drawn (nothing to paint
/// itself: the panels draw the textures).
pub struct ScopesCallback {
    pub which: usize,
    pub slot: crate::gpu::SlotDraw,
    pub grid: [u32; 2],
    pub wide: bool,
    pub key: String,
}

impl egui_wgpu::CallbackTrait for ScopesCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _sd: &egui_wgpu::ScreenDescriptor,
        enc: &mut wgpu::CommandEncoder,
        res: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(r) = res.get_mut::<crate::gpu::GpuResources>() {
            r.run_scopes(device, queue, enc, self.which, &self.slot, (self.grid, self.wide), &self.key);
        }
        vec![]
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        _rp: &mut wgpu::RenderPass<'static>,
        _res: &egui_wgpu::CallbackResources,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
        fn noop(_: *const ()) {}
        fn clone(p: *const ()) -> RawWaker {
            RawWaker::new(p, &VT)
        }
        static VT: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VT)) };
        let mut cx = Context::from_waker(&waker);
        let mut f = std::pin::pin!(f);
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
            std::thread::yield_now();
        }
    }

    fn gpu() -> Option<(wgpu::Device, wgpu::Queue, wgpu::Adapter)> {
        let inst = wgpu::Instance::new({
            let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
            d.backends = wgpu::Backends::VULKAN;
            d
        });
        let ad = block_on(inst.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let (d, q) = block_on(ad.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        Some((d, q, ad))
    }

    fn tex(d: &wgpu::Device, w: u32, h: u32, d3: bool, fmt: wgpu::TextureFormat) -> wgpu::Texture {
        d.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: if d3 { w } else { 1 } },
            mip_level_count: 1,
            sample_count: 1,
            dimension: if d3 { wgpu::TextureDimension::D3 } else { wgpu::TextureDimension::D2 },
            format: fmt,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    fn read(d: &wgpu::Device, q: &wgpu::Queue, t: &wgpu::Texture) -> Vec<u8> {
        let (w, h) = (t.width(), t.height());
        let bpr = (w * 4).div_ceil(256) * 256;
        let buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = d.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            t.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        q.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buf.slice(..).get_mapped_range().unwrap().to_vec();
        (0..h as usize).flat_map(|y| data[y * bpr as usize..y * bpr as usize + (w * 4) as usize].to_vec()).collect()
    }

    /// Same images as the CPU version (scopes.rs), within rounding, on a random half-float image
    /// without colour conversion.
    #[test]
    fn gpu_matches_cpu() {
        let Some((d, q, ad)) = gpu() else {
            eprintln!("pas de carte graphique : test ignoré");
            return;
        };
        let Some(mut s) = ScopesGpu::new(&d, &ad) else {
            eprintln!("pas de compute shader : test ignoré");
            return;
        };
        let (w, h) = (1100u32, 900u32);
        let mut seed = 11u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        // smooth gradients plus grain, some values out of range
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let base = [x as f32 / w as f32, y as f32 / h as f32, ((x + y) as f32 / 700.0).sin() * 0.6 + 0.4];
                for v in base {
                    px.push(half::f16::from_f32(v * 1.1 - 0.05 + (rnd() - 0.5) * 0.08));
                }
                px.push(half::f16::ONE);
            }
        }
        let bits: Vec<u16> = px.iter().map(|v| v.to_bits()).collect();
        let image = tex(&d, w, h, false, wgpu::TextureFormat::Rgba16Float);
        q.write_texture(
            image.as_image_copy(),
            bytemuck::cast_slice(&bits),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 8), rows_per_image: Some(h) },
            image.size(),
        );
        let small = tex(&d, 2, 2, false, wgpu::TextureFormat::R32Float);
        let dummy = tex(&d, 1, 1, false, wgpu::TextureFormat::Rgba8Unorm);
        let lut = tex(&d, 2, 2, true, wgpu::TextureFormat::Rgba16Float);
        let sampler = d.create_sampler(&Default::default());
        let v2 = |t: &wgpu::Texture| t.create_view(&Default::default());
        let lut_view = lut.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D3),
            ..Default::default()
        });
        // slot A: image present, direct colour (mode 0), no correction
        let mut params = vec![0u8; crate::gpu::PARAMS_SIZE];
        params[12..16].copy_from_slice(&1u32.to_le_bytes());
        let grid = [w.min(WF_W), h.min(720)];
        let (iv, sv, dv) = (v2(&image), v2(&small), v2(&dummy));
        let src = Source {
            params: &params,
            image: &iv,
            image_size: [w, h],
            dummy_tex: &dv,
            sampler: &sampler,
            curves: &sv,
            lut: &lut_view,
            dummy_lut: &lut_view,
            grid,
            wide: false,
        };
        let mut enc = d.create_command_encoder(&Default::default());
        s.reset();
        s.run(&d, &q, &mut enc, &src, "a");
        q.submit([enc.finish()]);
        // CPU reference
        let frame = crate::readers::Frame {
            w,
            h,
            pixels: crate::readers::Pixels::F16(bits.clone()),
            alpha_varies: false,
            baked: false,
        };
        let samples = crate::scopes::cpu_samples(&frame, grid, false, |p| p);
        let check = |name: &str, gpu: &[u8], cpu: egui::ColorImage, tex_w: usize, tol: i32| {
            let [cw, ch] = cpu.resolution();
            let mut worst = 0;
            let mut over = 0usize;
            for y in 0..ch {
                for x in 0..cw {
                    let c = cpu.pixels()[y * cw + x].to_array();
                    let g = &gpu[(y * tex_w + x) * 4..(y * tex_w + x) * 4 + 4];
                    let dmax = (0..4).map(|k| (c[k] as i32 - g[k] as i32).abs()).max().unwrap();
                    worst = worst.max(dmax);
                    if dmax > tol {
                        over += 1;
                    }
                }
            }
            eprintln!("{name}: écart max {worst}, {over} pixels au-delà de {tol}");
            assert!(over * 1000 <= cw * ch, "{name}: {over} pixels différents");
        };
        let wf = read(&d, &q, &s.out[0].tex);
        check("waveform", &wf, crate::scopes::waveform_image(&samples, false), WF_W as usize, 3);
        let pa = read(&d, &q, &s.out[1].tex);
        check("parade", &pa, crate::scopes::waveform_image(&samples, true), WF_W as usize, 3);
        let ve = read(&d, &q, &s.out[2].tex);
        check("vectorscope", &ve, crate::scopes::vector_image(&samples), VEC_N as usize, 3);
        // out-of-range counts, read back without blocking: a few frames
        let mut got = None;
        for _ in 0..10 {
            let mut enc = d.create_command_encoder(&Default::default());
            s.run(&d, &q, &mut enc, &src, "a");
            q.submit([enc.finish()]);
            d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            got = out_of_range().filter(|o| o.0 == "a");
            if got.is_some() {
                break;
            }
        }
        let (_, over, under) = got.expect("comptes hors plage relus");
        eprintln!("hors plage : GPU {over} / {under}, CPU {} / {}", samples.over, samples.under);
        assert!(samples.over > 0.01 && samples.under > 0.01);
        assert!((over - samples.over).abs() < 1e-3 && (under - samples.under).abs() < 1e-3);
        // Rec.2020 / Rec.2100 display: BT.2020 coefficients in the vectorscope
        let wide_src = Source { wide: true, ..src };
        let mut enc = d.create_command_encoder(&Default::default());
        s.run(&d, &q, &mut enc, &wide_src, "wide");
        q.submit([enc.finish()]);
        let wide = crate::scopes::cpu_samples(&frame, grid, true, |p| p);
        let ve = read(&d, &q, &s.out[2].tex);
        check("vectorscope BT.2020", &ve, crate::scopes::vector_image(&wide), VEC_N as usize, 3);
        // histogram: drawn differently (texture), check that each band has its curve
        let hi = read(&d, &q, &s.out[3].tex);
        for k in 0..3 {
            let band = &hi[(k * 128 * HIST_W as usize) * 4..((k + 1) * 128 * HIST_W as usize) * 4];
            let opaque = band.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).count();
            assert!(opaque > HIST_W as usize / 2, "bande {k}: {opaque}");
        }
    }
}
