//! Tools for a texture pack (`killer_assets::texture_pack`): higher-resolution replacements for the client's
//! textures, made from the user's own client. `export` writes the originals as PNG, any upscaler takes them from
//! there, and `build` turns the upscaled PNGs into the DDS files the client loads.
use crate::assets_cmd::client_dir;
use clap::{Args as ClapArgs, Subcommand};
use killer_assets::client::Client;
use killer_assets::options::ClientOptions;
use killer_assets::scene::{Neighbours, build_scene_with};
use killer_assets::texture_pack::{EXTENSION, file_stem};
use killer_assets::textures::{TextureData, TextureFormatKind, dds_bytes, dds_texture_data, write_png};
use std::collections::BTreeSet;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use ue2_package::{ObjectRef, Package};

const MIN_BLOCK: u32 = 4;

#[derive(ClapArgs)]
pub struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Write the client's textures as PNG files, named so `build` can turn their upscaled versions into a pack.
    Export(ExportArgs),
    /// Turn a folder of (upscaled) PNG files into the DDS files of a texture pack.
    Build(BuildArgs),
    /// Rewrite a pack's textures without the levels above `--scale` times the client's own size: a 4x pack becomes
    /// a 2x one in place, from the mips it already has. Textures the client does not have are left as they are.
    Shrink(ShrinkArgs),
}

#[derive(ClapArgs)]
struct ShrinkArgs {
    /// Folder of the texture pack, rewritten in place.
    pack: PathBuf,
    #[arg(long)]
    client: Option<PathBuf>,
    /// The largest enlargement kept, against the client's own size of each texture.
    #[arg(long, default_value_t = 2)]
    scale: u32,
    /// Only count what would be freed.
    #[arg(long)]
    dry_run: bool,
}

#[derive(ClapArgs)]
struct ExportArgs {
    /// Folder the PNG files go to.
    out: PathBuf,
    #[arg(long)]
    client: Option<PathBuf>,
    /// Export every texture the scene of this map tile draws (repeatable), e.g. 21_19.
    #[arg(long)]
    tile: Vec<String>,
    /// Export every texture of this texture package (repeatable), e.g. T_Elven or MFighter.
    #[arg(long)]
    package: Vec<String>,
    /// Leave out textures wider or taller than this: upscaled, they would be too large to be worth it.
    #[arg(long, default_value_t = 1024)]
    max_size: u32,
    /// Leave out textures narrower and shorter than this.
    #[arg(long, default_value_t = 16)]
    min_size: u32,
}

#[derive(ClapArgs)]
struct BuildArgs {
    /// Folder of PNG files named as `export` named them.
    input: PathBuf,
    /// Folder of the texture pack.
    pack: PathBuf,
    /// Halve textures until neither side is larger than this.
    #[arg(long, default_value_t = 2048)]
    max_size: u32,
}

pub fn run(args: Args) -> Result<(), Box<dyn Error>> {
    match args.command {
        Command::Export(args) => export(args),
        Command::Build(args) => build(args),
        Command::Shrink(args) => shrink(args),
    }
}

/// The client's own size of a texture: its first level, or the size its material gives it.
fn original_size(client: &mut Client, path: &str) -> Option<u32> {
    let catalog = client.catalog();
    if let Some(mip) = catalog.texture_raw(path).and_then(|raw| raw.mips.into_iter().next()) {
        return Some(mip.width.max(mip.height));
    }
    catalog.texture_size(path).map(|[width, height]| width.max(height) as u32)
}

/// The largest side a pack texture keeps: `scale` times the client's own, never below one DXT block.
fn shrink_limit(original: u32, scale: u32) -> u32 {
    original.saturating_mul(scale.max(1)).max(MIN_BLOCK)
}

