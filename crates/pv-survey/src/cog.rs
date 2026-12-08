//! Minimal reader of the cloud-optimised GeoTIFFs of swisstopo's rasters: one band of
//! `f32`, tiled, uncompressed or LZW, horizontal or floating-point predictor, georeferenced
//! by a tie point and a pixel scale (LV95). Only the first image (full resolution) is read,
//! one tile at a time, so a caller can fetch just the byte ranges it needs.

use crate::SurveyError;

/// Layout of the first image of a GeoTIFF.
#[derive(Debug, Clone, PartialEq)]
pub struct Cog {
    little: bool,
    pub width: usize,
    pub height: usize,
    pub tile_w: usize,
    pub tile_h: usize,
    compression: u16,
    predictor: u16,
    offsets: Vec<u64>,
    counts: Vec<u64>,
    /// Coordinates of the north-west corner of the image [m].
    pub west: f64,
    pub north: f64,
    /// Pixel size east and south [m].
    pub pixel_x: f64,
    pub pixel_y: f64,
    pub nodata: Option<f32>,
}

const SHORT: u16 = 3;
const LONG: u16 = 4;
const DOUBLE: u16 = 12;
const ASCII: u16 = 2;

struct Reader<'a> {
    b: &'a [u8],
    little: bool,
}

impl Reader<'_> {
    fn bytes<const N: usize>(&self, at: usize) -> Result<[u8; N], SurveyError> {
        let end = at.checked_add(N).ok_or(SurveyError::Format("offset"))?;
        let s = self.b.get(at..end).ok_or(SurveyError::Truncated(end))?;
        let mut a = [0u8; N];
        a.copy_from_slice(s);
        if !self.little {
            a.reverse();
        }
        Ok(a)
    }
    fn u16(&self, at: usize) -> Result<u16, SurveyError> {
        Ok(u16::from_le_bytes(self.bytes::<2>(at)?))
    }
    fn u32(&self, at: usize) -> Result<u32, SurveyError> {
        Ok(u32::from_le_bytes(self.bytes::<4>(at)?))
    }
    fn f64(&self, at: usize) -> Result<f64, SurveyError> {
        Ok(f64::from_le_bytes(self.bytes::<8>(at)?))
    }
}

/// One IFD entry: type, count and where its values start.
struct Entry {
    kind: u16,
    count: usize,
    at: usize,
}

impl Entry {
    fn numbers(&self, r: &Reader<'_>) -> Result<Vec<f64>, SurveyError> {
        (0..self.count)
            .map(|i| match self.kind {
                SHORT => r.u16(self.at + 2 * i).map(f64::from),
                LONG => r.u32(self.at + 4 * i).map(f64::from),
                DOUBLE => r.f64(self.at + 8 * i),
                _ => Err(SurveyError::Format("tag type")),
            })
            .collect()
    }
    fn number(&self, r: &Reader<'_>) -> Result<f64, SurveyError> {
        self.numbers(r)?
            .first()
            .copied()
            .ok_or(SurveyError::Format("empty tag"))
    }
    fn text(&self, r: &Reader<'_>) -> Result<String, SurveyError> {
        let s =
            r.b.get(self.at..self.at + self.count)
                .ok_or(SurveyError::Truncated(self.at + self.count))?;
        Ok(String::from_utf8_lossy(s).trim_end_matches('\0').to_owned())
    }
}

