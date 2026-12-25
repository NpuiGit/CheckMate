//! Synthetic media for the benchmarks, generated on first use in a temporary folder.
//!
//! Deterministic: two builds (base / head) measure the same bytes. The picture looks like a render (smooth
//! gradients, shapes, soft alpha edge, light grain) so that compressors behave as on real frames, not as on a flat
//! color or on pure noise.

use rusty_exr::{Compression, EncodeOptions, Image, Samples};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Frame size of every generated image (HD: the common review size; UHD costs about 4×).
pub const W: u32 = 1920;
pub const H: u32 = 1080;
/// Frames of the sequence read through the cache.
pub const SEQ_FRAMES: i64 = 48;
pub const FIRST_FRAME: i64 = 1001;
/// Images of the movie.
pub const MOVIE_FRAMES: usize = 500;

/// Synthetic project, built-in pipeline profile: shots × departments × versions × frames (1-byte files).
pub const SHOTS: usize = 24;
pub const DEPTS: [&str; 3] = ["animation", "compositing", "lighting"];
pub const VERSIONS: usize = 3;
pub const PROJECT_FRAMES: i64 = 100;
/// Frames of the long sequence folder (scan of a single version).
pub const LONG_SEQ: i64 = 2000;

pub struct Fixtures {
    dir: PathBuf,
    files: OnceLock<Files>,
    project: OnceLock<PathBuf>,
    long_seq: OnceLock<PathBuf>,
    sequence: OnceLock<PathBuf>,
    movie: OnceLock<Option<PathBuf>>,
}

/// Encoded single images, in memory (decoding is measured without the disk).
pub struct Files {
    pub exr: Vec<(&'static str, Vec<u8>)>,
    pub ldr: Vec<(&'static str, &'static str, Vec<u8>)>,
    /// HD beauty + `CryptoObject` (4 ranks in 2 float layers, 144 objects, manifest), ZIP
    pub crypto: Vec<u8>,
}

impl Fixtures {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Fixtures {
            dir,
            files: OnceLock::new(),
            project: OnceLock::new(),
            long_seq: OnceLock::new(),
            sequence: OnceLock::new(),
            movie: OnceLock::new(),
        }
    }