fn shrink(args: ShrinkArgs) -> Result<(), Box<dyn Error>> {
    let mut client = Client::open(&client_dir(args.client))?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(&args.pack)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION)))
        .collect();
    // Sorted by name, the files of one package come together and the catalog reads each package once.
    files.sort();
    let (mut shrunk, mut kept, mut unknown, mut failed) = (0usize, 0usize, 0usize, 0usize);
    let (mut before, mut after) = (0u64, 0u64);
    for (index, file) in files.iter().enumerate() {
        if index % 2000 == 0 {
            println!("{index}/{}", files.len());
        }
        let Some(stem) = file.file_stem().and_then(|stem| stem.to_str()) else { continue };
        let Some(original) = original_size(&mut client, stem) else {
            unknown += 1;
            continue;
        };
        let result = std::fs::read(file).map_err(|error| error.to_string()).and_then(|bytes| {
            let data = dds_texture_data(&bytes)?;
            let limit = shrink_limit(original, args.scale);
            if data.width.max(data.height) <= limit {
                return Ok(None);
            }
            let smaller = dds_bytes(&killer_assets::texture_pack::within(data, limit));
            Ok(Some((bytes.len() as u64, smaller)))
        });
        match result {
            Ok(None) => kept += 1,
            Ok(Some((old, smaller))) => {
                before += old;
                after += smaller.len() as u64;
                if !args.dry_run {
                    let temporary = file.with_extension("dds.tmp");
                    if let Err(error) = std::fs::write(&temporary, &smaller).and_then(|()| std::fs::rename(&temporary, file)) {
                        eprintln!("{}: {error}", file.display());
                        failed += 1;
                        continue;
                    }
                }
                shrunk += 1;
            }
            Err(error) => {
                eprintln!("{}: {error}", file.display());
                failed += 1;
            }
        }
    }
    const GB: f64 = (1u64 << 30) as f64;
    println!(
        "{} {shrunk} textures: {:.2} GB -> {:.2} GB, {:.2} GB freed; {kept} already within {}x, {unknown} not in the client, {failed} failed",
        if args.dry_run { "would shrink" } else { "shrank" },
        before as f64 / GB,
        after as f64 / GB,
        (before - after) as f64 / GB,
        args.scale,
    );
    Ok(())
}

fn package_file(root: &Path, name: &str) -> Option<PathBuf> {
    let wanted = format!("{}.utx", name.to_lowercase());
    std::fs::read_dir(root).ok()?.flatten().filter(|entry| entry.path().is_dir()).find_map(|folder| {
        std::fs::read_dir(folder.path()).ok()?.flatten().map(|entry| entry.path()).find(|path| {
            path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.to_lowercase() == wanted)
        })
    })
}

fn package_textures(file: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let raw = std::fs::read(file)?;
    let bytes = l2_crypto::decrypt(&raw, file).map_err(|error| format!("{error:?}"))?;
    let package = Package::parse(&bytes).map_err(|error| format!("{error:?}"))?;
    let name = file.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
    Ok(package
        .exports()
        .iter()
        .enumerate()
        .filter(|(_, export)| package.class_name(export).eq_ignore_ascii_case("Texture"))
        .map(|(index, _)| format!("{name}.{}", package.object_path(ObjectRef::Export(index))))
        .collect())
}

