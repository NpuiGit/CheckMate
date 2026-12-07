//! Mise en forme des images sur la carte graphique, avant affichage :
//!
//! - vidéo YUV 8 bits (4:2:0 / 4:2:2 / 4:4:4) -> RGBA 8 bits (même calcul que `Yuv::to_rgba`) ;
//! - EXR sans alpha gardé en RGB demi-flottant dans le cache -> RGBA demi-flottant.
//!
//! Le processeur n'a plus rien à convertir à chaque image affichée. Sans compute shader (OpenGL),
//! ou pour une image trop grande pour un tampon, l'appelant convertit sur le processeur comme avant.

use crate::readers::{Frame, Pixels};
use eframe::egui_wgpu::wgpu;

const YUV_WGSL: &str = r#"
struct U { w: u32, h: u32, cw: u32, ch: u32, kr: f32, kb: f32, full: u32, uoff: u32, voff: u32, p0: u32, p1: u32, p2: u32 };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> src: array<u32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba8unorm, write>;

fn byte(i: u32) -> f32 {
    return f32((src[i >> 2u] >> ((i & 3u) * 8u)) & 255u);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) g: vec3<u32>) {
    if (g.x >= u.w || g.y >= u.h) {
        return;
    }
    let sx = f32(u.cw) / f32(u.w);
    let sy = f32(u.ch) / f32(u.h);
    var cx = f32(g.x);
    if (u.cw < u.w) { cx = (f32(g.x) + 0.5) * sx - 0.5; }
    var cy = f32(g.y);
    if (u.ch < u.h) { cy = (f32(g.y) + 0.5) * sy - 0.5; }
    let x0f = clamp(floor(cx), 0.0, f32(u.cw - 1u));
    let y0f = clamp(floor(cy), 0.0, f32(u.ch - 1u));
    let fx = clamp(cx - x0f, 0.0, 1.0);
    let fy = clamp(cy - y0f, 0.0, 1.0);
    let x0 = u32(x0f);
    let y0 = u32(y0f);
    let x1 = min(x0 + 1u, u.cw - 1u);
    let y1 = min(y0 + 1u, u.ch - 1u);
    // chrominance : verticale puis horizontale, centrée sur 128 (comme le calcul sur processeur)
    let ua0 = (byte(u.uoff + y0 * u.cw + x0) + (byte(u.uoff + y1 * u.cw + x0) - byte(u.uoff + y0 * u.cw + x0)) * fy - 128.0) * 255.0;
    let ub0 = (byte(u.uoff + y0 * u.cw + x1) + (byte(u.uoff + y1 * u.cw + x1) - byte(u.uoff + y0 * u.cw + x1)) * fy - 128.0) * 255.0;
    let va0 = (byte(u.voff + y0 * u.cw + x0) + (byte(u.voff + y1 * u.cw + x0) - byte(u.voff + y0 * u.cw + x0)) * fy - 128.0) * 255.0;
    let vb0 = (byte(u.voff + y0 * u.cw + x1) + (byte(u.voff + y1 * u.cw + x1) - byte(u.voff + y0 * u.cw + x1)) * fy - 128.0) * 255.0;
    let uu = ua0 + (ub0 - ua0) * fx;
    let vv = va0 + (vb0 - va0) * fx;
    var ys = 1.0 / 219.0;
    var yo = 16.0;
    var cs = 1.0 / 224.0;
    if (u.full != 0u) { ys = 1.0 / 255.0; yo = 0.0; cs = 1.0 / 255.0; }
    let kg = 1.0 - u.kr - u.kb;
    let rv = 2.0 * (1.0 - u.kr) * cs;
    let bu = 2.0 * (1.0 - u.kb) * cs;
    let gu = -u.kb * bu / kg;
    let gv = -u.kr * rv / kg;
    let l = (byte(g.y * u.w + g.x) - yo) * ys * 255.0;
    let r = clamp(l + rv * vv, 0.0, 255.0);
    let gg = clamp(l + gu * uu + gv * vv, 0.0, 255.0);
    let b = clamp(l + bu * uu, 0.0, 255.0);
    textureStore(dst, vec2<i32>(i32(g.x), i32(g.y)), vec4<f32>(r, gg, b, 255.0) / 255.0);
}
"#;

const RGB16_WGSL: &str = r#"
struct U { w: u32, h: u32, p0: u32, p1: u32 };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> src: array<u32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;

