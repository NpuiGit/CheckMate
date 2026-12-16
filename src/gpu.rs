//! GPU viewer rendering (wgpu, via an egui callback).

use crate::color::{config, ColorTransform};
use crate::readers::{Frame, Pixels};
use eframe::egui_wgpu::{self, wgpu};
use half::f16;
use std::sync::Arc;

pub const SHADER: &str = include_str!("viewer.wgsl");
pub const PARAMS_SIZE: usize = CURVES_AT + 2 * crate::tone::TONE_LUT * 16;
/// offset of `crv` (curves of A then B) in Params
const CURVES_AT: usize = 2 * SLOT_SIZE + 128;
/// size of a `Slot` in the parameter buffer (see viewer.wgsl)
const SLOT_SIZE: usize = 192 + 6 * 16;

/// Settings of a slot (A or B) for one image.
#[derive(Clone)]
pub struct SlotDraw {
    pub frame: Option<Arc<Frame>>,
    pub missing: bool,
    pub color: Arc<ColorTransform>,
    /// rectangle covered by the image in display space (A's desqueezed pixels): origin, size
    pub rect: [f32; 4],
    /// color correction (None = none)
    pub grade: Option<crate::color::Grade>,
}

#[derive(Clone)]
pub struct DrawParams {
    pub mode: u32,
    pub ov_style: u32,
    pub matte_mask: u32,
    pub matte_from_b: bool,
    pub nearest: bool,
    pub taps: u32,
    /// channels shown (R G B A bits, 0 = all)
    pub view_chan: u32,
    pub base_size: [f32; 2],
    pub wipe_c: [f32; 2],
    pub wipe_n: [f32; 2],
    pub diff_gain: f32,
    pub opacity: f32,
    pub tint: [f32; 3],
    pub bg: [f32; 3],
    /// image origin in the viewport, in physical pixels
    pub img_origin: [f32; 2],
    /// physical pixels per image pixel
    pub scale: f32,
    /// 0 no zebras, 1 animated zebras, 2 solid fuchsia
    pub zebra: u32,
    /// seconds, to animate the zebras
    pub time: f32,
}

/// A display area (one half in side by side): index of the parameter buffer used.
pub struct ViewerCallback {
    pub index: usize,
    pub rect_px: [f32; 2],
    pub a: SlotDraw,
    pub b: SlotDraw,
    pub p: DrawParams,
}

struct SlotTex {
    frame_ptr: usize,
    keep: Option<Arc<Frame>>,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    w: u32,
    h: u32,
    f16: bool,
}

struct Lut {
    view: wgpu::TextureView,
    n: u32,
}

pub struct GpuResources {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    curves_view: wgpu::TextureView,
    dummy_tex: wgpu::TextureView,
    dummy_lut: wgpu::TextureView,
    luts: Vec<Option<Lut>>,
    slots: [Option<SlotTex>; 2],
    params: Vec<wgpu::Buffer>,
    bind_groups: Vec<Option<wgpu::BindGroup>>,
    bind_keys: Vec<(usize, usize, Option<usize>, Option<usize>)>,
    generation: usize,
    /// YUV / RGB -> RGBA conversion on the GPU (None: no compute shader)
    unpack: Option<crate::unpack::Unpacker>,
    /// scopes on the GPU (None: computed on the CPU)
    scopes: Option<crate::scopes_gpu::ScopesGpu>,
}

fn make_texture(
    device: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    d: u32,
    format: wgpu::TextureFormat,
    dim: wgpu::TextureDimension,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: d },
        mip_level_count: 1,
        sample_count: 1,
        dimension: dim,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn write_tex(queue: &wgpu::Queue, tex: &wgpu::Texture, data: &[u8], bpr: u32, w: u32, h: u32, d: u32) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: d },
    );
}

