use std::path::Path;
use tiny_skia::Pixmap;

const OUT: &str = env!("OUT_DIR");

fn check_bird(image: &Pixmap, size: u32, mac: bool) {
    assert_eq!((image.width(), image.height()), (size, size));
    let mark = if mac { size * 13 / 16 } else { size };
    let at = |v| ((size - mark) * 128 + v * mark) / 256;
    let eye = image.pixel(at(185), at(88)).unwrap();
    assert!(eye.red() < 80 && eye.green() < 105, "eye at {size}px");
    assert_eq!(eye.alpha(), 255);
    if mark >= 64 {
        assert_eq!(image.pixel(at(179), at(82)).unwrap().red(), 255);
    }
    let wing = image.pixel(at(64), at(80)).unwrap();
    assert!(wing.blue() > 200 && wing.red() < 90, "wing at {size}px");
    let belly = image.pixel(at(148), at(164)).unwrap();
    assert!(
        belly.green() > 190 && belly.blue() > 230,
        "belly at {size}px"
    );
    if mac {
        assert!(image.pixels().iter().all(|p| p.alpha() == 255));
    } else {
        assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
    }
}

#[test]
fn windows_directory_points_to_decodable_dpi_frames() {
    let ico = include_bytes!(concat!(env!("OUT_DIR"), "/icon.ico"));
    let sizes = [16, 20, 24, 32, 40, 48, 64, 80, 96, 128, 256];
    assert_eq!(ico[..6], [0, 0, 1, 0, sizes.len() as u8, 0]);
    let entries = ico[6..6 + 16 * sizes.len()].as_chunks::<16>().0;
    for (entry, side) in entries.iter().zip(sizes) {
        assert_eq!(entry[..2], [side as u8; 2]);
        let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(entry[12..].try_into().unwrap()) as usize;
        let frame = Pixmap::decode_png(&ico[start..start + len]).unwrap();
        check_bird(&frame, side, false);
    }
}

#[test]
fn macos_has_opaque_standard_and_retina_frames_and_linux_has_alpha() {
    let out = Path::new(OUT);
    for size in [16, 32, 128, 256, 512] {
        for (suffix, scale) in [("", 1), ("@2x", 2)] {
            let file = format!("ruri.iconset/icon_{size}x{size}{suffix}.png");
            let frame = Pixmap::load_png(out.join(file)).unwrap();
            check_bird(&frame, size * scale, true);
        }
    }
    let linux = Pixmap::load_png(out.join("icon.png")).unwrap();
    check_bird(&linux, 1024, false);
}

#[test]
fn tray_preserves_the_eye_and_adds_contrast_only_around_the_template() {
    let template = Pixmap::load_png(Path::new(OUT).join("tray.png")).unwrap();
    let outlined = Pixmap::load_png(Path::new(OUT).join("tray-contrast.png")).unwrap();
    for icon in [&template, &outlined] {
        assert_eq!((icon.width(), icon.height()), (64, 64));
        assert_eq!(icon.pixel(43, 24).unwrap().alpha(), 0);
        assert_eq!(icon.pixel(20, 20).unwrap().alpha(), 255);
        assert_eq!(icon.pixel(40, 30).unwrap().alpha(), 255);
        assert_eq!(icon.pixel(0, 0).unwrap().alpha(), 0);
    }
    let mut edge = false;
    for (&mask, &pixel) in template.pixels().iter().zip(outlined.pixels()) {
        assert_eq!([mask.red(), mask.green(), mask.blue()], [0; 3]);
        if mask.alpha() == 255 {
            assert_eq!(pixel, mask);
        }
        edge |= mask.alpha() == 0 && pixel.red() > 180;
    }
    assert!(edge);
    let active = if cfg!(target_os = "linux") {
        outlined
    } else {
        template
    };
    let tray = include_bytes!(concat!(env!("OUT_DIR"), "/tray.rgba"));
    assert_eq!(active.take_demultiplied().as_slice(), tray);
}