impl Cog {
    /// Reads the layout from the start of the file. [`SurveyError::Truncated`] gives how many
    /// bytes are needed when `head` is too short.
    ///
    /// # Errors
    /// [`SurveyError::Format`] for a file this reader does not handle.
    pub fn parse(head: &[u8]) -> Result<Self, SurveyError> {
        let little = match head.get(..2) {
            Some(b"II") => true,
            Some(b"MM") => false,
            Some(_) => return Err(SurveyError::Format("not a TIFF")),
            None => return Err(SurveyError::Truncated(8)),
        };
        let r = Reader { b: head, little };
        if r.u16(2)? != 42 {
            return Err(SurveyError::Format("not a classic TIFF"));
        }
        let ifd = r.u32(4)? as usize;
        let n = r.u16(ifd)? as usize;
        let mut tags = std::collections::HashMap::new();
        for i in 0..n {
            let e = ifd + 2 + 12 * i;
            let tag = r.u16(e)?;
            let kind = r.u16(e + 2)?;
            let count = r.u32(e + 4)? as usize;
            let size = match kind {
                SHORT => 2,
                LONG => 4,
                DOUBLE => 8,
                _ => 1,
            } * count;
            let at = if size <= 4 {
                e + 8
            } else {
                r.u32(e + 8)? as usize
            };
            tags.insert(tag, Entry { kind, count, at });
        }
        let get = |t: u16| tags.get(&t).ok_or(SurveyError::Format("missing tag"));
        let int = |t: u16| -> Result<usize, SurveyError> { Ok(get(t)?.number(&r)? as usize) };
        let opt = |t: u16, d: usize| tags.get(&t).map_or(Ok(d), |e| Ok(e.number(&r)? as usize));
        if opt(258, 1)? != 32 || opt(339, 1)? != 3 || opt(277, 1)? != 1 {
            return Err(SurveyError::Format("not one band of f32"));
        }
        let compression = opt(259, 1)? as u16;
        let predictor = opt(317, 1)? as u16;
        if !matches!(compression, 1 | 5) || !matches!(predictor, 1..=3) {
            return Err(SurveyError::Format("compression"));
        }
        let to_u64 = |v: Vec<f64>| v.into_iter().map(|x| x as u64).collect::<Vec<_>>();
        let offsets = to_u64(get(324)?.numbers(&r)?);
        let counts = to_u64(get(325)?.numbers(&r)?);
        let scale = get(33550)?.numbers(&r)?;
        let tie = get(33922)?.numbers(&r)?;
        if scale.len() < 2 || tie.len() < 6 {
            return Err(SurveyError::Format("georeference"));
        }
        let nodata = tags
            .get(&42113)
            .filter(|e| e.kind == ASCII)
            .map(|e| e.text(&r))
            .transpose()?
            .and_then(|s| s.trim().parse::<f32>().ok());
        let cog = Self {
            little,
            width: int(256)?,
            height: int(257)?,
            tile_w: int(322)?,
            tile_h: int(323)?,
            compression,
            predictor,
            offsets,
            counts,
            west: tie[3] - tie[0] * scale[0],
            north: tie[4] + tie[1] * scale[1],
            pixel_x: scale[0],
            pixel_y: scale[1],
            nodata,
        };
        if cog.tile_w == 0
            || cog.tile_h == 0
            || cog.offsets.len() != cog.tiles_across() * cog.tiles_down()
            || cog.counts.len() != cog.offsets.len()
        {
            return Err(SurveyError::Format("tiles"));
        }
        Ok(cog)
    }

    #[must_use]
    pub fn tiles_across(&self) -> usize {
        self.width.div_ceil(self.tile_w)
    }

    #[must_use]
    pub fn tiles_down(&self) -> usize {
        self.height.div_ceil(self.tile_h)
    }

    /// Byte range `[start, end)` of tile `index` in the file.
    #[must_use]
    pub fn tile_range(&self, index: usize) -> (u64, u64) {
        (
            self.offsets[index],
            self.offsets[index] + self.counts[index],
        )
    }

    /// Indices of the tiles holding pixels of the box `[west, east] × [south, north]`.
    #[must_use]
    pub fn tiles_in(&self, west: f64, south: f64, east: f64, north: f64) -> Vec<usize> {
        let col = |x: f64| ((x - self.west) / self.pixel_x).floor();
        let row = |y: f64| ((self.north - y) / self.pixel_y).floor();
        let clamp = |v: f64, n: usize| v.clamp(0.0, (n - 1) as f64) as usize;
        if col(east) < 0.0
            || row(south) < 0.0
            || col(west) >= self.width as f64
            || row(north) >= self.height as f64
        {
            return Vec::new();
        }
        let (c0, c1) = (
            clamp(col(west), self.width) / self.tile_w,
            clamp(col(east), self.width) / self.tile_w,
        );
        let (r0, r1) = (
            clamp(row(north), self.height) / self.tile_h,
            clamp(row(south), self.height) / self.tile_h,
        );
        (r0..=r1)
            .flat_map(|r| (c0..=c1).map(move |c| (r, c)))
            .map(|(r, c)| r * self.tiles_across() + c)
            .collect()
    }

