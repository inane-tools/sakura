//! Reads a stream's file over the network, a piece at a time.
use crate::client::Client;
use crate::streams::Stream;
use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::time::Duration;
use symphonia::core::io::MediaSource;

const BLOCK: u64 = 256 * 1024;
const BLOCKS: usize = 4;

/// Bytes `from..to` of the file. Gives up once `wanted` says no.
pub fn fetch(client: &Client, stream: &Stream, from: u64, to: u64, wanted: &dyn Fn() -> bool) -> io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        if !wanted() {
            return Err(io::Error::other("no longer needed"));
        }
        let get = || -> Result<Vec<u8>, ureq::Error> {
            let request = client.agent.get(&stream.url).header("User-Agent", stream.app.agent()).header("Range", format!("bytes={from}-{}", to - 1));
            request.call()?.body_mut().with_config().limit(to - from + 1).read_to_vec()
        };
        match get() {
            Ok(b) if b.len() as u64 == to - from => return Ok(b),
            // Refused: another address is needed, so trying again is no use.
            Err(ureq::Error::StatusCode(code)) if code < 500 => return Err(io::Error::other(format!("YouTube refused it ({code})"))),
            Ok(_) if tries >= 3 => return Err(io::Error::other("the download was cut short")),
            Err(e) if tries >= 3 => return Err(io::Error::other(e.to_string())),
            _ => std::thread::sleep(Duration::from_millis(400 << tries)),
        }
        tries += 1;
    }
}

/// The file as something to read and seek in, with only the last few blocks kept.
pub struct Download {
    client: Arc<Client>,
    stream: Stream,
    wanted: Box<dyn Fn() -> bool + Send + Sync>,
    at: u64,
    blocks: VecDeque<(u64, Vec<u8>)>,
}
impl Download {
    pub fn new(client: Arc<Client>, stream: Stream, wanted: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Download { client, stream, wanted: Box::new(wanted), at: 0, blocks: VecDeque::new() }
    }
}
impl Read for Download {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.stream.bytes {
            return Ok(0);
        }
        let block = self.at / BLOCK;
        if self.blocks.iter().all(|b| b.0 != block) {
            let bytes = fetch(&self.client, &self.stream, block * BLOCK, ((block + 1) * BLOCK).min(self.stream.bytes), &self.wanted)?;
            if self.blocks.len() >= BLOCKS {
                self.blocks.pop_front();
            }
            self.blocks.push_back((block, bytes));
        }
        let bytes = self.blocks.iter().find(|b| b.0 == block).map_or(&[][..], |b| &b.1[(self.at % BLOCK) as usize..]);
        let n = bytes.len().min(out.len());
        out[..n].copy_from_slice(&bytes[..n]);
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for Download {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.stream.bytes.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}
impl MediaSource for Download {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.stream.bytes)
    }
}
