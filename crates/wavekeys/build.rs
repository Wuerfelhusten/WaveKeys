// Copyright (c) Modding Forge

//! Compiles the Slint UI and renders the application icon from its SVG:
//! a multi-size `.ico` embedded as Windows resource, RGBA pixels for the tray
//! and premultiplied BGRA pixels for the Direct2D overlay.

use resvg::{tiny_skia::Pixmap, usvg};
use std::{env, fs, path::PathBuf};

const ICON_SVG: &str = "assets/waveinput.svg";
const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
/// Size of the tray icon pixels (`tray-icon.rgba`).
const TRAY_SIZE: u32 = 64;
/// Size of the overlay icon pixels (`overlay-icon.bgra`).
const OVERLAY_SIZE: u32 = 128;

fn main() {
    slint_build::compile_with_config(
        "ui/settings.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent".to_owned()),
    )
    .expect("compile Slint UI");

    println!("cargo:rerun-if-changed={ICON_SVG}");
    println!("cargo:rerun-if-changed=wavekeys.manifest");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    let svg = fs::read(ICON_SVG).expect("read icon SVG");
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default(), &usvg::Resolvers::default())
        .expect("parse icon SVG");

    let ico: Vec<_> = ICO_SIZES
        .iter()
        .map(|&size| (size, render(&tree, size).encode_png().expect("encode PNG")))
        .collect();
    let ico_path = out_dir.join("wavekeys.ico");
    fs::write(&ico_path, encode_ico(&ico)).expect("write ICO");

    let tray = render(&tree, TRAY_SIZE);
    fs::write(out_dir.join("tray-icon.rgba"), unpremultiply(tray.data())).expect("write tray icon");
    let overlay = render(&tree, OVERLAY_SIZE);
    fs::write(
        out_dir.join("overlay-icon.bgra"),
        rgba_to_bgra(overlay.data()),
    )
    .expect("write overlay icon");

    if env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon(ico_path.to_str().expect("ICO path is UTF-8"))
            .set_manifest_file("wavekeys.manifest");
        resource.compile().expect("embed Windows resources");
    }
}

/// Renders the icon at `size`×`size` pixels (premultiplied RGBA).
fn render(tree: &usvg::Tree, size: u32) -> Pixmap {
    let mut pixmap = Pixmap::new(size, size).expect("valid icon size");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
}

fn unpremultiply(pixels: &[u8]) -> Vec<u8> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let alpha = u16::from(pixel[3]);
            if alpha == 0 {
                return [0; 4];
            }
            let channel = |value: u8| ((u16::from(value) * 255) / alpha).min(255) as u8;
            [
                channel(pixel[0]),
                channel(pixel[1]),
                channel(pixel[2]),
                pixel[3],
            ]
        })
        .collect()
}

fn rgba_to_bgra(pixels: &[u8]) -> Vec<u8> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
        .collect()
}

/// Packs PNG images into an `.ico` container.
fn encode_ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let header_size = 6 + images.len() * 16;
    let mut output = Vec::new();
    output.extend_from_slice(&0u16.to_le_bytes());
    output.extend_from_slice(&1u16.to_le_bytes());
    output.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = header_size as u32;
    for (size, png) in images {
        // A dimension of 0 means 256 pixels.
        let dimension = if *size >= 256 { 0 } else { *size as u8 };
        output.extend_from_slice(&[dimension, dimension, 0, 0]);
        output.extend_from_slice(&1u16.to_le_bytes());
        output.extend_from_slice(&32u16.to_le_bytes());
        output.extend_from_slice(&(png.len() as u32).to_le_bytes());
        output.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in images {
        output.extend_from_slice(png);
    }
    output
}