    /// The values of tile `index` (`tile_w × tile_h`, row by row; NaN for no data) from its
    /// bytes.
    ///
    /// # Errors
    /// [`SurveyError::Format`] when the data does not decode to a full tile.
    pub fn decode_tile(&self, bytes: &[u8]) -> Result<Vec<f32>, SurveyError> {
        let n = self.tile_w * self.tile_h;
        let mut raw = match self.compression {
            5 => weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
                .decode(bytes)
                .map_err(|_| SurveyError::Format("LZW"))?,
            _ => bytes.to_vec(),
        };
        if raw.len() < 4 * n {
            return Err(SurveyError::Format("short tile"));
        }
        raw.truncate(4 * n);
        let w = self.tile_w;
        let word = |b: &[u8]| -> [u8; 4] {
            let mut a = [b[0], b[1], b[2], b[3]];
            if !self.little {
                a.reverse();
            }
            a
        };
        let mut v: Vec<f32> = match self.predictor {
            // Horizontal differencing of the 32-bit words.
            2 => {
                let mut ints: Vec<u32> = raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| u32::from_le_bytes(word(b)))
                    .collect();
                for row in ints.chunks_exact_mut(w) {
                    for i in 1..w {
                        row[i] = row[i].wrapping_add(row[i - 1]);
                    }
                }
                ints.into_iter().map(f32::from_bits).collect()
            }
            // Floating point: byte differencing, then the bytes of a row are stored most
            // significant first, plane by plane.
            3 => {
                let mut out = Vec::with_capacity(n);
                for row in raw.chunks_exact_mut(4 * w) {
                    for i in 1..row.len() {
                        row[i] = row[i].wrapping_add(row[i - 1]);
                    }
                    for i in 0..w {
                        let be = [row[i], row[w + i], row[2 * w + i], row[3 * w + i]];
                        out.push(f32::from_be_bytes(be));
                    }
                }
                out
            }
            _ => raw
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(word(b)))
                .collect(),
        };
        if let Some(nd) = self.nodata {
            for x in &mut v {
                if (*x - nd).abs() <= f32::EPSILON * nd.abs().max(1.0) {
                    *x = f32::NAN;
                }
            }
        }
        Ok(v)
    }

    /// Writes tile `index`'s `values` into `grid` where they fall (nearest pixel centre).
    pub fn paint(&self, index: usize, values: &[f32], grid: &mut Grid) {
        let across = self.tiles_across();
        let (tr, tc) = (index / across, index % across);
        for r in 0..grid.rows {
            let y = grid.north - (r as f64 + 0.5) * grid.cell;
            let pr = ((self.north - y) / self.pixel_y).floor();
            if pr < 0.0 {
                continue;
            }
            let pr = pr as usize;
            if pr / self.tile_h != tr || pr >= self.height {
                continue;
            }
            for c in 0..grid.cols {
                let x = grid.west + (c as f64 + 0.5) * grid.cell;
                let pc = ((x - self.west) / self.pixel_x).floor();
                if pc < 0.0 {
                    continue;
                }
                let pc = pc as usize;
                if pc / self.tile_w != tc || pc >= self.width {
                    continue;
                }
                let v = values[(pr % self.tile_h) * self.tile_w + pc % self.tile_w];
                if v.is_finite() {
                    grid.alt[r * grid.cols + c] = v;
                }
            }
        }
    }
}

/// A regular grid of altitudes [m] (NaN where unknown), rows from north to south.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub west: f64,
    pub north: f64,
    pub cell: f64,
    pub cols: usize,
    pub rows: usize,
    pub alt: Vec<f32>,
}

impl Grid {
    /// An empty grid of `cell` covering `[west, east] × [south, north]`.
    #[must_use]
    pub fn new(west: f64, south: f64, east: f64, north: f64, cell: f64) -> Self {
        let cols = ((east - west) / cell).round().max(1.0) as usize;
        let rows = ((north - south) / cell).round().max(1.0) as usize;
        Self {
            west,
            north,
            cell,
            cols,
            rows,
            alt: vec![f32::NAN; cols * rows],
        }
    }

