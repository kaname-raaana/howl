//! A decoded picture in memory as BGRA: a decoder gives 8-bit YUV 4:2:0,
//! padded past what shows.

use std::ops::Range;

use crate::Still;

/// Where the planes of a picture lie in its buffer, luma first, in bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Planes {
    /// From one luma row to the next.
    stride: usize,
    /// The first Cb and the first Cr sample.
    chroma: [usize; 2],
    /// From one Cb or Cr sample to the next in a row, and from row to row.
    step: usize,
    chroma_stride: usize,
}

impl Planes {
    /// NV12: rows of `stride` bytes, `lines` of luma and then the chroma,
    /// Cb and Cr by turns.
    pub(crate) fn nv12(stride: usize, lines: usize) -> Self {
        let at = stride * lines;
        Self {
            stride,
            chroma: [at, at + 1],
            step: 2,
            chroma_stride: stride,
        }
    }

    /// I420: as NV12, but with all Cb before all Cr, in rows of half the
    /// stride.
    pub(crate) fn i420(stride: usize, lines: usize) -> Self {
        let (at, half) = (stride * lines, stride.div_ceil(2));
        Self {
            stride,
            chroma: [at, at + half * lines.div_ceil(2)],
            step: 1,
            chroma_stride: half,
        }
    }
}

/// How a stream makes YUV from RGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Matrix {
    Bt601,
    Bt709,
    Bt2020,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Colors {
    pub matrix: Matrix,
    /// Luma from 0 to 255, not from 16 to 235.
    pub full: bool,
}

/// A conversion's factors, in 65536ths.
struct Factors {
    black: i32,
    luma: i32,
    blue_cb: i32,
    green_cb: i32,
    green_cr: i32,
    red_cr: i32,
}

impl Factors {
    fn of(colors: Colors) -> Self {
        // ITU-R BT.601, BT.709 and BT.2020: red's and blue's part of luma.
        let (kr, kb) = match colors.matrix {
            Matrix::Bt601 => (0.299, 0.114),
            Matrix::Bt709 => (0.2126, 0.0722),
            Matrix::Bt2020 => (0.2627, 0.0593),
        };
        let (black, luma, chroma) = match colors.full {
            true => (0, 1.0, 1.0),
            false => (16, 255.0 / 219.0, 255.0 / 224.0),
        };
        let kg = 1.0 - kr - kb;
        let fixed = |f: f64| (f * 65536.0).round() as i32;
        Self {
            black,
            luma: fixed(luma),
            blue_cb: fixed(chroma * 2.0 * (1.0 - kb)),
            green_cb: fixed(chroma * 2.0 * kb * (1.0 - kb) / kg),
            green_cr: fixed(chroma * 2.0 * kr * (1.0 - kr) / kg),
            red_cr: fixed(chroma * 2.0 * (1.0 - kr)),
        }
    }

    fn bgra(&self, y: u8, cb: u8, cr: u8) -> [u8; 4] {
        // Half more rounds to the nearest.
        let y = (i32::from(y) - self.black) * self.luma + (1 << 15);
        let (cb, cr) = (i32::from(cb) - 128, i32::from(cr) - 128);
        let byte = |v: i32| (v >> 16).clamp(0, 255) as u8;
        [
            byte(y + cb * self.blue_cb),
            byte(y - cb * self.green_cb - cr * self.green_cr),
            byte(y + cr * self.red_cr),
            255,
        ]
    }
}

