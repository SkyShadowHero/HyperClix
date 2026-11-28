//! v4l2loopback rawvideo output.
use crate::Result;
use anyhow::Context;
use ffmpeg_next as av;
use std::path::Path;

pub(super) struct VirtualCamera {
    output: av::format::context::Output,
    scaler: av::software::scaling::Context,
    pub(super) width: u32,
    pub(super) height: u32,
    index: i64,
}
impl VirtualCamera {
    pub(super) fn new(path: &Path, width: u32, height: u32) -> Result<Self> {
        let mut output = av::format::output_as(path, "v4l2")
            .with_context(|| format!("open virtual camera {}", path.display()))?;
        let codec =
            av::encoder::find(av::codec::Id::RAWVIDEO).context("libav rawvideo encoder missing")?;
        let mut encoder = av::codec::context::Context::new_with_codec(codec)
            .encoder()
            .video()?;
        encoder.set_width(width);
        encoder.set_height(height);
        encoder.set_format(av::format::Pixel::YUV420P);
        encoder.set_time_base((1, 30));
        let encoder = encoder.open_as(codec)?;
        {
            let mut stream = output.add_stream(codec)?;
            stream.set_parameters(&encoder);
            stream.set_time_base((1, 30));
        }
        output.write_header()?;
        let scaler = av::software::scaling::Context::get(
            av::format::Pixel::YUV420P,
            width,
            height,
            av::format::Pixel::YUV420P,
            width,
            height,
            av::software::scaling::flag::Flags::BILINEAR,
        )?;
        Ok(Self {
            output,
            scaler,
            width,
            height,
            index: 0,
        })
    }
    pub(super) fn write(&mut self, frame: &av::frame::Video) -> Result<()> {
        if self.scaler.input().format != frame.format() {
            self.scaler = av::software::scaling::Context::get(
                frame.format(),
                self.width,
                self.height,
                av::format::Pixel::YUV420P,
                self.width,
                self.height,
                av::software::scaling::flag::Flags::BILINEAR,
            )?;
        }
        let mut yuv = av::frame::Video::empty();
        self.scaler.run(frame, &mut yuv)?;
        let y_len = (self.width as usize).saturating_mul(self.height as usize);
        let c_w = self.width.div_ceil(2) as usize;
        let c_h = self.height.div_ceil(2) as usize;
        let mut packed = Vec::with_capacity(y_len + c_w * c_h * 2);
        for plane in 0..3 {
            let (w, h) = if plane == 0 {
                (self.width as usize, self.height as usize)
            } else {
                (c_w, c_h)
            };
            copy_plane_padded(&mut packed, yuv.data(plane), yuv.stride(plane), w, h);
        }
        let mut packet = av::Packet::copy(&packed);
        packet.set_stream(0);
        packet.set_pts(Some(self.index));
        packet.set_dts(Some(self.index));
        self.index += 1;
        packet.write_interleaved(&mut self.output)?;
        Ok(())
    }
}
impl Drop for VirtualCamera {
    fn drop(&mut self) {
        let _ = self.output.write_trailer();
    }
}

fn copy_plane_padded(dst: &mut Vec<u8>, data: &[u8], stride: usize, width: usize, height: usize) {
    for row in 0..height {
        let start = row.saturating_mul(stride).min(data.len());
        let end = start.saturating_add(width).min(data.len());
        let copied = end - start;
        dst.extend_from_slice(&data[start..end]);
        if copied < width {
            dst.resize(dst.len() + (width - copied), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_plane_padded_handles_odd_dimensions_and_short_buffers_without_panicking() {
        // Odd 5x5 chroma plane expects 3x3 = 9 bytes, but buffer only holds 1 full row + 1 byte of row 1.
        let short_plane = vec![
            10, 11, 12, 99, // row 0 (stride 4, width 3)
            20, // truncated row 1, missing row 2
        ];
        let mut dst = Vec::new();
        copy_plane_padded(&mut dst, &short_plane, 4, 3, 3);
        assert_eq!(dst, vec![10, 11, 12, 20, 0, 0, 0, 0, 0]);

        // Completely empty buffer should also zero-pad safely without panicking.
        let mut empty_dst = Vec::new();
        copy_plane_padded(&mut empty_dst, &[], 8, 5, 3);
        assert_eq!(empty_dst, vec![0; 15]);
    }
}