impl GpuResources {
    pub fn install(rs: &egui_wgpu::RenderState) {
        // a validation error must not close the application: write it to the log
        rs.device.on_uncaptured_error(Arc::new(|e: wgpu::Error| log::error!("erreur GPU : {e}")));
        let device = &rs.device;
        let queue = &rs.queue;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewer"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = crate::scopes_gpu::viewer_layout(device, wgpu::ShaderStages::FRAGMENT);
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("viewer"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viewer"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: rs.target_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("viewer"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        // 1D curves
        let cfg = config();
        let n = cfg.curve_n as u32;
        let rows = cfg.curves.len().max(1) as u32;
        let mut data: Vec<u8> = Vec::with_capacity((n * rows * 4) as usize);
        for c in &cfg.curves {
            for v in &c.data {
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
        if cfg.curves.is_empty() {
            data.resize((n * 4) as usize, 0);
        }
        let curves =
            make_texture(device, "curves", n, rows, 1, wgpu::TextureFormat::R32Float, wgpu::TextureDimension::D2);
        write_tex(queue, &curves, &data, n * 4, n, rows, 1);
        let dummy = make_texture(device, "dummy", 1, 1, 1, wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureDimension::D2);
        write_tex(queue, &dummy, &[0, 0, 0, 255], 4, 1, 1, 1);
        let dl =
            make_texture(device, "dummy_lut", 2, 2, 2, wgpu::TextureFormat::Rgba16Float, wgpu::TextureDimension::D3);
        write_tex(queue, &dl, &[0u8; 64], 16, 2, 2, 2);
        let params = (0..2)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("params"),
                    size: PARAMS_SIZE as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
            .collect();
        let res = GpuResources {
            pipeline,
            layout,
            sampler,
            curves_view: curves.create_view(&Default::default()),
            dummy_tex: dummy.create_view(&Default::default()),
            dummy_lut: dl.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D3),
                ..Default::default()
            }),
            luts: (0..cfg.lut_count()).map(|_| None).collect(),
            slots: [None, None],
            params,
            bind_groups: vec![None, None],
            bind_keys: vec![(0, 0, None, None); 2],
            generation: 1,
            unpack: crate::unpack::Unpacker::new(device, &rs.adapter),
            scopes: crate::scopes_gpu::ScopesGpu::new(device, &rs.adapter),
        };
        log::info!(
            "conversion des images sur la carte graphique : {}",
            if res.unpack.is_some() { "oui" } else { "non (processeur)" }
        );
        log::info!("scopes sur la carte graphique : {}", if res.scopes.is_some() { "oui" } else { "non (processeur)" });
        let mut renderer = rs.renderer.write();
        if let Some(s) = &res.scopes {
            s.register(device, &mut renderer);
        }
        renderer.callback_resources.insert(res);
    }

