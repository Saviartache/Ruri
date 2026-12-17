use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{Options, Tree};
use std::{env, fs, path::Path};

const BIRD: &str = include_str!("../../assets/icon.svg");
const TRAY: &str = include_str!("../../assets/tray.svg");
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn render(tree: &Tree, side: u32, mac: bool) -> Result<Pixmap> {
    let mut image = Pixmap::new(side, side).ok_or("invalid icon size")?;
    let size = side as f32;
    let inset = if mac {
        image.fill(Color::from_rgba8(246, 247, 251, 255));
        size * 3. / 32.
    } else {
        0.
    };
    let scale = (size - 2. * inset) / tree.size().width();
    let transform = Transform::from_scale(scale, scale).post_translate(inset, inset);
    resvg::render(tree, transform, &mut image.as_mut());
    Ok(image)
}

fn bird(tree: &Tree, side: u32, mac: bool) -> Result<Pixmap> {
    if side >= 64 {
        return render(tree, side, mac);
    }
    let scale = (if mac { 13. / 16. } else { 1. }) * side as f32 / 256.;
    let inset = (side as f32 - 256. * scale) / 2.;
    let align = |v: f32| ((v * scale + inset).floor() + 0.5 - inset) / scale;
    // Snap the entire eye to the pixel grid. Hide the glint below one pixel.
    let eye = format!("translate({} {})", align(185.), align(88.));
    let svg = BIRD.replace("translate(185 88)", &eye);
    let options = Options {
        style_sheet: (scale * 11. < 1.).then(|| "#glint { display: none; }".into()),
        ..Options::default()
    };
    render(&Tree::from_str(&svg, &options)?, side, mac)
}

fn windows_icon(tree: &Tree, out: &Path) -> Result<()> {
    const SIZES: [u32; 11] = [16, 20, 24, 32, 40, 48, 64, 80, 96, 128, 256];
    let mut ico = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    ico.resize(6 + SIZES.len() * 16, 0);
    for (i, side) in SIZES.into_iter().enumerate() {
        let png = bird(tree, side, false)?.encode_png()?;
        let offset = ico.len() as u32;
        let entry = &mut ico[6 + i * 16..][..16];
        // ICO stores 256 as zero and each PNG offset relative to the file start.
        entry[..8].copy_from_slice(&[side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        entry[8..12].copy_from_slice(&(png.len() as u32).to_le_bytes());
        entry[12..].copy_from_slice(&offset.to_le_bytes());
        ico.extend_from_slice(&png);
    }
    let path = out.join("icon.ico");
    fs::write(&path, ico)?;
    println!("cargo::metadata=ico={}", path.display());
    Ok(())
}

fn mac_icons(tree: &Tree, out: &Path) -> Result<()> {
    let dir = out.join("ruri.iconset");
    fs::create_dir_all(&dir)?;
    for size in [16, 32, 128, 256, 512] {
        for (suffix, scale) in [("", 1), ("@2x", 2)] {
            let file = format!("icon_{size}x{size}{suffix}.png");
            bird(tree, size * scale, true)?.save_png(dir.join(file))?;
        }
    }
    Ok(())
}

fn tray_icons(out: &Path) -> Result<()> {
    let options = Options {
        style_sheet: Some("#edge { display: inline; }".into()),
        ..Options::default()
    };
    let template = render(&Tree::from_str(TRAY, &Options::default())?, 64, false)?;
    let outlined = render(&Tree::from_str(TRAY, &options)?, 64, false)?;
    template.save_png(out.join("tray.png"))?;
    outlined.save_png(out.join("tray-contrast.png"))?;
    let target = env::var("CARGO_CFG_TARGET_OS")?;
    let tray = if target == "linux" {
        outlined
    } else {
        template
    };
    fs::write(out.join("tray.rgba"), tray.take_demultiplied())?;
    Ok(())
}

fn main() -> Result<()> {
    println!("cargo::rerun-if-changed=../../assets/icon.svg");
    println!("cargo::rerun-if-changed=../../assets/tray.svg");
    let out = env::var_os("OUT_DIR").ok_or("missing build output directory")?;
    let out = Path::new(&out);
    let tree = Tree::from_str(BIRD, &Options::default())?;
    let icon = render(&tree, 64, false)?;
    fs::write(out.join("icon.rgba"), icon.take_demultiplied())?;
    tray_icons(out)?;
    windows_icon(&tree, out)?;
    mac_icons(&tree, out)?;
    render(&tree, 1024, false)?.save_png(out.join("icon.png"))?;
    Ok(())
}
