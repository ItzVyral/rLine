//! icongen — rasterise les SVG de `assets/brand` vers toutes les cibles.
//!
//! Lancement depuis la racine du dépôt : `cargo run --release --manifest-path tools/icongen/Cargo.toml`

use std::{fs, path::{Path, PathBuf}};

use resvg::{tiny_skia, usvg};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("racine du dépôt")
}

/// Rend un SVG en PNG carré `size`×`size`.
fn render(svg: &Path, size: u32) -> tiny_skia::Pixmap {
    let data = fs::read(svg).unwrap_or_else(|e| panic!("lecture {svg:?}: {e}"));
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default()).expect("SVG invalide");
    let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
    let s = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(s, s), &mut pixmap.as_mut());
    pixmap
}

fn save_png(svg: &Path, size: u32, out: &Path) {
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    render(svg, size).save_png(out).unwrap();
    println!("  {} ({size}px)", out.display());
}

fn save_ico(svg: &Path, sizes: &[u32], out: &Path) {
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for &s in sizes {
        let pm = render(svg, s);
        // tiny-skia stocke du RGBA prémultiplié : on le dé-prémultiplie pour l'ICO.
        let rgba: Vec<u8> = pm.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
        let img = ico::IconImage::from_rgba_data(s, s, rgba);
        dir.add_entry(ico::IconDirEntry::encode(&img).unwrap());
    }
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    dir.write(fs::File::create(out).unwrap()).unwrap();
    println!("  {} ({sizes:?})", out.display());
}

fn main() {
    let r = root();
    let brand = r.join("assets/brand");
    let b = |n: &str| brand.join(n);

    println!("Windows (Tauri)");
    let tauri = r.join("windows/src-tauri/icons");
    save_ico(&b("icon-dark-rounded.svg"), &[16, 20, 24, 32, 40, 48, 64, 128, 256], &tauri.join("icon.ico"));
    for (s, n) in [(32, "32x32.png"), (128, "128x128.png"), (256, "128x128@2x.png"), (512, "icon.png")] {
        save_png(&b("icon-dark-rounded.svg"), s, &tauri.join(n));
    }
    save_png(&b("glyph-white.svg"), 64, &tauri.join("tray-active.png"));
    save_png(&b("glyph-muted.svg"), 64, &tauri.join("tray-idle.png"));
    // Icônes de l'installeur NSIS
    save_png(&b("icon-dark-rounded.svg"), 150, &tauri.join("installer-header.png"));

    println!("Web UI");
    let ui = r.join("windows/ui/assets");
    save_png(&b("icon-dark-rounded.svg"), 64, &ui.join("favicon.png"));
    for n in ["logo-white.svg", "logo-white-cerise.svg", "glyph-white.svg", "icon-dark-rounded.svg", "icon-light-rounded.svg"] {
        fs::create_dir_all(&ui).unwrap();
        fs::copy(b(n), ui.join(n)).unwrap();
    }

    println!("iOS");
    let appicon = r.join("ios/rLine/Resources/Assets.xcassets/AppIcon.appiconset");
    save_png(&b("icon-light.svg"), 1024, &appicon.join("AppIcon-light.png"));
    save_png(&b("icon-dark.svg"), 1024, &appicon.join("AppIcon-dark.png"));
    save_png(&b("icon-tinted.svg"), 1024, &appicon.join("AppIcon-tinted.png"));
    // Aperçus pour le README
    save_png(&b("icon-light-rounded.svg"), 256, &r.join("assets/preview/icon-light.png"));
    save_png(&b("icon-dark-rounded.svg"), 256, &r.join("assets/preview/icon-dark.png"));
    println!("ok");
}