    pub(crate) fn ensure_lut(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, idx: usize) {
        if self.luts[idx].is_some() {
            return;
        }
        let l = config().lut(idx);
        let n = l.n as u32;
        let mut data: Vec<u16> = Vec::with_capacity(l.data.len() / 3 * 4);
        for px in l.data.as_chunks::<3>().0.iter() {
            data.extend_from_slice(&[px[0], px[1], px[2], f16::ONE.to_bits()]);
        }
        let tex = make_texture(device, "lut", n, n, n, wgpu::TextureFormat::Rgba16Float, wgpu::TextureDimension::D3);
        write_tex(queue, &tex, bytemuck::cast_slice(&data), n * 8, n, n, n);
        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D3),
            ..Default::default()
        });
        self.luts[idx] = Some(Lut { view, n });
        self.generation += 1;
    }

    pub(crate) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        slot: usize,
        frame: &Option<Arc<Frame>>,
    ) {
        let Some(f) = frame else { return };
        let ptr = Arc::as_ptr(f) as usize;
        let is16 = matches!(f.pixels, Pixels::F16(_) | Pixels::Rgb16(_));
        if let Some(s) = &self.slots[slot] {
            if s.frame_ptr == ptr && s.keep.is_some() {
                return;
            }
        }
        let recreate = match &self.slots[slot] {
            Some(s) => s.w != f.w || s.h != f.h || s.f16 != is16,
            None => true,
        };
        if recreate {
            let fmt = if is16 { wgpu::TextureFormat::Rgba16Float } else { wgpu::TextureFormat::Rgba8Unorm };
            // texture writable by the conversion compute shader when it exists
            let mut usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
            if self.unpack.is_some() {
                usage |= wgpu::TextureUsages::STORAGE_BINDING;
            }
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("image"),
                size: wgpu::Extent3d { width: f.w, height: f.h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage,
                view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            self.slots[slot] = Some(SlotTex { frame_ptr: 0, keep: None, tex, view, w: f.w, h: f.h, f16: is16 });
            self.generation += 1;
        }
        let s = self.slots[slot].as_mut().unwrap();
        // YUV and RGB: converted by the GPU if possible, otherwise by the CPU
        let on_gpu = crate::unpack::Unpacker::handles(f)
            && self.unpack.as_mut().map(|u| u.run(device, queue, enc, slot, f, &s.tex)).unwrap_or(false);
        if !on_gpu {
            match &f.pixels {
                Pixels::F16(v) => write_tex(queue, &s.tex, bytemuck::cast_slice(v), f.w * 8, f.w, f.h, 1),
                Pixels::Rgb16(v) => write_tex(
                    queue,
                    &s.tex,
                    bytemuck::cast_slice(&crate::unpack::rgb16_to_rgba(v)),
                    f.w * 8,
                    f.w,
                    f.h,
                    1,
                ),
                Pixels::U8(v) => write_tex(queue, &s.tex, v, f.w * 4, f.w, f.h, 1),
                Pixels::Yuv(y) => write_tex(queue, &s.tex, &y.to_rgba(f.w, f.h), f.w * 4, f.w, f.h, 1),
            }
        }
        s.frame_ptr = ptr;
        s.keep = Some(f.clone());
    }
}

impl GpuResources {
    /// Analyses the image of slot `which` (A 0, B 1) for the scopes window, if it changed (`key`).
    pub(crate) fn run_scopes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        which: usize,
        slot: &SlotDraw,
        (grid, wide): ([u32; 2], bool),
        key: &str,
    ) {
        let which = which.min(1);
        if self.scopes.is_none() || slot.frame.is_none() {
            return;
        }
        // usually already done by the viewer this frame (same image: nothing to do)
        self.upload(device, queue, enc, which, &slot.frame);
        if let Some(l) = slot.color.lut {
            self.ensure_lut(device, queue, l);
        }
        let lut = slot.color.lut.and_then(|l| self.luts[l].as_ref());
        let mut params = vec![0u8; PARAMS_SIZE];
        write_slot(&mut params, 0, slot, lut.map(|l| l.n as f32).unwrap_or(2.0));
        write_curves(&mut params, 0, slot);
        let Some(img) = &self.slots[which] else { return };
        let src = crate::scopes_gpu::Source {
            params: &params,
            image: &img.view,
            image_size: [img.w, img.h],
            dummy_tex: &self.dummy_tex,
            sampler: &self.sampler,
            curves: &self.curves_view,
            lut: lut.map(|l| &l.view).unwrap_or(&self.dummy_lut),
            dummy_lut: &self.dummy_lut,
            grid,
            wide,
        };
        if let Some(s) = self.scopes.as_mut() {
            s.run(device, queue, enc, &src, key);
        }
    }
}