fn half(j: u32) -> f32 {
    let p = unpack2x16float(src[j >> 1u]);
    return select(p.x, p.y, (j & 1u) == 1u);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) g: vec3<u32>) {
    if (g.x >= u.w || g.y >= u.h) {
        return;
    }
    let i = (g.y * u.w + g.x) * 3u;
    textureStore(dst, vec2<i32>(i32(g.x), i32(g.y)), vec4<f32>(half(i), half(i + 1u), half(i + 2u), 1.0));
}
"#;

struct Pass {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    /// un jeu par slot (A, B) : les deux conversions d'une même image d'interface ne se marchent pas dessus
    params: [wgpu::Buffer; 2],
    src: [Option<wgpu::Buffer>; 2],
}

pub struct Unpacker {
    yuv: Pass,
    rgb16: Pass,
    max_buffer: u64,
}

fn make_pass(device: &wgpu::Device, label: &str, code: &str, format: wgpu::TextureFormat, params_size: u64) -> Pass {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(code.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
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
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
        ],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pl),
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let params = [0, 1].map(|_| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: params_size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    });
    Pass { pipeline, layout, params, src: [None, None] }
}

/// Octets regroupés par 4 (le tampon de stockage se lit en u32).
fn padded(mut v: Vec<u8>) -> Vec<u8> {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
    v
}

impl Unpacker {
    /// None si la carte (ou le pilote, ex. OpenGL) ne gère pas les compute shaders.
    pub fn new(device: &wgpu::Device, adapter: &wgpu::Adapter) -> Option<Unpacker> {
        if !adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS) {
            return None;
        }
        let l = device.limits();
        if l.max_storage_buffers_per_shader_stage == 0 || l.max_storage_textures_per_shader_stage == 0 {
            return None;
        }
        Some(Unpacker {
            yuv: make_pass(device, "unpack_yuv", YUV_WGSL, wgpu::TextureFormat::Rgba8Unorm, 48),
            rgb16: make_pass(device, "unpack_rgb16", RGB16_WGSL, wgpu::TextureFormat::Rgba16Float, 16),
            max_buffer: l.max_storage_buffer_binding_size.min(l.max_buffer_size),
        })
    }

    /// Format de texture d'une image : RGBA 8 bits ou RGBA demi-flottant.
    pub fn handles(f: &Frame) -> bool {
        matches!(f.pixels, Pixels::Yuv(_) | Pixels::Rgb16(_))
    }

    /// Enregistre la conversion de `f` vers `target` (taille f.w × f.h, usage STORAGE_BINDING).
    /// Renvoie false si l'image ne passe pas (trop grande) : convertir sur le processeur.
    pub fn run(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        slot: usize,
        f: &Frame,
        target: &wgpu::Texture,
    ) -> bool {
        let slot = slot.min(1);
        let (bytes, params, is_yuv): (Vec<u8>, Vec<u8>, bool) = match &f.pixels {
            Pixels::Yuv(y) => {
                let mut b = Vec::with_capacity(y.bytes() + 4);
                b.extend_from_slice(&y.y);
                b.extend_from_slice(&y.u);
                b.extend_from_slice(&y.v);
                let mut p = vec![];
                for v in [f.w, f.h, y.cw, y.ch] {
                    p.extend_from_slice(&v.to_le_bytes());
                }
                p.extend_from_slice(&y.kr.to_le_bytes());
                p.extend_from_slice(&y.kb.to_le_bytes());
                for v in [y.full as u32, y.y.len() as u32, (y.y.len() + y.u.len()) as u32, 0, 0, 0] {
                    p.extend_from_slice(&v.to_le_bytes());
                }
                (padded(b), p, true)
            }
            Pixels::Rgb16(v) => {
                let mut p = vec![];
                for x in [f.w, f.h, 0, 0] {
                    p.extend_from_slice(&x.to_le_bytes());
                }
                (padded(bytemuck::cast_slice(v).to_vec()), p, false)
            }
            _ => return false,
        };
        if bytes.len() as u64 > self.max_buffer {
            return false;
        }
        let pass = if is_yuv { &mut self.yuv } else { &mut self.rgb16 };
        let need = bytes.len() as u64;
        if pass.src[slot].as_ref().map(|b| b.size() < need).unwrap_or(true) {
            pass.src[slot] = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("unpack_src"),
                size: need,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let src = pass.src[slot].as_ref().unwrap();
        queue.write_buffer(src, 0, &bytes);
        queue.write_buffer(&pass.params[slot], 0, &params);
        let view = target.create_view(&Default::default());
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("unpack"),
            layout: &pass.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: pass.params[slot].as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: src,
                        offset: 0,
                        size: wgpu::BufferSize::new(need),
                    }),
                },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&view) },
            ],
        });
        let mut cp =
            enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("unpack"), timestamp_writes: None });
        cp.set_pipeline(&pass.pipeline);
        cp.set_bind_group(0, &bg, &[]);
        cp.dispatch_workgroups(f.w.div_ceil(16), f.h.div_ceil(16), 1);
        true
    }
}

