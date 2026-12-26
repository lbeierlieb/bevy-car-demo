//! The survey's aerial photos (DOP40, 40 cm, RGB): boiled down once per 1 km tile into a
//! small cached product (`tools/bake/cache/photo_<e>_<n>.bin`), which the bake reads
//! (`strips.rs` splits the fields by it, `ground.rs` tints the ground by it).
//!
//! Per tile: a grid of `CELL` cells (the terrain's), rows from north to south, each its
//! 5 × 5 pixels' mean colour without the shadow-dark ones (`DARK`; all of them if every
//! one is), how many were dark (shadows of trees and houses, forest's gaps: the bake
//! masks what stands up and the shadows next to it) and how rough it is (the pixels'
//! brightness's spread). A cached tile is kept while `VERSION` is the same (bumped with
//! any change to these rules or the file). Tiles are boiled on several threads. `bake
//! photo` draws a tile's boil-down, for tuning.

use std::io::Cursor;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use tiff::decoder::DecodingResult;

use crate::Error;
use crate::survey::Product;

/// Bumped with every change to the boil-down's rules or its file: the cached tiles are
/// boiled again.
const VERSION: u32 = 1;

/// A cell's side (m): the terrain's, 5 × 5 of the photo's pixels.
pub const CELL: f64 = 2.0;
/// A tile's side (m), its pixels and its cells along it.
pub const TILE: f64 = 1000.0;
const PIXELS: usize = 2500;
pub const SIDE: usize = 500;
const PER: usize = PIXELS / SIDE;

/// A pixel this dark (the mean of its R, G, B) is in shadow.
const DARK: u16 = 55;

/// One cell of a tile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// The mean colour of its pixels that aren't dark (sRGB).
    pub rgb: [u8; 3],
    /// How many of its `PER`² pixels are dark.
    pub dark: u8,
    /// The spread (standard deviation) of its pixels' brightness.
    pub rough: u8,
}

impl Cell {
    /// Whether it's mostly in shadow.
    pub fn shaded(self) -> bool {
        usize::from(self.dark) * 2 > PER * PER
    }
}

/// A tile's cells, `SIDE`², rows from north to south.
pub struct Photo {
    pub cells: Vec<Cell>,
}

/// Boils a tile's pixels (RGB, `PIXELS`², rows from north to south) down to its cells.
pub fn boil(rgb: &[u8]) -> Photo {
    let mut cells = Vec::with_capacity(SIDE * SIDE);
    for cy in 0..SIDE {
        for cx in 0..SIDE {
            let (mut all, mut bright, mut dark) = ([0u32; 3], [0u32; 3], 0u8);
            let (mut sum, mut squares) = (0.0f64, 0.0f64);
            for y in cy * PER..(cy + 1) * PER {
                for x in cx * PER..(cx + 1) * PER {
                    let p = &rgb[(y * PIXELS + x) * 3..][..3];
                    let lum = (u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2])) / 3;
                    for k in 0..3 {
                        all[k] += u32::from(p[k]);
                    }
                    if lum < DARK {
                        dark += 1;
                    } else {
                        for k in 0..3 {
                            bright[k] += u32::from(p[k]);
                        }
                    }
                    sum += f64::from(lum);
                    squares += f64::from(lum) * f64::from(lum);
                }
            }
            let n = (PER * PER) as u32;
            let lit = n - u32::from(dark);
            let rgb = if lit > 0 {
                bright.map(|v| ((v + lit / 2) / lit) as u8)
            } else {
                all.map(|v| ((v + n / 2) / n) as u8)
            };
            let mean = sum / f64::from(n);
            let spread = (squares / f64::from(n) - mean * mean).max(0.0).sqrt();
            cells.push(Cell {
                rgb,
                dark,
                rough: spread.round().min(255.0) as u8,
            });
        }
    }
    Photo { cells }
}

