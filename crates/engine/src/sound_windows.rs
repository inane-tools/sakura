//! Decodes AAC with the decoder that comes with Windows, for the "HE" kinds that Symphonia leaves out.
use crate::audio::Piece;
use crate::video_windows::{System, TICKS, feed, output};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::Result;

/// The most answers taken for one packet.
const MOST: usize = 64;

pub struct Decoder {
    decoder: IMFTransform,
    rate: u32,
    channels: usize,
    // Dropped last.
    _system: System,
}

impl Decoder {
    /// `config` is the file's own description of the sound (an AudioSpecificConfig).
    pub fn new(config: &[u8], rate: u32, channels: u32) -> std::result::Result<Decoder, String> {
        Decoder::build(config, rate, channels).map_err(|e| format!("Windows could not decode it: {}", e.message()))
    }
    fn build(config: &[u8], rate: u32, channels: u32) -> Result<Decoder> {
        let system = System::start()?;
        // What follows the WAVEFORMATEX in a HEAACWAVEINFO: plain AAC, level not given, then the config.
        let mut about = vec![0, 0, 0xfe, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        about.extend(config);
        // SAFETY: plain COM calls; everything passed outlives the call it is passed to.
        unsafe {
            let decoder: IMFTransform = CoCreateInstance(&CLSID_MSAACDecMFT, None, CLSCTX_INPROC_SERVER)?;
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            kind.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
            kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
            kind.SetBlob(&MF_MT_USER_DATA, &about)?;
            decoder.SetInputType(0, &kind, 0)?;
            let mut d = Decoder { decoder, rate, channels: channels.max(1) as usize, _system: system };
            d.choose_output()?;
            d.decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            d.decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(d)
        }
    }
    fn choose_output(&mut self) -> Result<()> {
        // SAFETY: as in `build`. Running out of choices is an error, which ends the loop.
        unsafe {
            let mut i = 0;
            let kind = loop {
                let kind = self.decoder.GetOutputAvailableType(0, i)?;
                if kind.GetGUID(&MF_MT_SUBTYPE)? == MFAudioFormat_Float {
                    break kind;
                }
                i += 1;
            };
            self.decoder.SetOutputType(0, &kind, 0)?;
            self.rate = kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
            self.channels = kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?.max(1) as usize;
        }
        Ok(())
    }

    /// Decodes one packet that starts at `time`. What comes out may belong to earlier ones.
    pub fn decode(&mut self, data: &[u8], time: f64) -> std::result::Result<Vec<Piece>, String> {
        let mut out = vec![];
        loop {
            match feed(&self.decoder, data, time) {
                Ok(()) => break,
                // Full: take something out first.
                Err(e) if e.code() == MF_E_NOTACCEPTING => {
                    let before = out.len();
                    self.drain(&mut out)?;
                    if out.len() == before {
                        return Err(e.message());
                    }
                }
                Err(e) => return Err(e.message()),
            }
        }
        self.drain(&mut out)?;
        Ok(out)
    }
    /// The file is over: whatever the decoder still holds comes out.
    pub fn finish(&mut self) -> Vec<Piece> {
        let mut out = vec![];
        // SAFETY: a plain message. A refusal only loses the last moment.
        _ = unsafe { self.decoder.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0) };
        _ = self.drain(&mut out);
        out
    }
    /// Forgets everything fed so far, before jumping elsewhere.
    pub fn flush(&mut self) {
        // SAFETY: as in `finish`.
        _ = unsafe { self.decoder.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0) };
    }

    fn drain(&mut self, out: &mut Vec<Piece>) -> std::result::Result<(), String> {
        // A packet gives a piece or two. Damaged ones can make the decoder answer for ever.
        for _ in 0..MOST {
            match output(&self.decoder) {
                Ok(sample) => out.push(self.read(&sample).map_err(|e| e.message())?),
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.choose_output().map_err(|e| e.message())?;
                }
                Err(e) => return Err(e.message()),
            }
        }
        Err("The sound is damaged.".into())
    }
    fn read(&self, sample: &IMFSample) -> Result<Piece> {
        // SAFETY: the locked memory holds `bytes` bytes until it is unlocked, after they were copied.
        unsafe {
            let begins = sample.GetSampleTime()? as f64 / TICKS;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut from, mut bytes) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut from, None, Some(&mut bytes))?;
            let raw = std::slice::from_raw_parts(from, bytes as usize);
            let sound = raw.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
            buffer.Unlock()?;
            Ok(Piece { begins, rate: self.rate, channels: self.channels, sound })
        }
    }
}