    /// One frame in every measured format.
    pub fn files(&self) -> &Files {
        self.files.get_or_init(|| {
            let p = Planes::render(0);
            let half = |v: &[f32]| Samples::F16(v.iter().map(|&x| half::f16::from_f32(x).to_bits()).collect());
            let rgba_img = |f32: bool| {
                let mut img = Image::new(W, H);
                for (name, plane) in ["R", "G", "B", "A"].iter().zip(p.rgba.iter()) {
                    let s = if f32 { Samples::F32(plane.clone()) } else { half(plane) };
                    img = img.with_channel(*name, s);
                }
                img
            };
            let enc = |img: &Image, c: Compression| rusty_exr::encode(img, &EncodeOptions::new(c)).expect("EXR encode");
            let rgba = rgba_img(false);
            let mut rgb_only = Image::new(W, H);
            for (k, name) in ["R", "G", "B"].iter().enumerate() {
                rgb_only = rgb_only.with_channel(*name, half(&p.rgba[k]));
            }
            // beauty + 3 AOVs (13 channels), as a lighting render
            let mut multi = rgba_img(false);
            for (n, aov) in ["diffuse", "specular", "emission"].iter().enumerate() {
                for (k, c) in ["R", "G", "B"].iter().enumerate() {
                    let plane: Vec<f32> = p.rgba[k].iter().map(|v| v * (0.6 - 0.2 * n as f32)).collect();
                    multi = multi.with_channel(format!("{aov}.{c}"), half(&plane));
                }
            }
            let exr = vec![
                ("zip", enc(&rgba, Compression::Zip)),
                ("piz", enc(&rgba, Compression::Piz)),
                ("dwaa", enc(&rgba, Compression::Dwaa)),
                ("none", enc(&rgba, Compression::None)),
                ("zip-rgb", enc(&rgb_only, Compression::Zip)),
                ("zip-f32", enc(&rgba_img(true), Compression::Zip)),
                ("zip-aov", enc(&multi, Compression::Zip)),
            ];
            let to8 = |v: f32| (display(v) * 255.0 + 0.5) as u8;
            let to16 = |v: f32| (display(v) * 65535.0 + 0.5) as u16;
            let rgb8: Vec<u8> = (0..(W * H) as usize).flat_map(|i| [0, 1, 2].map(|k| to8(p.rgba[k][i]))).collect();
            let rgb16: Vec<u16> = (0..(W * H) as usize).flat_map(|i| [0, 1, 2].map(|k| to16(p.rgba[k][i]))).collect();
            let img8 = image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(W, H, rgb8).unwrap());
            let img16 = image::DynamicImage::ImageRgb16(image::ImageBuffer::from_raw(W, H, rgb16).unwrap());
            let enc_ldr = |img: &image::DynamicImage, f: image::ImageFormat| {
                let mut out = std::io::Cursor::new(vec![]);
                img.write_to(&mut out, f).expect("image encode");
                out.into_inner()
            };
            let ldr = vec![
                ("png8", "png", enc_ldr(&img8, image::ImageFormat::Png)),
                ("png16", "png", enc_ldr(&img16, image::ImageFormat::Png)),
                ("jpeg", "jpg", enc_ldr(&img8, image::ImageFormat::Jpeg)),
                ("tiff16", "tif", enc_ldr(&img16, image::ImageFormat::Tiff)),
            ];
            Files { exr, ldr, crypto: enc(&crypto_img(&p), Compression::Zip) }
        })
    }

    /// EXR sequence on disk (ZIP, half RGBA), `SEQ_FRAMES` frames: path of its first frame.
    pub fn sequence(&self) -> &Path {
        self.sequence.get_or_init(|| {
            let d = self.dir.join("seq_exr");
            let _ = std::fs::create_dir_all(&d);
            for i in 0..SEQ_FRAMES {
                let p = Planes::render(i as u32);
                let mut img = Image::new(W, H);
                for (name, plane) in ["R", "G", "B", "A"].iter().zip(p.rgba.iter()) {
                    let bits = plane.iter().map(|&x| half::f16::from_f32(x).to_bits()).collect();
                    img = img.with_channel(*name, Samples::F16(bits));
                }
                let bytes = rusty_exr::encode(&img, &EncodeOptions::new(Compression::Zip)).expect("EXR encode");
                std::fs::write(d.join(format!("plate.{}.exr", FIRST_FRAME + i)), bytes).expect("write fixture");
            }
            d.join(format!("plate.{FIRST_FRAME}.exr"))
        })
    }

    /// HD movie of `MOVIE_FRAMES` images with distant keyframes (every 250 images), as most mp4 found online; None
    /// without ffmpeg.
    pub fn movie(&self) -> Option<&Path> {
        self.movie
            .get_or_init(|| {
                crate::movie::tool("ffmpeg")?;
                let mov = self.dir.join("movie.mov");
                let ok = crate::movie::command_pub("ffmpeg")
                    .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc=s={W}x{H}:r=25")])
                    .args(["-frames:v", &MOVIE_FRAMES.to_string(), "-c:v", "mpeg4", "-g", "250"])
                    .args(["-sc_threshold", "1000000000", "-q:v", "4", "-pix_fmt", "yuv420p"])
                    .arg(&mov)
                    .status()
                    .is_ok_and(|s| s.success());
                ok.then_some(mov)
            })
            .as_deref()
    }

    /// Project folder (built-in pipeline profile), file contents irrelevant: only the tree is read.
    pub fn project(&self) -> &Path {
        self.project.get_or_init(|| {
            let root = self.dir.join("project");
            for s in 0..SHOTS {
                let shot = format!("sh{:04}", (s + 1) * 10);
                for dept in DEPTS {
                    for v in 1..=VERSIONS {
                        let name = format!("{shot}-{dept}-main_v{v:03}");
                        let d = root.join("WORK/shots").join(&shot).join("images").join(dept).join(&name);
                        std::fs::create_dir_all(&d).expect("fixture folder");
                        for f in 0..PROJECT_FRAMES {
                            std::fs::write(d.join(format!("{name}.{}.exr", FIRST_FRAME + f)), b"x").expect("write");
                        }
                    }
                }
            }
            root
        })
    }

    /// Single folder with a `LONG_SEQ`-frame sequence (1-byte files).
    pub fn long_seq(&self) -> &Path {
        self.long_seq.get_or_init(|| {
            let d = self.dir.join("long_seq");
            std::fs::create_dir_all(&d).expect("fixture folder");
            for f in 0..LONG_SEQ {
                std::fs::write(d.join(format!("comp_v012.{:04}.exr", f + 1)), b"x").expect("write");
            }
            d
        })
    }
}

/// sRGB-like curve, enough to make plausible 8/16-bit files.
fn display(v: f32) -> f32 {
    v.clamp(0.0, 1.0).powf(1.0 / 2.2)
}

