//! Pixel comparison helper for the A/B check against the Braccato reference
//! (`cargo run --release --example render` in `packages/core-rs`; method in
//! `docs/ANIMATION_REFERENCE.md`).
//!
//! ```text
//! cargo run -p overlayrics-render --example ab_diff -- \
//!     --a ours-zone.png --b ref.png --out diff.png [--json]
//! ```
//!
//! Both PNGs are composited over the same dark background (`#101016`) using
//! straight alpha, then compared channel by channel:
//! - `mae`: mean absolute error over R, G, B, in 0..255.
//! - `ssim`: structural similarity over 8x8 luma windows (Wang et al. 2004,
//!   `C1 = (0.01 * L)^2`, `C2 = (0.03 * L)^2`, `L = 255`).
//!
//! The diff PNG holds `|a - b|` per channel over that background.

use image::RgbaImage;
use std::path::PathBuf;
use std::process::ExitCode;

/// Dark background used to flatten transparent overlay frames.
const BG: [f64; 3] = [16.0, 16.0, 22.0];
const SSIM_WINDOW: usize = 8;
const C1: f64 = (0.01 * 255.0) * (0.01 * 255.0);
const C2: f64 = (0.03 * 255.0) * (0.03 * 255.0);

struct Args {
    a: PathBuf,
    b: PathBuf,
    out: PathBuf,
    json: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = None;
    let mut b = None;
    let mut out = None;
    let mut json = false;
    let mut argv = std::env::args().skip(1);
    while let Some(arg) = argv.next() {
        match arg.as_str() {
            "--a" => a = argv.next().map(PathBuf::from),
            "--b" => b = argv.next().map(PathBuf::from),
            "--out" => out = argv.next().map(PathBuf::from),
            "--json" => json = true,
            "-h" | "--help" => {
                println!("usage: ab_diff --a A.png --b B.png --out DIFF.png [--json]");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Args {
        a: a.ok_or("--a is required")?,
        b: b.ok_or("--b is required")?,
        out: out.ok_or("--out is required")?,
        json,
    })
}

/// Flatten straight-alpha RGBA to opaque RGB over [`BG`].
fn composite(img: &RgbaImage) -> Vec<[f64; 3]> {
    img.pixels()
        .map(|p| {
            let a = f64::from(p[3]) / 255.0;
            let mut rgb = [0.0; 3];
            for (c, slot) in rgb.iter_mut().enumerate() {
                *slot = f64::from(p[c]) * a + BG[c] * (1.0 - a);
            }
            rgb
        })
        .collect()
}

/// Mean absolute error over the three colour channels, in 0..255.
fn mae(a: &[[f64; 3]], b: &[[f64; 3]]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let sum: f64 = a
        .iter()
        .zip(b)
        .map(|(p, q)| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() + (p[2] - q[2]).abs())
        .sum();
    sum / (a.len() * 3) as f64
}

fn luma(p: [f64; 3]) -> f64 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// Mean SSIM over clipped 8x8 luma windows (stride 4, borders clamped).
fn ssim(a: &[[f64; 3]], b: &[[f64; 3]], w: usize, h: usize) -> f64 {
    if w == 0 || h == 0 || a.len() != w * h || b.len() != w * h {
        return 0.0;
    }
    let la: Vec<f64> = a.iter().map(|p| luma(*p)).collect();
    let lb: Vec<f64> = b.iter().map(|p| luma(*p)).collect();
    let wx = SSIM_WINDOW.min(w);
    let wy = SSIM_WINDOW.min(h);
    let step = (SSIM_WINDOW / 2).max(1);
    let n = (wx * wy) as f64;
    let mut total = 0.0;
    let mut windows = 0usize;
    let mut y0 = 0usize;
    loop {
        let mut x0 = 0usize;
        loop {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for y in y0..y0 + wy {
                for x in x0..x0 + wx {
                    let (va, vb) = (la[y * w + x], lb[y * w + x]);
                    sa += va;
                    sb += vb;
                    saa += va * va;
                    sbb += vb * vb;
                    sab += va * vb;
                }
            }
            let ma = sa / n;
            let mb = sb / n;
            let va = (saa / n - ma * ma).max(0.0);
            let vb = (sbb / n - mb * mb).max(0.0);
            let cov = sab / n - ma * mb;
            let num = (2.0 * ma * mb + C1) * (2.0 * cov + C2);
            let den = (ma * ma + mb * mb + C1) * (va + vb + C2);
            total += if den > 0.0 { num / den } else { 1.0 };
            windows += 1;
            if x0 + wx >= w {
                break;
            }
            x0 = (x0 + step).min(w - wx);
        }
        if y0 + wy >= h {
            break;
        }
        y0 = (y0 + step).min(h - wy);
    }
    if windows == 0 {
        0.0
    } else {
        total / windows as f64
    }
}

fn diff_image(a: &[[f64; 3]], b: &[[f64; 3]], w: u32, h: u32) -> Option<RgbaImage> {
    if a.len() != b.len() || a.len() != (w * h) as usize {
        return None;
    }
    let mut buf = Vec::with_capacity(a.len() * 4);
    for (p, q) in a.iter().zip(b) {
        for c in 0..3 {
            buf.push((p[c] - q[c]).abs().round().clamp(0.0, 255.0) as u8);
        }
        buf.push(255);
    }
    RgbaImage::from_raw(w, h, buf)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("ab_diff: {e}");
            return ExitCode::from(2);
        }
    };
    let load = |p: &PathBuf| -> Result<RgbaImage, String> {
        image::open(p)
            .map_err(|e| format!("cannot read {}: {e}", p.display()))
            .map(|i| i.to_rgba8())
    };
    let (ia, ib) = match (load(&args.a), load(&args.b)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("ab_diff: {e}");
            return ExitCode::from(1);
        }
    };
    if ia.dimensions() != ib.dimensions() {
        eprintln!(
            "ab_diff: size mismatch: {}x{} vs {}x{}",
            ia.width(),
            ia.height(),
            ib.width(),
            ib.height()
        );
        return ExitCode::from(1);
    }
    let (w, h) = ia.dimensions();
    let ca = composite(&ia);
    let cb = composite(&ib);
    let err = mae(&ca, &cb);
    let sim = ssim(&ca, &cb, w as usize, h as usize);
    let diff = diff_image(&ca, &cb, w, h).expect("same dimensions");
    if let Err(e) = diff.save(&args.out) {
        eprintln!("ab_diff: cannot write {}: {e}", args.out.display());
        return ExitCode::from(1);
    }
    if args.json {
        println!(
            "{{\"width\":{w},\"height\":{h},\"mae\":{err:.4},\"ssim\":{sim:.6},\"a\":{:?},\"b\":{:?},\"out\":{:?}}}",
            args.a.display().to_string(),
            args.b.display().to_string(),
            args.out.display().to_string()
        );
    } else {
        println!("{w}x{h} MAE={err:.4} SSIM={sim:.6}");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(w: u32, h: u32, v: u8) -> RgbaImage {
        RgbaImage::from_pixel(w, h, image::Rgba([v, v, v, 255]))
    }

    #[test]
    fn identical_images_are_perfect() {
        let img = gray(16, 16, 120);
        let c = composite(&img);
        assert_eq!(mae(&c, &c), 0.0);
        assert!((ssim(&c, &c, 16, 16) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn transparent_pixels_composite_to_background() {
        let clear = RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 0]));
        let c = composite(&clear);
        assert_eq!(c[0], BG);
    }

    #[test]
    fn half_transparent_white_blends_with_background() {
        let img = RgbaImage::from_pixel(2, 2, image::Rgba([255, 255, 255, 128]));
        let c = composite(&img);
        let a = 128.0 / 255.0;
        for ch in 0..3 {
            let want = 255.0 * a + BG[ch] * (1.0 - a);
            assert!((c[0][ch] - want).abs() < 1e-9);
        }
    }

    #[test]
    fn mae_of_black_and_white_is_255() {
        let a = composite(&gray(8, 8, 0));
        let b = composite(&gray(8, 8, 255));
        assert!((mae(&a, &b) - 255.0).abs() < 1e-9);
        let s = ssim(&a, &b, 8, 8);
        // Opaque black vs opaque white: two constant windows, variance 0,
        // covariance 0, means 0 and 255 -> SSIM = C1 / (255^2 + C1).
        let want = C1 / (255.0 * 255.0 + C1);
        assert!((s - want).abs() < 1e-9, "ssim={s} want={want}");
    }

    #[test]
    fn diff_image_is_absolute_difference() {
        let a = vec![[10.0, 20.0, 30.0]];
        let b = vec![[15.0, 10.0, 30.0]];
        let d = diff_image(&a, &b, 1, 1).unwrap();
        assert_eq!(d.get_pixel(0, 0).0, [5, 10, 0, 255]);
    }
}