fn put_f32(b: &mut [u8], o: usize, v: f32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_i32(b: &mut [u8], o: usize, v: i32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_mat3(b: &mut [u8], o: usize, m: &[[f32; 3]; 3]) {
    // rows (aligned to 16 bytes)
    for c in 0..3 {
        for r in 0..3 {
            put_f32(b, o + c * 16 + r * 4, m[r][c]);
        }
    }
}

fn write_slot(b: &mut [u8], o: usize, s: &SlotDraw, lut_n: f32) {
    let t = &s.color;
    put_u32(b, o, t.mode);
    put_i32(b, o + 4, t.in_curve);
    put_i32(b, o + 8, t.disp_curve);
    put_u32(
        b,
        o + 12,
        if s.missing {
            2
        } else if s.frame.is_some() {
            1
        } else {
            0
        },
    );
    put_f32(b, o + 16, t.in_lo);
    put_f32(b, o + 20, t.in_hi);
    put_f32(b, o + 24, t.disp_xmax);
    put_u32(b, o + 28, s.frame.as_ref().map(|f| f.alpha_varies as u32).unwrap_or(0));
    put_mat3(b, o + 32, &t.m1);
    put_mat3(b, o + 80, &t.m_ref);
    let (w, h) = s.frame.as_ref().map(|f| (f.w as f32, f.h as f32)).unwrap_or((1.0, 1.0));
    put_f32(b, o + 128, w);
    put_f32(b, o + 132, h);
    put_f32(b, o + 136, lut_n);
    // zebras: range of the input color space; an integer file (8-bit, video) can't go past 0..1
    let int_file = s.frame.as_ref().is_some_and(|f| f.baked || matches!(f.pixels, Pixels::U8(_) | Pixels::Yuv(_)));
    let (z_lo, z_hi) = if s.frame.as_ref().is_some_and(|f| f.baked) {
        (0.0, 1.0)
    } else if int_file {
        (t.zebra_lo.max(0.0), t.zebra_hi.min(1.0))
    } else {
        (t.zebra_lo, t.zebra_hi)
    };
    for k in 0..4 {
        put_f32(b, o + 144 + k * 4, s.rect[k]);
    }
    if let Some(g) = s.grade.filter(|g| !g.sliders_identity()) {
        // cc0 (160..176) and cc1.xy (176..184), then cc1.z = on
        for (k, x) in g.gpu().iter().enumerate() {
            put_f32(b, o + 160 + k * 4, *x);
        }
        put_f32(b, o + 184, 1.0);
    }
    if let Some(t) = s.grade.map(|g| g.tone).filter(|t| !t.is_identity()) {
        write_levels(b, o + 192, &t);
    }
    // zebra bounds written last: the colour correction must never change them (the zebras look at the
    // file's values, before any correction)
    put_f32(b, o + 140, z_lo);
    put_f32(b, o + 188, z_hi);
}

/// Levels of a slot (tone_on, lv_* in viewer.wgsl's Slot), from `o`.
fn write_levels(b: &mut [u8], o: usize, t: &crate::tone::Tone) {
    put_f32(b, o, if t.levels_on { 1.0 } else { 0.0 });
    put_f32(b, o + 4, if t.curves_on { 1.0 } else { 0.0 });
    // lv_b, lv_w, lv_g, lv_ob, lv_ow: one vec4 each (R, G, B, composite)
    for f in 0..5 {
        for k in 0..4 {
            put_f32(b, o + 16 + f * 16 + k * 4, t.levels[k][f]);
        }
    }
}

/// Curves table of slot `which` (Params.crv), when its curves are on.
fn write_curves(b: &mut [u8], which: usize, s: &SlotDraw) {
    let Some(t) = s.grade.map(|g| g.tone).filter(|t| t.curves_on) else { return };
    let base = CURVES_AT + which * crate::tone::TONE_LUT * 16;
    for (i, c) in t.curve.iter().enumerate() {
        for k in 0..4 {
            put_f32(b, base + i * 16 + k * 4, c[k]);
        }
    }
}

impl egui_wgpu::CallbackTrait for ViewerCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _sd: &egui_wgpu::ScreenDescriptor,
        enc: &mut wgpu::CommandEncoder,
        res: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(r) = res.get_mut::<GpuResources>() else { return vec![] };
        r.upload(device, queue, enc, 0, &self.a.frame);
        r.upload(device, queue, enc, 1, &self.b.frame);
        for s in [&self.a, &self.b] {
            if let Some(l) = s.color.lut {
                r.ensure_lut(device, queue, l);
            }
        }
        let lut_of = |r: &GpuResources, s: &SlotDraw| {
            s.color.lut.and_then(|l| r.luts[l].as_ref().map(|x| x.n as f32)).unwrap_or(2.0)
        };
        let mut b = vec![0u8; PARAMS_SIZE];
        let an = lut_of(r, &self.a);
        let bn = lut_of(r, &self.b);
        write_slot(&mut b, 0, &self.a, an);
        write_slot(&mut b, SLOT_SIZE, &self.b, bn);
        write_curves(&mut b, 0, &self.a);
        write_curves(&mut b, 1, &self.b);
        // Params fields after the two Slots
        const P: usize = 2 * SLOT_SIZE;
        let p = &self.p;
        put_f32(&mut b, P, self.rect_px[0]);
        put_f32(&mut b, P + 4, self.rect_px[1]);
        put_f32(&mut b, P + 8, p.img_origin[0]);
        put_f32(&mut b, P + 12, p.img_origin[1]);
        put_f32(&mut b, P + 16, p.scale);
        put_u32(&mut b, P + 20, p.mode);
        put_u32(&mut b, P + 24, p.ov_style);
        put_u32(&mut b, P + 28, p.matte_mask);
        put_u32(&mut b, P + 32, p.matte_from_b as u32);
        put_u32(&mut b, P + 36, p.nearest as u32);
        put_u32(&mut b, P + 40, p.taps);
        put_u32(&mut b, P + 44, p.view_chan);
        put_f32(&mut b, P + 48, p.base_size[0]);
        put_f32(&mut b, P + 52, p.base_size[1]);
        put_f32(&mut b, P + 56, p.wipe_c[0]);
        put_f32(&mut b, P + 60, p.wipe_c[1]);
        put_f32(&mut b, P + 64, p.wipe_n[0]);
        put_f32(&mut b, P + 68, p.wipe_n[1]);
        put_f32(&mut b, P + 72, p.diff_gain);
        put_f32(&mut b, P + 76, p.opacity);
        for k in 0..3 {
            put_f32(&mut b, P + 80 + k * 4, p.tint[k]);
            put_f32(&mut b, P + 96 + k * 4, p.bg[k]);
        }
        put_f32(&mut b, P + 92, 1.0);
        put_f32(&mut b, P + 108, 1.0);
        put_u32(&mut b, P + 112, p.zebra);
        put_f32(&mut b, P + 116, p.time);
        let i = self.index.min(1);
        queue.write_buffer(&r.params[i], 0, &b);
        // bind group (recreated if a texture changed)
        let key = (r.generation, 0usize, self.a.color.lut, self.b.color.lut);
        if r.bind_groups[i].is_none() || r.bind_keys[i] != key {
            let ta = r.slots[0].as_ref().map(|s| &s.view).unwrap_or(&r.dummy_tex);
            let tb = r.slots[1].as_ref().map(|s| &s.view).unwrap_or(&r.dummy_tex);
            let la = self.a.color.lut.and_then(|l| r.luts[l].as_ref()).map(|l| &l.view).unwrap_or(&r.dummy_lut);
            let lb = self.b.color.lut.and_then(|l| r.luts[l].as_ref()).map(|l| &l.view).unwrap_or(&r.dummy_lut);
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("viewer"),
                layout: &r.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: r.params[i].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(ta) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(tb) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&r.sampler) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&r.curves_view) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(la) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(lb) },
                ],
            });
            r.bind_groups[i] = Some(bg);
            r.bind_keys[i] = key;
        }
        vec![]
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        rp: &mut wgpu::RenderPass<'static>,
        res: &egui_wgpu::CallbackResources,
    ) {
        let Some(r) = res.get::<GpuResources>() else { return };
        let Some(bg) = &r.bind_groups[self.index.min(1)] else { return };
        rp.set_pipeline(&r.pipeline);
        rp.set_bind_group(0, bg, &[]);
        rp.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod layout_tests {
    use super::{PARAMS_SIZE, SLOT_SIZE};

    /// The offsets written by `write_slot` and `prepare` match the structs in viewer.wgsl.
    #[test]
    fn params_layout_matches_shader() {
        let m = naga::front::wgsl::parse_str(include_str!("viewer.wgsl")).unwrap();
        let layout = |name: &str| -> (Vec<(String, u32)>, u32) {
            m.types
                .iter()
                .find_map(|(_, t)| match &t.inner {
                    naga::TypeInner::Struct { members, span } if t.name.as_deref() == Some(name) => Some((
                        members.iter().map(|mb| (mb.name.clone().unwrap_or_default(), mb.offset)).collect(),
                        *span,
                    )),
                    _ => None,
                })
                .unwrap()
        };
        let (slot, slot_span) = layout("Slot");
        let want_slot = [
            ("mode", 0),
            ("in_curve", 4),
            ("disp_curve", 8),
            ("present", 12),
            ("in_lo", 16),
            ("in_hi", 20),
            ("disp_xmax", 24),
            ("alpha_varies", 28),
            ("m1", 32),
            ("m_ref", 80),
            ("size", 128),
            ("lut_n", 136),
            ("z_lo", 140),
            ("rect", 144),
            ("cc0", 160),
            ("cc1", 176),
            ("tone_on", 192),
            ("lv_b", 208),
            ("lv_w", 224),
            ("lv_g", 240),
            ("lv_ob", 256),
            ("lv_ow", 272),
        ];
        for (n, o) in want_slot {
            assert!(slot.contains(&(n.to_string(), o)), "Slot.{n} : {slot:?}");
        }
        assert_eq!(slot_span as usize, SLOT_SIZE);
        let (params, params_span) = layout("Params");
        let p = 2 * SLOT_SIZE as u32;
        let want = [
            ("slot_b", SLOT_SIZE as u32),
            ("vp_origin", p),
            ("img_origin", p + 8),
            ("scale", p + 16),
            ("mode", p + 20),
            ("ov_style", p + 24),
            ("matte_mask", p + 28),
            ("matte_from_b", p + 32),
            ("nearest", p + 36),
            ("taps", p + 40),
            ("view_chan", p + 44),
            ("base_size", p + 48),
            ("wipe_c", p + 56),
            ("wipe_n", p + 64),
            ("diff_gain", p + 72),
            ("opacity", p + 76),
            ("tint", p + 80),
            ("bg", p + 96),
            ("zebra", p + 112),
            ("time", p + 116),
            ("crv", super::CURVES_AT as u32),
        ];
        for (n, o) in want {
            assert!(params.contains(&(n.to_string(), o)), "Params.{n} : {params:?}");
        }
        assert!(params_span as usize <= PARAMS_SIZE, "{params_span}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{ColorTransform, Grade};

    fn slot(grade: Option<Grade>) -> Vec<u8> {
        let mut t = ColorTransform::passthrough();
        t.zebra_lo = -0.25;
        t.zebra_hi = 1234.0;
        let s = SlotDraw { frame: None, missing: false, color: Arc::new(t), rect: [0.0; 4], grade };
        let mut b = vec![0u8; SLOT_SIZE];
        write_slot(&mut b, 0, &s, 2.0);
        b
    }
    fn f32_at(b: &[u8], o: usize) -> f32 {
        f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
    }

    /// The colour correction must not touch the zebra bounds (it used to write 0 over the highlight
    /// threshold, putting zebras on the whole image as soon as a slider moved).
    #[test]
    fn grade_keeps_zebra_bounds() {
        let none = slot(None);
        let d = Grade::default();
        for g in [
            Grade { saturation: 0.3, ..d },
            Grade { contrast: 2.0, ..d },
            Grade { gamma: 0.5, ..d },
            Grade { gain: 3.0, ..d },
            Grade { offset: 0.2, ..d },
            Grade { tint: -0.7, ..d },
        ] {
            let b = slot(Some(g));
            assert_eq!(f32_at(&b, 140), -0.25, "{g:?}");
            assert_eq!(f32_at(&b, 188), 1234.0, "{g:?}");
            assert_eq!(f32_at(&b, 184), 1.0, "{g:?}");
            // everything but the correction block is the same as without correction
            assert_eq!(b[..160], none[..160], "{g:?}");
        }
        assert_eq!(f32_at(&none, 188), 1234.0);
        assert_eq!(f32_at(&none, 184), 0.0);
    }
}
