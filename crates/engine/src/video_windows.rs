//! Decodes H.264 with the decoder that comes with Windows, on the graphics card where possible,
//! and scales the pictures to the size they are shown at before they are copied out.
use crate::mp4::Movie;
use crate::video::Frame;
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11Multithread,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::core::{GUID, Interface, Result};

/// Media Foundation counts in tenths of a microsecond.
pub const TICKS: f64 = 10_000_000.;

fn pair(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

/// Keeps COM and Media Foundation running on this thread.
pub struct System;
impl System {
    pub fn start() -> Result<System> {
        // SAFETY: balanced by `drop`, on the same thread.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_LITE).inspect_err(|_| CoUninitialize())?;
        }
        Ok(System)
    }
}
impl Drop for System {
    fn drop(&mut self) {
        // SAFETY: as in `start`.
        unsafe {
            _ = MFShutdown();
            CoUninitialize();
        }
    }
}

/// A picture still where the decoder put it, often in the graphics card's memory.
pub struct Picture {
    sample: IMFSample,
    pub time: f64,
}

pub struct Decoder {
    decoder: IMFTransform,
    scaler: IMFTransform,
    /// What the scaler was last set up for: the decoder's output and the size wanted.
    scaled: Option<(u32, u32)>,
    /// The picture proper. Decoders pad it to a multiple of 16.
    size: (u32, u32),
    // Dropped last.
    _graphics: Option<IMFDXGIDeviceManager>,
    _system: System,
}

impl Decoder {
    pub fn new(movie: &Movie) -> std::result::Result<Decoder, String> {
        let on_card = System::start().and_then(|s| Decoder::build(movie, s, Some(graphics()?)));
        // Old or missing drivers: the same decoder also works without them.
        on_card.or_else(|_| Decoder::build(movie, System::start()?, None)).map_err(|e| format!("Windows could not decode it: {}", e.message()))
    }
    fn build(movie: &Movie, system: System, graphics: Option<IMFDXGIDeviceManager>) -> Result<Decoder> {
        // SAFETY: plain COM calls; everything passed outlives the call it is passed to.
        unsafe {
            let decoder: IMFTransform = CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let scaler: IMFTransform = CoCreateInstance(&CLSID_VideoProcessorMFT, None, CLSCTX_INPROC_SERVER)?;
            if let Some(g) = &graphics {
                for part in [&decoder, &scaler] {
                    part.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, g.as_raw() as usize)?;
                }
            }
            let kind = media_type(&MFVideoFormat_H264)?;
            kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(movie.width, movie.height))?;
            kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32)?;
            decoder.SetInputType(0, &kind, 0)?;
            let mut d = Decoder { decoder, scaler, scaled: None, size: (movie.width, movie.height), _graphics: graphics, _system: system };
            d.choose_output()?;
            d.decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            d.decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(d)
        }
    }
    /// Takes the decoder's NV12 output, and tells the scaler about it.
    fn choose_output(&mut self) -> Result<()> {
        // SAFETY: as in `build`.
        unsafe {
            let mut i = 0;
            let kind = loop {
                let kind = self.decoder.GetOutputAvailableType(0, i)?;
                if kind.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    break kind;
                }
                i += 1;
            };
            self.decoder.SetOutputType(0, &kind, 0)?;
            let padded = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let size = (self.size.0.min((padded >> 32) as u32), self.size.1.min(padded as u32));
            // Sharp video has its own colours; files don't always say so.
            if kind.GetUINT32(&MF_MT_YUV_MATRIX).is_err() && size.1 >= 720 {
                kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            }
            self.scaler.SetInputType(0, &kind, 0)?;
            let whole = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
            self.scaler.cast::<IMFVideoProcessorControl>()?.SetSourceRectangle(Some(&whole))?;
        }
        self.scaled = None;
        Ok(())
    }

    /// Hands over one compressed picture. `false`: finished ones must be taken out first.
    pub fn feed(&mut self, data: &[u8], time: f64) -> std::result::Result<bool, String> {
        match feed(&self.decoder, data, time) {
            Ok(()) => Ok(true),
            Err(e) if e.code() == MF_E_NOTACCEPTING => Ok(false),
            Err(e) => Err(e.message()),
        }
    }
    /// The next finished picture, if there is one yet.
    pub fn next(&mut self) -> std::result::Result<Option<Picture>, String> {
        loop {
            match output(&self.decoder) {
                Ok(sample) => {
                    // SAFETY: a plain getter.
                    let time = unsafe { sample.GetSampleTime() }.unwrap_or(0) as f64 / TICKS;
                    return Ok(Some(Picture { sample, time }));
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.choose_output().map_err(|e| e.message())?,
                Err(e) => return Err(e.message()),
            }
        }
    }
    /// The file is over: whatever the decoder still holds can come out.
    pub fn finish(&mut self) {
        // SAFETY: a plain message. A refusal only loses the last pictures.
        _ = unsafe { self.decoder.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0) };
    }
    /// Forgets everything fed so far, before jumping elsewhere.
    pub fn flush(&mut self) {
        // SAFETY: as in `finish`. A refusal shows as a glitch until the next complete picture.
        _ = unsafe { self.decoder.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0) };
    }

    /// Scales a picture to cover `room` (but never up) and copies it out.
    pub fn render(&mut self, picture: &Picture, room: (u32, u32)) -> std::result::Result<Frame, String> {
        let (w, h) = (self.size.0.max(1), self.size.1.max(1));
        let k = (f64::from(room.0.max(1)) / f64::from(w)).max(f64::from(room.1.max(1)) / f64::from(h)).min(1.);
        let even = |n: u32| ((f64::from(n) * k / 2.).round() as u32 * 2).max(2);
        self.draw(&picture.sample, (even(w), even(h))).map_err(|e| e.message())
    }
    fn draw(&mut self, sample: &IMFSample, to: (u32, u32)) -> Result<Frame> {
        // SAFETY: as in `build`; the locked memory holds `to.1` rows `pitch` bytes apart.
        unsafe {
            if self.scaled != Some(to) {
                let kind = media_type(&MFVideoFormat_RGB32)?;
                kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(to.0, to.1))?;
                kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                self.scaler.SetOutputType(0, &kind, 0)?;
                self.scaled = Some(to);
            }
            self.scaler.ProcessInput(0, sample, 0)?;
            let buffer: IMF2DBuffer = output(&self.scaler)?.GetBufferByIndex(0)?.cast()?;
            let (mut row, mut pitch) = (std::ptr::null_mut::<u8>(), 0);
            buffer.Lock2D(&mut row, &mut pitch)?;
            let wide = to.0 as usize * 4;
            let mut bgra = vec![0; wide * to.1 as usize];
            for line in bgra.chunks_exact_mut(wide) {
                std::ptr::copy_nonoverlapping(row, line.as_mut_ptr(), wide);
                row = row.wrapping_offset(pitch as isize);
            }
            buffer.Unlock2D()?;
            // The fourth byte means nothing here, but transparency to whoever draws it.
            bgra.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            Ok(Frame { width: to.0, height: to.1, bgra })
        }
    }
}