/// The part of a picture that shows, `columns` of `rows`, as BGRA. `None`
/// when it is empty or not all in `bytes`.
pub(crate) fn to_still(
    bytes: &[u8],
    planes: &Planes,
    (columns, rows): (Range<usize>, Range<usize>),
    colors: Colors,
) -> Option<Still> {
    if columns.is_empty() || rows.is_empty() {
        return None;
    }
    let factors = Factors::of(colors);
    let mut bgra = Vec::with_capacity(columns.len() * rows.len() * 4);
    for y in rows.clone() {
        let luma = bytes.get(y * planes.stride..)?.get(columns.clone())?;
        let [cb, cr] = planes
            .chroma
            .map(|at| bytes.get(at + y / 2 * planes.chroma_stride..));
        let (cb, cr) = (cb?, cr?);
        for (x, &luma) in columns.clone().zip(luma) {
            let at = x / 2 * planes.step;
            bgra.extend(factors.bgra(luma, *cb.get(at)?, *cr.get(at)?));
        }
    }
    Some(Still {
        width: u32::try_from(columns.len()).ok()?,
        height: u32::try_from(rows.len()).ok()?,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Colors = Colors {
        matrix: Matrix::Bt709,
        full: false,
    };

    /// The luma, Cb and Cr of red, green and blue, as the standards' own
    /// equations give them, become those colors again.
    #[test]
    fn each_matrix_and_range_gives_the_colors_back() {
        let of = |matrix, full| Colors { matrix, full };
        let cases = [
            (HD, [(63, 102, 240), (173, 42, 26), (32, 240, 118)]),
            (
                of(Matrix::Bt601, false),
                [(81, 90, 240), (145, 54, 34), (41, 240, 110)],
            ),
            (
                of(Matrix::Bt601, true),
                [(76, 85, 255), (150, 44, 21), (29, 255, 107)],
            ),
            (
                of(Matrix::Bt709, true),
                [(54, 99, 255), (182, 30, 12), (18, 255, 116)],
            ),
            (
                of(Matrix::Bt2020, false),
                [(74, 97, 240), (164, 47, 25), (29, 240, 119)],
            ),
        ];
        let colors = [[0, 0, 255], [0, 255, 0], [255, 0, 0]];
        for (how, yuv) in cases {
            let factors = Factors::of(how);
            for ((y, cb, cr), want) in yuv.into_iter().zip(colors) {
                let [b, g, r, a] = factors.bgra(y, cb, cr);
                let near = [b, g, r].iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 3);
                assert!(near, "{how:?}: {:?}, not {want:?}", [b, g, r]);
                assert_eq!(a, 255);
            }
        }
    }

    #[test]
    fn video_range_is_stretched_and_full_range_is_kept() {
        let gray = |full, y| Factors::of(Colors { full, ..HD }).bgra(y, 128, 128);
        assert_eq!(gray(false, 16), [0, 0, 0, 255]);
        assert_eq!(gray(false, 235), [255; 4]);
        assert_eq!(gray(false, 255), [255; 4], "brighter than white");
        assert_eq!(gray(true, 16), [16, 16, 16, 255]);
        assert_eq!(gray(true, 235), [235, 235, 235, 255]);
    }

    /// A 6x4 picture in rows of 8 bytes and 6 lines, of which the 3x3 from
    /// column 2 and row 1 show; each 2x2 block has a chroma of its own,
    /// and what must not be read is 255.
    #[test]
    fn padding_and_crop_leave_only_what_shows() {
        let (stride, lines) = (8, 6);
        let mut luma = vec![255; stride * lines];
        for y in 1..4 {
            for x in 2..5 {
                luma[y * stride + x] = (y * 10 + x) as u8;
            }
        }
        let (mut nv12, mut i420) = (luma.clone(), luma);
        nv12.resize(stride * lines * 3 / 2, 255);
        i420.resize(stride * lines * 3 / 2, 255);
        let red = |x: usize, y: usize| {
            if (x / 2 + y / 2).is_multiple_of(2) {
                148
            } else {
                128
            }
        };
        for y in [0, 2] {
            for x in [2, 4] {
                let pair = stride * lines + y / 2 * stride + x;
                nv12[pair..pair + 2].copy_from_slice(&[128, red(x, y)]);
                let cb = stride * lines + y / 2 * stride / 2 + x / 2;
                i420[cb] = 128;
                i420[cb + stride / 2 * lines / 2] = red(x, y);
            }
        }
        let full = Colors { full: true, ..HD };
        for (bytes, planes) in [
            (nv12, Planes::nv12(stride, lines)),
            (i420, Planes::i420(stride, lines)),
        ] {
            let still = to_still(&bytes, &planes, (2..5, 1..4), full).unwrap();
            assert_eq!((still.width, still.height), (3, 3));
            assert_eq!(still.bgra.len(), 3 * 3 * 4);
            for (i, pixel) in still.bgra.chunks(4).enumerate() {
                let (x, y) = (2 + i % 3, 1 + i / 3);
                let luma = (y * 10 + x) as u8;
                assert_eq!(pixel[0], luma, "blue is luma alone at {x},{y}");
                let more = if red(x, y) == 148 { 31 } else { 0 };
                assert_eq!(pixel[2], luma + more, "red at {x},{y}");
            }
        }
    }

    #[test]
    fn a_picture_cut_short_or_empty_gives_none() {
        let planes = Planes::nv12(4, 4);
        let still = |len, area| to_still(&vec![128; len], &planes, area, HD);
        assert!(still(24, (0..4, 0..4)).is_some());
        assert!(still(23, (0..4, 0..4)).is_none(), "the last Cr is missing");
        assert!(still(8, (0..4, 0..4)).is_none());
        assert!(still(24, (0..0, 0..4)).is_none());
        assert!(still(24, (0..4, 2..2)).is_none());
    }
}