    /// The grid as bytes: `west`, `north`, `cell` (f64), `cols`, `rows` (u32), then the
    /// altitudes (f32), little-endian.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(32 + self.alt.len() * 4);
        for v in [self.west, self.north, self.cell] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for v in [self.cols, self.rows] {
            b.extend_from_slice(&(v as u32).to_le_bytes());
        }
        for a in &self.alt {
            b.extend_from_slice(&a.to_le_bytes());
        }
        b
    }

    /// A grid written by [`Grid::to_bytes`].
    ///
    /// # Errors
    /// [`SurveyError::Truncated`] when the bytes are too short, [`SurveyError::Format`]
    /// when the header is not a grid's.
    pub fn from_bytes(b: &[u8]) -> Result<Self, SurveyError> {
        let f = |i: usize| -> Result<f64, SurveyError> {
            let s = b.get(i..i + 8).ok_or(SurveyError::Truncated(32))?;
            Ok(f64::from_le_bytes(s.try_into().unwrap_or([0; 8])))
        };
        let u = |i: usize| -> Result<usize, SurveyError> {
            let s = b.get(i..i + 4).ok_or(SurveyError::Truncated(32))?;
            Ok(u32::from_le_bytes(s.try_into().unwrap_or([0; 4])) as usize)
        };
        let (west, north, cell, cols, rows) = (f(0)?, f(8)?, f(16)?, u(24)?, u(28)?);
        if !(west.is_finite() && north.is_finite() && cell > 0.0) || cols == 0 || rows == 0 {
            return Err(SurveyError::Format("grid header"));
        }
        let need = 32 + cols * rows * 4;
        if b.len() < need {
            return Err(SurveyError::Truncated(need));
        }
        let alt = b[32..need]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect();
        Ok(Self {
            west,
            north,
            cell,
            cols,
            rows,
            alt,
        })
    }

    /// Altitude of the cell holding LV95 `(east, north)`, if known.
    #[must_use]
    pub fn at(&self, east: f64, north: f64) -> Option<f64> {
        let c = ((east - self.west) / self.cell).floor();
        let r = ((self.north - north) / self.cell).floor();
        if c < 0.0 || r < 0.0 || c >= self.cols as f64 || r >= self.rows as f64 {
            return None;
        }
        let v = self.alt[r as usize * self.cols + c as usize];
        v.is_finite().then(|| f64::from(v))
    }

    /// Share of the cells with a value.
    #[must_use]
    pub fn coverage(&self) -> f64 {
        let known = self.alt.iter().filter(|a| a.is_finite()).count();
        known as f64 / self.alt.len().max(1) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A little-endian TIFF of `w × h` f32 in `tw × th` uncompressed tiles, pixel 0.5 m,
    /// north-west corner (2600000, 1200000), value = 400 + col + 100 × row.
    pub(crate) fn sample(w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
        let (ta, td) = (w.div_ceil(tw), h.div_ceil(th));
        let tiles = (ta * td) as usize;
        let mut b = b"II".to_vec();
        b.extend_from_slice(&42u16.to_le_bytes());
        b.extend_from_slice(&8u32.to_le_bytes());
        let entries: u16 = 13;
        let ifd_len = 2 + 12 * entries as usize + 4;
        let extra = 8 + ifd_len;
        let off_at = extra;
        let cnt_at = off_at + 4 * tiles;
        let scale_at = cnt_at + 4 * tiles;
        let tie_at = scale_at + 24;
        let nd_at = tie_at + 48;
        let data_at = nd_at + 8;
        let tile_bytes = (tw * th * 4) as usize;
        b.extend_from_slice(&entries.to_le_bytes());
        let mut entry = |tag: u16, kind: u16, count: u32, value: u32| {
            b.extend_from_slice(&tag.to_le_bytes());
            b.extend_from_slice(&kind.to_le_bytes());
            b.extend_from_slice(&count.to_le_bytes());
            b.extend_from_slice(&value.to_le_bytes());
        };
        entry(256, SHORT, 1, w);
        entry(257, SHORT, 1, h);
        entry(258, SHORT, 1, 32);
        entry(259, SHORT, 1, 1);
        entry(277, SHORT, 1, 1);
        entry(317, SHORT, 1, 1);
        entry(322, SHORT, 1, tw);
        entry(323, SHORT, 1, th);
        entry(324, LONG, tiles as u32, off_at as u32);
        entry(325, LONG, tiles as u32, cnt_at as u32);
        entry(339, SHORT, 1, 3);
        entry(33550, DOUBLE, 3, scale_at as u32);
        entry(33922, DOUBLE, 6, tie_at as u32);
        b.extend_from_slice(&0u32.to_le_bytes());
        // (nodata tag left out: 13 entries; the slot stays for layout)
        for t in 0..tiles {
            b.extend_from_slice(&((data_at + t * tile_bytes) as u32).to_le_bytes());
        }
        for _ in 0..tiles {
            b.extend_from_slice(&(tile_bytes as u32).to_le_bytes());
        }
        for x in [0.5f64, 0.5, 0.0] {
            b.extend_from_slice(&x.to_le_bytes());
        }
        for x in [0.0f64, 0.0, 0.0, 2_600_000.0, 1_200_000.0, 0.0] {
            b.extend_from_slice(&x.to_le_bytes());
        }
        b.extend_from_slice(&[0u8; 8]);
        for t in 0..tiles as u32 {
            let (tr, tc) = (t / ta, t % ta);
            for r in 0..th {
                for c in 0..tw {
                    let (row, col) = (tr * th + r, tc * tw + c);
                    let v = 400.0 + col as f32 + 100.0 * row as f32;
                    b.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        b
    }

    #[test]
    fn reads_the_layout_and_tiles() {
        let b = sample(8, 6, 4, 4);
        let cog = Cog::parse(&b).unwrap();
        assert_eq!(
            (cog.width, cog.height, cog.tiles_across(), cog.tiles_down()),
            (8, 6, 2, 2)
        );
        assert!((cog.west - 2_600_000.0).abs() < 1e-9 && (cog.north - 1_200_000.0).abs() < 1e-9);
        assert!(matches!(
            Cog::parse(&b[..40]),
            Err(SurveyError::Truncated(_))
        ));
        // Box over pixels col 5..6, row 1: tile 1 only.
        let t = cog.tiles_in(2_600_002.6, 1_199_999.1, 2_600_003.2, 1_199_999.4);
        assert_eq!(t, vec![1]);
        let (s, e) = cog.tile_range(1);
        let v = cog.decode_tile(&b[s as usize..e as usize]).unwrap();
        // Tile 1 holds cols 4..8: its first value is col 4, row 0.
        assert!((v[0] - 404.0).abs() < 1e-6);
        let mut g = Grid::new(2_600_000.0, 1_199_997.0, 2_600_004.0, 1_200_000.0, 1.0);
        for i in 0..4 {
            let (s, e) = cog.tile_range(i);
            cog.paint(
                i,
                &cog.decode_tile(&b[s as usize..e as usize]).unwrap(),
                &mut g,
            );
        }
        assert!((g.coverage() - 1.0).abs() < 1e-12);
        // Cell (row 1, col 2): centre (2.5 m east, 1.5 m south) → pixel col 5, row 3.
        assert!((g.alt[g.cols + 2] - (400.0 + 5.0 + 300.0)).abs() < 1e-6);
    }

    #[test]
    fn floating_point_predictor() {
        // One row of 2 values through predictor 3 (bytes MSB plane first, differenced).
        let vals = [1.5f32, -2.25];
        let mut planes = Vec::new();
        for k in 0..4 {
            for v in vals {
                planes.push(v.to_be_bytes()[k]);
            }
        }
        let mut diff = planes.clone();
        for i in (1..diff.len()).rev() {
            diff[i] = diff[i].wrapping_sub(diff[i - 1]);
        }
        let cog = Cog {
            little: true,
            width: 2,
            height: 1,
            tile_w: 2,
            tile_h: 1,
            compression: 1,
            predictor: 3,
            offsets: vec![0],
            counts: vec![8],
            west: 0.0,
            north: 0.0,
            pixel_x: 1.0,
            pixel_y: 1.0,
            nodata: Some(-2.25),
        };
        let v = cog.decode_tile(&diff).unwrap();
        assert!((v[0] - 1.5).abs() < 1e-9 && v[1].is_nan());
    }

    #[test]
    fn grid_round_trips_through_bytes() {
        let mut g = Grid::new(2_600_000.0, 1_199_990.0, 2_600_004.0, 1_200_000.0, 0.5);
        g.alt[3] = 412.25;
        let back = Grid::from_bytes(&g.to_bytes()).unwrap();
        assert_eq!(
            (back.cols, back.rows, back.west, back.north),
            (8, 20, g.west, g.north)
        );
        assert_eq!(back.alt[3], 412.25);
        assert!(back.alt[4].is_nan());
        assert_eq!(back.at(2_600_001.6, 1_199_999.9), Some(412.25));
        assert_eq!(back.at(2_599_999.0, 1_199_999.9), None);
        assert!(Grid::from_bytes(&g.to_bytes()[..40]).is_err());
    }
}
