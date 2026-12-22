//! The picture of one keyframe, read from an AMediaCodec with no surface.

use std::ffi::CStr;
use std::ptr::{NonNull, null_mut};
use std::slice;
use std::time::Instant;

use ndk_sys::{
    AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM, AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED,
    AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED, AMediaCodec_configure, AMediaCodec_createCodecByName,
    AMediaCodec_dequeueInputBuffer, AMediaCodec_dequeueOutputBuffer, AMediaCodec_getOutputBuffer,
    AMediaCodec_getOutputFormat, AMediaCodec_start, AMediaCodecBufferInfo,
};

use super::{Format, Owned, format_of, ok, parts, queue};
use crate::yuv::{self, Colors, Matrix, Planes};
use crate::{Codec, Frame, Still};

/// MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Planar: I420.
const PLANAR: i32 = 19;
/// COLOR_FormatYUV420SemiPlanar: NV12.
const SEMI_PLANAR: i32 = 21;

/// Decodes `frame`, a keyframe, by itself, until `until` at most.
pub(crate) fn still(frame: &Frame, until: Instant) -> Option<Still> {
    let (params, data) = parts(frame).ok()?;
    let format = format_of(frame.codec, &params)?;
    // Without a surface Android gives the picture in the layout asked for,
    // or in one the output's format names.
    format.int(c"color-format", PLANAR);
    // Not in real time.
    format.int(c"priority", 1);
    let codec = Owned::software(frame.codec)?;
    // In microseconds, as the codec waits.
    let left = || until.saturating_duration_since(Instant::now()).as_micros() as i64;
    // SAFETY: the codec and format are alive; no surface, no crypto.
    let input = unsafe {
        if !ok(AMediaCodec_configure(
            codec.ptr(),
            format.0,
            null_mut(),
            null_mut(),
            0,
        )) || !ok(AMediaCodec_start(codec.ptr()))
        {
            return None;
        }
        AMediaCodec_dequeueInputBuffer(codec.ptr(), left())
    };
    // No frame follows, so the codec must not wait for one.
    let last = AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM;
    if !queue(codec.ptr(), usize::try_from(input).ok()?, &data, 0, last) {
        return None;
    }
    let mut info = AMediaCodecBufferInfo {
        offset: 0,
        size: 0,
        presentationTimeUs: 0,
        flags: 0,
    };
    let output = loop {
        // SAFETY: the codec is alive, and `info` for the call.
        let next = unsafe { AMediaCodec_dequeueOutputBuffer(codec.ptr(), &mut info, left()) };
        match next as i32 {
            AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED | AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED => {}
            // Below zero no picture came in time, or the codec failed.
            index => break usize::try_from(index).ok()?,
        }
    };
    // SAFETY: a new format, this side's to delete.
    let format = Format(unsafe { AMediaCodec_getOutputFormat(codec.ptr()) });
    let mut capacity = 0;
    // SAFETY: the codec lends output buffer `output`, of `capacity` bytes,
    // until it is released, which its deletion does.
    let bytes = unsafe {
        let base = AMediaCodec_getOutputBuffer(codec.ptr(), output, &mut capacity);
        let size = usize::try_from(info.size).ok()?;
        // Android's versions differ in whether `base` counts the offset,
        // which is 0 for a picture.
        if base.is_null() || info.offset != 0 || size > capacity {
            return None;
        }
        slice::from_raw_parts(base, size)
    };
    picture(&format, bytes)
}

/// The picture in `bytes`, which `format` describes; `None` for a layout
/// not known here.
fn picture(format: &Format, bytes: &[u8]) -> Option<Still> {
    let size = |key| usize::try_from(format.get(key)?).ok().filter(|&n| n > 0);
    let (width, height) = (size(c"width")?, size(c"height")?);
    // Android 10 names neither, and pads to whole 2x2 blocks.
    let stride = size(c"stride").unwrap_or(width.next_multiple_of(2));
    let lines = size(c"slice-height").unwrap_or(height.next_multiple_of(2));
    let planes = match format.get(c"color-format")? {
        PLANAR => Planes::i420(stride, lines),
        SEMI_PLANAR => Planes::nv12(stride, lines),
        _ => return None,
    };
    let shown = match format.crop() {
        Some([left, top, right, bottom]) => {
            let at = |v: i32| usize::try_from(v).ok();
            (at(left)?..at(right)? + 1, at(top)?..at(bottom)? + 1)
        }
        None => (0..width, 0..height),
    };
    let colors = Colors {
        // MediaFormat.COLOR_STANDARD_*. A stream that names none is HD
        // video, as a share is.
        matrix: match format.get(c"color-standard") {
            Some(2 | 4) => Matrix::Bt601,
            Some(6) => Matrix::Bt2020,
            _ => Matrix::Bt709,
        },
        // MediaFormat.COLOR_RANGE_FULL.
        full: format.get(c"color-range") == Some(1),
    };
    yuv::to_still(bytes, &planes, shown, colors)
}

impl Owned {
    /// Android's own software decoder of `codec`. A phone's hardware runs
    /// few codecs at once, which the share, its preview and a watch need,
    /// and may give a layout of its maker's own.
    fn software(codec: Codec) -> Option<Self> {
        // Codec2's from Android 10 on, and OMX's before.
        let names: [&CStr; 2] = match codec {
            Codec::H264 => [c"c2.android.avc.decoder", c"OMX.google.h264.decoder"],
            Codec::H265 => [c"c2.android.hevc.decoder", c"OMX.google.hevc.decoder"],
            Codec::Av1 => [c"c2.android.av1.decoder", c"c2.android.av1-dav1d.decoder"],
        };
        // SAFETY: a plain constructor; null when there is no such codec.
        names.iter().find_map(|name| {
            NonNull::new(unsafe { AMediaCodec_createCodecByName(name.as_ptr()) }).map(Self)
        })
    }
}