/// The photo's tile, its pixels as RGB, rows from north to south.
pub(crate) fn pixels(tile: (i64, i64)) -> Result<Vec<u8>, Error> {
    let what = format!("dop40 {}_{}", tile.0, tile.1);
    let bytes = Product::Dop40.tile(tile)?;
    let mut decoder = tiff::decoder::Decoder::new(Cursor::new(&bytes[..]))?;
    if decoder.dimensions()? != (PIXELS as u32, PIXELS as u32) {
        return Err(format!("{what}: expected {PIXELS}² pixels").into());
    }
    if decoder.colortype()? != tiff::ColorType::RGB(8) {
        return Err(format!("{what}: expected 8-bit RGB").into());
    }
    if let Ok(DecodingResult::U8(v)) = decoder.read_image()
        && v.len() == PIXELS * PIXELS * 3
    {
        return Ok(v);
    }
    // Some tiles' LZW chunks lack their end code, which the tiff crate refuses: such a
    // tile is read chunk by chunk, those decoded as far as they go (the rest grey).
    let mut decoder = tiff::decoder::Decoder::new(Cursor::new(&bytes[..]))?;
    let (cw, ch) = decoder.chunk_dimensions();
    let (cw, ch) = (cw as usize, ch as usize);
    let offsets = decoder.get_tag_u64_vec(tiff::tags::Tag::TileOffsets)?;
    let counts = decoder.get_tag_u64_vec(tiff::tags::Tag::TileByteCounts)?;
    let across = PIXELS.div_ceil(cw);
    let mut out = vec![128u8; PIXELS * PIXELS * 3];
    for (i, (&at, &count)) in offsets.iter().zip(&counts).enumerate() {
        let (dw, dh) = decoder.chunk_data_dimensions(i as u32);
        let (dw, dh) = (dw as usize, dh as usize);
        // Rows `stride` pixels long.
        let (rgb, stride) = match decoder.read_chunk(i as u32) {
            Ok(DecodingResult::U8(v)) => (v, dw),
            _ => {
                let raw = bytes
                    .get(at as usize..(at + count) as usize)
                    .ok_or_else(|| format!("{what}: chunk {i} past the file's end"))?;
                (lenient(raw, cw * ch * 3), cw)
            }
        };
        let (x0, y0) = ((i % across) * cw, (i / across) * ch);
        for y in 0..dh {
            for x in 0..dw {
                if let Some(p) = rgb.get((y * stride + x) * 3..(y * stride + x) * 3 + 3) {
                    out[((y0 + y) * PIXELS + x0 + x) * 3..][..3].copy_from_slice(p);
                }
            }
        }
    }
    Ok(out)
}

/// The near infrared of the photo's tile (`Product::Cir40`'s first channel), a byte per
/// pixel as `pixels` lies.
pub(crate) fn infrared(tile: (i64, i64)) -> Result<Vec<u8>, Error> {
    let what = format!("cir40 {}_{}", tile.0, tile.1);
    let bytes = Product::Cir40.tile(tile)?;
    let mut decoder = tiff::decoder::Decoder::new(Cursor::new(&bytes[..]))?;
    if decoder.dimensions()? != (PIXELS as u32, PIXELS as u32) {
        return Err(format!("{what}: expected {PIXELS}² pixels").into());
    }
    let channels = match decoder.colortype()? {
        tiff::ColorType::RGB(8) => 3,
        tiff::ColorType::RGBA(8) => 4,
        other => return Err(format!("{what}: {other:?}, expected 8-bit RGB(A)").into()),
    };
    match decoder.read_image()? {
        DecodingResult::U8(v) if v.len() == PIXELS * PIXELS * channels => {
            Ok(v.iter().step_by(channels).copied().collect())
        }
        _ => Err(format!("{what}: not its pixels").into()),
    }
}

/// An LZW chunk of `count` bytes decoded as far as it goes (cut there).
fn lenient(raw: &[u8], count: usize) -> Vec<u8> {
    let mut decoder = weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8);
    let mut bytes = vec![0u8; count];
    let (mut read, mut written) = (0, 0);
    while read < raw.len() && written < bytes.len() {
        let result = decoder.decode_bytes(&raw[read..], &mut bytes[written..]);
        read += result.consumed_in;
        written += result.consumed_out;
        if result.status.is_err() || result.consumed_in + result.consumed_out == 0 {
            break;
        }
    }
    bytes.truncate(written);
    bytes
}

/// A tile's cells as cached (each field of every cell in turn), deflated.
fn encode(photo: &Photo) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + photo.cells.len() * 5);
    out.extend(b"DOP4");
    out.extend(VERSION.to_le_bytes());
    for field in 0..5 {
        out.extend(photo.cells.iter().map(|c| match field {
            0..3 => c.rgb[field],
            3 => c.dark,
            _ => c.rough,
        }));
    }
    miniz_oxide::deflate::compress_to_vec(&out, 6)
}