/// RGB demi-flottant -> RGBA (alpha 1), sur le processeur (repli).
pub fn rgb16_to_rgba(v: &[u16]) -> Vec<u16> {
    let one = half::f16::ONE.to_bits();
    let mut out = Vec::with_capacity(v.len() / 3 * 4);
    for p in v.as_chunks::<3>().0.iter() {
        out.extend_from_slice(&[p[0], p[1], p[2], one]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readers::Yuv;
    use std::sync::Arc;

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

    fn run_and_read(
        d: &wgpu::Device,
        q: &wgpu::Queue,
        u: &mut Unpacker,
        f: &Frame,
        fmt: wgpu::TextureFormat,
        bpp: u32,
    ) -> Vec<u8> {
        let tex = d.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: f.w, height: f.h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: fmt,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let bpr = (f.w * bpp).div_ceil(256) * 256;
        let buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (bpr * f.h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = d.create_command_encoder(&Default::default());
        assert!(u.run(d, q, &mut enc, 0, f, &tex));
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(f.h) },
            },
            wgpu::Extent3d { width: f.w, height: f.h, depth_or_array_layers: 1 },
        );
        q.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buf.slice(..).get_mapped_range().unwrap().to_vec();
        let mut out = vec![];
        for y in 0..f.h as usize {
            out.extend_from_slice(&data[y * bpr as usize..y * bpr as usize + (f.w * bpp) as usize]);
        }
        out
    }

    #[test]
    fn gpu_matches_cpu() {
        let Some((d, q, ad)) = gpu() else {
            eprintln!("pas de carte graphique : test ignoré");
            return;
        };
        eprintln!("carte : {:?}", ad.get_info().name);
        let mut u = Unpacker::new(&d, &ad).expect("compute");
        let mut seed = 7u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 33) as u8
        };
        for (w, h, fmt) in [(37u32, 21u32, "yuv420p"), (64, 32, "yuv422p"), (33, 17, "yuv444p")] {
            for full in [false, true] {
                let (cw, ch) = Yuv::plane_sizes(w, h, fmt);
                let yuv = Yuv {
                    y: (0..w * h).map(|_| rnd()).collect(),
                    u: (0..cw * ch).map(|_| rnd()).collect(),
                    v: (0..cw * ch).map(|_| rnd()).collect(),
                    cw,
                    ch,
                    kr: 0.2126,
                    kb: 0.0722,
                    full,
                };
                let cpu = yuv.to_rgba(w, h);
                let f = Frame { w, h, pixels: Pixels::Yuv(Arc::new(yuv)), alpha_varies: false, baked: false };
                let g = run_and_read(&d, &q, &mut u, &f, wgpu::TextureFormat::Rgba8Unorm, 4);
                let maxd = cpu.iter().zip(g.iter()).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
                eprintln!("YUV {fmt} {w}x{h} full={full} : écart max {maxd}");
                assert!(maxd <= 1);
            }
        }
        let (w, h) = (41u32, 13u32);
        let rgb: Vec<u16> =
            (0..w * h * 3).map(|i| half::f16::from_f32((i as f32 * 0.37).sin() * 50.0).to_bits()).collect();
        let want = rgb16_to_rgba(&rgb);
        let f = Frame { w, h, pixels: Pixels::Rgb16(rgb), alpha_varies: false, baked: false };
        let g = run_and_read(&d, &q, &mut u, &f, wgpu::TextureFormat::Rgba16Float, 8);
        assert_eq!(bytemuck::cast_slice::<u16, u8>(&want), &g[..]);
        eprintln!("RGB16 -> RGBA16F : identique au bit près");
    }
}