fn export(args: ExportArgs) -> Result<(), Box<dyn Error>> {
    if args.tile.is_empty() && args.package.is_empty() {
        return Err("nothing to export: give --tile and/or --package".into());
    }
    let root = client_dir(args.client);
    let mut client = Client::open(&root)?;
    let mut paths = BTreeSet::new();
    for tile in &args.tile {
        let loaded = client.load_level(tile)?;
        let options = ClientOptions::load(&mut client).unwrap_or_default();
        let scene = build_scene_with(&mut client, &loaded.level, &options, Neighbours::default());
        let before = paths.len();
        let materials = scene.draws.iter().map(|draw| &draw.material).chain(scene.sky_bodies.iter().map(|body| &body.material));
        for material in materials {
            paths.extend(material.texture_paths().into_iter().map(str::to_lowercase));
        }
        paths.extend(scene.flares.iter().map(|flare| flare.texture.to_lowercase()));
        println!("{tile}: {} textures", paths.len() - before);
    }
    for package in &args.package {
        let file = package_file(&root, package).ok_or_else(|| format!("package {package}.utx not found under {}", root.display()))?;
        let found = package_textures(&file)?;
        println!("{package}: {} textures", found.len());
        paths.extend(found.into_iter().map(|path| path.to_lowercase()));
    }
    std::fs::create_dir_all(&args.out)?;
    let (mut written, mut skipped) = (0, 0);
    for path in paths.iter().filter(|path| !path.is_empty()) {
        let plain = client.catalog().object_class(path).is_some_and(|class| class.eq_ignore_ascii_case("Texture"));
        let image = plain.then(|| client.catalog().texture(path)).flatten();
        match image {
            Some(image) if image.width.max(image.height) <= args.max_size && image.width.max(image.height) >= args.min_size => {
                write_png(&args.out.join(format!("{}.png", file_stem(path))), image.width, image.height, &image.rgba)?;
                written += 1;
            }
            _ => skipped += 1,
        }
    }
    println!("{written} PNG files in {} ({skipped} left out: procedural, missing or outside the size limits)", args.out.display());
    Ok(())
}

fn read_png(path: &Path) -> Result<(u32, u32, Vec<u8>), Box<dyn Error>> {
    let mut decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or("PNG too large")?];
    let info = reader.next_frame(&mut buffer)?;
    buffer.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => buffer.iter().flat_map(|v| [*v, *v, *v, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buffer.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Indexed => return Err("indexed PNG left unexpanded".into()),
    };
    Ok((info.width, info.height, rgba))
}

/// The next mip: each texel the mean of a 2x2 block (or of what is left of it on an odd side), with the colours
/// weighted by their alpha so that transparent texels do not bleed in.
fn halve(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let (w, h) = ((width / 2).max(1), (height / 2).max(1));
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut color = [0u32; 3];
            let mut plain = [0u32; 3];
            let (mut alpha, mut count) = (0u32, 0u32);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = ((x * 2 + dx).min(width - 1), (y * 2 + dy).min(height - 1));
                let at = ((sy * width + sx) * 4) as usize;
                let a = u32::from(rgba[at + 3]);
                for channel in 0..3 {
                    color[channel] += u32::from(rgba[at + channel]) * a;
                    plain[channel] += u32::from(rgba[at + channel]);
                }
                alpha += a;
                count += 1;
            }
            for channel in 0..3 {
                let weighted = (color[channel] + alpha / 2).checked_div(alpha);
                out.push(weighted.unwrap_or((plain[channel] + count / 2) / count) as u8);
            }
            out.push(((alpha + count / 2) / count) as u8);
        }
    }
    (w, h, out)
}

/// The DDS texture of an RGBA image: DXT1 when it is opaque, DXT5 otherwise, with mips down to one block.
fn compress(mut width: u32, mut height: u32, mut rgba: Vec<u8>, max_size: u32) -> Result<TextureData, String> {
    while width.max(height) > max_size.max(MIN_BLOCK) {
        (width, height, rgba) = halve(width, height, &rgba);
    }
    if width < MIN_BLOCK || height < MIN_BLOCK || !width.is_multiple_of(MIN_BLOCK) || !height.is_multiple_of(MIN_BLOCK) {
        return Err(format!("{width}x{height}: both sides must be multiples of {MIN_BLOCK}"));
    }
    let opaque = rgba.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255);
    let (kind, format) = if opaque { (TextureFormatKind::Bc1, texpresso::Format::Bc1) } else { (TextureFormatKind::Bc3, texpresso::Format::Bc3) };
    let mut mips = Vec::new();
    let (mut w, mut h, mut level) = (width, height, rgba);
    loop {
        let mut block = vec![0u8; format.compressed_size(w as usize, h as usize)];
        format.compress(&level, w as usize, h as usize, texpresso::Params::default(), &mut block);
        mips.push(block);
        if w / 2 < MIN_BLOCK || h / 2 < MIN_BLOCK {
            break;
        }
        (w, h, level) = halve(w, h, &level);
    }
    Ok(TextureData { width, height, format: kind, mips })
}