fn media_type(kind: &GUID) -> Result<IMFMediaType> {
    // SAFETY: plain COM calls.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, kind)?;
        Ok(t)
    }
}
fn graphics() -> Result<IMFDXGIDeviceManager> {
    // SAFETY: each pointer is to a local that outlives the call.
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
        let device = device.ok_or_else(windows::core::Error::empty)?;
        // The decoder uses it from threads of its own.
        _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(windows::core::Error::empty)?;
        manager.ResetDevice(&device, token)?;
        Ok(manager)
    }
}
/// Gives a decoder something compressed that starts at `time`.
pub fn feed(to: &IMFTransform, data: &[u8], time: f64) -> Result<()> {
    // SAFETY: the buffer is locked while it is written, and is as long as `data`.
    unsafe {
        let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
        let mut room = std::ptr::null_mut();
        buffer.Lock(&mut room, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), room, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(data.len() as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime((time * TICKS) as i64)?;
        to.ProcessInput(0, &sample, 0)
    }
}
/// Takes one result out of a decoder or scaler.
pub fn output(from: &IMFTransform) -> Result<IMFSample> {
    // SAFETY: the samples in `out` are released exactly once, below.
    unsafe {
        let info = from.GetOutputStreamInfo(0)?;
        let own = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
        let sample = if own {
            None
        } else {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&MFCreateAlignedMemoryBuffer(info.cbSize, info.cbAlignment.saturating_sub(1))?)?;
            Some(sample)
        };
        let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(sample), ..Default::default() }];
        let mut status = 0;
        let done = from.ProcessOutput(0, &mut out, &mut status);
        let [mut out] = out;
        ManuallyDrop::drop(&mut out.pEvents);
        let sample = ManuallyDrop::take(&mut out.pSample);
        done?;
        sample.ok_or_else(windows::core::Error::empty)
    }
}