/// A cached tile's cells, if it's of this version.
fn decode(file: &[u8]) -> Option<Photo> {
    let raw = miniz_oxide::inflate::decompress_to_vec(file).ok()?;
    let n = SIDE * SIDE;
    if raw.len() != 8 + 5 * n || &raw[..4] != b"DOP4" || raw[4..8] != VERSION.to_le_bytes() {
        return None;
    }
    let field = |k: usize| &raw[8 + k * n..8 + (k + 1) * n];
    let (r, g, b, dark, rough) = (field(0), field(1), field(2), field(3), field(4));
    Some(Photo {
        cells: (0..n)
            .map(|i| Cell {
                rgb: [r[i], g[i], b[i]],
                dark: dark[i],
                rough: rough[i],
            })
            .collect(),
    })
}

/// One tile's cells: from the cache while its version is the same, else boiled down.
fn one(tile: (i64, i64), boiled: &AtomicUsize) -> Result<Photo, Error> {
    let path = std::path::Path::new(crate::CACHE).join(format!("photo_{}_{}.bin", tile.0, tile.1));
    if let Some(photo) = std::fs::read(&path).ok().and_then(|f| decode(&f)) {
        return Ok(photo);
    }
    let photo = boil(&pixels(tile)?);
    std::fs::create_dir_all(crate::CACHE)?;
    std::fs::write(&path, encode(&photo))?;
    boiled.fetch_add(1, Ordering::Relaxed);
    Ok(photo)
}

/// The photo of these tiles (`(e, n)` in km), each from the cache or boiled down now, on
/// several threads; `each` gets them in the order given.
pub fn photos(tiles: &[(i64, i64)], mut each: impl FnMut((i64, i64), &Photo)) -> Result<(), Error> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let next = AtomicUsize::new(0);
    let boiled = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Result<Photo, String>>>> =
        Mutex::new((0..tiles.len()).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&tile) = tiles.get(k) else { break };
                    let result = one(tile, &boiled).map_err(|e| e.to_string());
                    results.lock().unwrap()[k] = Some(result);
                }
            });
        }
    });
    eprintln!(
        "photo: {} tiles, {} boiled down now",
        tiles.len(),
        boiled.load(Ordering::Relaxed)
    );
    for (k, result) in results.into_inner().unwrap().into_iter().enumerate() {
        each(tiles[k], &result.expect("every tile is done")?);
    }
    Ok(())
}

/// `bake photo <e>_<n> <out.png>`: a tile's boil-down as a picture, its cells' colours
/// on the left, the shaded ones in red and their roughness in grey on the right.
pub fn picture(tile: &str, out: &str) -> Result<(), Error> {
    let (e, n) = tile
        .split_once('_')
        .and_then(|(e, n)| Some((e.parse::<i64>().ok()?, n.parse::<i64>().ok()?)))
        .ok_or("a tile is <east km>_<north km>")?;
    let photo = one((e, n), &AtomicUsize::new(0))?;
    let width = 2 * SIDE;
    let mut rgb = vec![0u8; width * SIDE * 3];
    for (i, cell) in photo.cells.iter().enumerate() {
        let (x, y) = (i % SIDE, i / SIDE);
        rgb[(y * width + x) * 3..][..3].copy_from_slice(&cell.rgb);
        let v = cell.rough.saturating_mul(4);
        let right = if cell.shaded() {
            [255, 0, 0]
        } else {
            [v, v, v]
        };
        rgb[(y * width + SIDE + x) * 3..][..3].copy_from_slice(&right);
    }
    crate::canopy::png(out, width, SIDE, &rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_leave_out_dark_pixels_and_round_trip() {
        // A tile of light green, with a dark pixel in the first cell and a cell all dark.
        let mut rgb: Vec<u8> = [100, 160, 60].repeat(PIXELS * PIXELS);
        rgb[..3].copy_from_slice(&[10, 10, 10]);
        for y in 0..PER {
            for x in PER..2 * PER {
                rgb[(y * PIXELS + x) * 3..][..3].copy_from_slice(&[20, 30, 40]);
            }
        }
        let photo = boil(&rgb);
        assert_eq!(photo.cells.len(), SIDE * SIDE);
        let first = photo.cells[0];
        assert_eq!((first.rgb, first.dark), ([100, 160, 60], 1));
        assert!(first.rough > 0 && !first.shaded());
        let dark = photo.cells[1];
        assert_eq!((dark.rgb, dark.dark, dark.rough), ([20, 30, 40], 25, 0));
        assert!(dark.shaded());
        assert_eq!(photo.cells[2].rough, 0);
        let back = decode(&encode(&photo)).expect("it decodes");
        assert!(back.cells == photo.cells);
        assert!(decode(b"rubbish").is_none());
    }
}