fn build(args: BuildArgs) -> Result<(), Box<dyn Error>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(&args.input)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png")))
        .collect();
    files.sort();
    std::fs::create_dir_all(&args.pack)?;
    let (next, done, failed) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = read_png(file).map_err(|error| error.to_string()).and_then(|(width, height, rgba)| {
                        let data = compress(width, height, rgba, args.max_size)?;
                        let stem = file.file_stem().and_then(|stem| stem.to_str()).ok_or("file name is not UTF-8")?;
                        std::fs::write(args.pack.join(format!("{}.{EXTENSION}", file_stem(stem))), dds_bytes(&data)).map_err(|error| error.to_string())
                    });
                    match result {
                        Ok(()) => done.fetch_add(1, Ordering::Relaxed),
                        Err(error) => {
                            eprintln!("{}: {error}", file.display());
                            failed.fetch_add(1, Ordering::Relaxed)
                        }
                    };
                }
            });
        }
    });
    println!("{} textures in {} ({} failed)", done.into_inner(), args.pack.display(), failed.into_inner());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_keeps_scale_times_the_client_size() {
        assert_eq!(shrink_limit(256, 2), 512);
        assert_eq!(shrink_limit(512, 2), 1024);
        assert_eq!(shrink_limit(1, 2), MIN_BLOCK);
        assert_eq!(shrink_limit(256, 0), 256);
    }

    #[test]
    fn halving_weights_colours_by_alpha_and_handles_odd_sides() {
        // One opaque red texel beside three transparent green ones: the colour stays red, the alpha drops to a quarter.
        let rgba = [[255, 0, 0, 255], [0, 255, 0, 0], [0, 255, 0, 0], [0, 255, 0, 0]].concat();
        assert_eq!(halve(2, 2, &rgba), (1, 1, vec![255, 0, 0, 64]));
        // Nothing opaque: the plain mean, so the colour under a cutout stays what it was.
        assert_eq!(halve(2, 1, &[10, 20, 30, 0, 30, 40, 50, 0]), (1, 1, vec![20, 30, 40, 0]));
        assert_eq!(halve(1, 1, &[1, 2, 3, 4]), (1, 1, vec![1, 2, 3, 4]));
        let (w, h, out) = halve(3, 2, &[9u8, 9, 9, 255].repeat(6));
        assert_eq!((w, h, out), (1, 1, vec![9, 9, 9, 255]));
    }

    #[test]
    fn an_opaque_image_becomes_dxt1_and_one_with_alpha_dxt5_with_mips_down_to_a_block() {
        let opaque = compress(16, 8, [200u8, 100, 50, 255].repeat(16 * 8), 2048).unwrap();
        assert_eq!((opaque.width, opaque.height, opaque.format, opaque.mips.len()), (16, 8, TextureFormatKind::Bc1, 2));
        assert_eq!(opaque.mips.iter().map(Vec::len).collect::<Vec<_>>(), [64, 16]);
        let cutout = compress(8, 8, [200u8, 100, 50, 0].repeat(8 * 8), 2048).unwrap();
        assert_eq!((cutout.format, cutout.mips.iter().map(Vec::len).collect::<Vec<_>>()), (TextureFormatKind::Bc3, vec![64, 16]));
        assert_eq!(dds_texture_data(&dds_bytes(&cutout)).unwrap(), cutout);
        // Larger than the limit: halved first. Sides that are not whole blocks are refused.
        let limited = compress(32, 32, [1u8, 2, 3, 255].repeat(32 * 32), 8).unwrap();
        assert_eq!((limited.width, limited.height), (8, 8));
        assert!(compress(6, 8, vec![0; 6 * 8 * 4], 2048).is_err());
    }
}