/// Deterministic pseudo-random value in [-1, 1].
/// Half RGBA beauty + a Cryptomatte `CryptoObject` with 4 ranks (`CryptoObject00`, `01`): a 16 × 9 grid of
/// objects, each pixel fully covered by its own except 2 px wide antialiased vertical edges (two IDs at 50 %).
fn crypto_img(p: &Planes) -> Image {
    const CELL: u32 = 120;
    let cols = W.div_ceil(CELL);
    let id = |k: u32| f32::from_bits(0x3F80_0000 | (k.wrapping_mul(0x9E37_79B1) >> 9));
    let n = (W * H) as usize;
    let mut ch = [vec![0f32; n], vec![0f32; n], vec![0f32; n], vec![0f32; n]];
    for y in 0..H {
        for x in 0..W {
            let i = (y * W + x) as usize;
            let own = (y / CELL) * cols + x / CELL;
            if x % CELL < 2 && x >= CELL {
                (ch[0][i], ch[1][i], ch[2][i], ch[3][i]) = (id(own), 0.5, id(own - 1), 0.5);
            } else {
                (ch[0][i], ch[1][i]) = (id(own), 1.0);
            }
        }
    }
    let half = |v: &[f32]| Samples::F16(v.iter().map(|&x| half::f16::from_f32(x).to_bits()).collect());
    let mut img = Image::new(W, H);
    for (name, plane) in ["R", "G", "B", "A"].iter().zip(p.rgba.iter()) {
        img = img.with_channel(*name, half(plane));
    }
    let [i0, c0, i1, c1] = ch;
    let zeros = || Samples::F32(vec![0f32; n]);
    img = img
        .with_channel("CryptoObject00.R", Samples::F32(i0))
        .with_channel("CryptoObject00.G", Samples::F32(c0))
        .with_channel("CryptoObject00.B", Samples::F32(i1))
        .with_channel("CryptoObject00.A", Samples::F32(c1));
    for c in ["R", "G", "B", "A"] {
        img = img.with_channel(format!("CryptoObject01.{c}"), zeros());
    }
    let objects = H.div_ceil(CELL) * cols;
    let manifest: Vec<String> =
        (0..objects).map(|k| format!(r#""/root/geo/obj_{k:03}":"{:08x}""#, id(k).to_bits())).collect();
    let text = |s: &str| rusty_exr::AttributeValue::Text(s.as_bytes().to_vec());
    img.header.set("cryptomatte/f834d0a/name", text("CryptoObject"));
    img.header.set("cryptomatte/f834d0a/hash", text("MurmurHash3_32"));
    img.header.set("cryptomatte/f834d0a/conversion", text("uint32_to_float32"));
    img.header.set("cryptomatte/f834d0a/manifest", text(&format!("{{{}}}", manifest.join(","))));
    img
}

fn hash(x: u32, y: u32, k: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ k.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 32767.5 - 1.0
}

/// Linear RGBA planes of one frame.
struct Planes {
    rgba: [Vec<f32>; 4],
}

impl Planes {
    fn render(frame: u32) -> Self {
        let n = (W * H) as usize;
        let mut rgba = [vec![0f32; n], vec![0f32; n], vec![0f32; n], vec![1f32; n]];
        let (cx, cy, r) = (600.0 + frame as f32 * 12.0, 540.0, 260.0);
        for y in 0..H {
            for x in 0..W {
                let i = (y * W + x) as usize;
                let (u, v) = (x as f32 / W as f32, y as f32 / H as f32);
                // sky / ground gradient with soft bands
                let mut c = [0.18 + 0.5 * v, 0.22 + 0.35 * v, 0.35 + 0.2 * (1.0 - v)];
                let band = 0.5 + 0.5 * (u * 23.0 + v * 7.0 + frame as f32 * 0.1).sin();
                c = c.map(|k| k * (0.85 + 0.3 * band));
                // bright ball (values above 1, as in a render), soft-edged alpha around it
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                let cover = ((r - d) / 3.0).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let shade = 0.4 + 2.6 * (1.0 - d / r).max(0.0);
                    let ball = [2.0, 0.8, 0.3].map(|k| k * shade);
                    c = [0, 1, 2].map(|k| c[k] * (1.0 - cover) + ball[k] * cover);
                }
                // grain: as on a plate or a noisy render
                let g = 1.0 + 0.02 * hash(x, y, frame);
                for k in 0..3 {
                    rgba[k][i] = c[k] * g;
                }
                rgba[3][i] = if u < 0.75 { 1.0 } else { cover.max(0.2) };
            }
        }
        Planes { rgba }
    }
}
