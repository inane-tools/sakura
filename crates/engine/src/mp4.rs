//! Reads where the pictures are in an MP4 file, from its own index, so that any moment can be
//! fetched directly. Handles the two kinds YouTube serves: fragments with a table of their places
//! (`sidx`), and old files with one table for everything.

/// One picture, compressed. `at` is its place in the bytes of its part.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub at: usize,
    pub len: usize,
    /// When it is shown, in seconds.
    pub time: f64,
    pub key: bool,
}

/// A stretch that can be decoded by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub start: f64,
    pub from: u64,
    pub len: u64,
    /// Known up front only for old files; fragments list their own.
    samples: Vec<Sample>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Movie {
    pub width: u32,
    pub height: u32,
    pub parts: Vec<Part>,
    /// The decoder's setup (SPS and PPS), each after a start code.
    pub setup: Vec<u8>,
    /// How many bytes hold the length of each piece of a picture.
    prefix: usize,
    scale: f64,
    /// Added by the file to every time, in its own units.
    shift: i64,
    track: u32,
    /// Duration, size and flags of samples that don't say.
    usual: (u32, u32, u32),
}

#[derive(Debug, PartialEq)]
pub enum Head {
    /// The index goes on up to this byte.
    Need(u64),
    Movie(Movie),
}

struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn uint(&mut self, n: usize) -> Option<u64> {
        Some(self.take(n)?.iter().fold(0, |v, b| v << 8 | u64::from(*b)))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(self.uint(4)? as u32)
    }
    /// The version and flags that start many boxes.
    fn full(&mut self) -> Option<(u8, u32)> {
        let v = self.u32()?;
        Some(((v >> 24) as u8, v & 0xff_ffff))
    }
}

/// A box's name, where its content starts, and where it ends.
fn header(b: &[u8], at: usize) -> Option<([u8; 4], usize, u64)> {
    let mut r = Bytes(b.get(at..)?);
    let size = u64::from(r.u32()?);
    let name = r.take(4)?.try_into().ok()?;
    Some(match size {
        0 => (name, at + 8, u64::MAX),
        1 => (name, at + 16, (at as u64).checked_add(r.uint(8)?.max(16))?),
        _ => (name, at + 8, at as u64 + size.max(8)),
    })
}
/// The boxes directly inside `b`.
fn boxes(b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (name, from, to) = header(b, at)?;
        let to = usize::try_from(to).unwrap_or(usize::MAX).min(b.len());
        at = to;
        Some((name, b.get(from..to)?))
    })
}
fn inside<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, name| boxes(b).find(|x| x.0 == **name).map(|x| x.1))
}

/// Reads the start of a file. An error means it is not a file this can play.
pub fn open(head: &[u8]) -> Result<Head, &'static str> {
    let (mut at, mut movie) = (0usize, None::<(Movie, bool)>);
    loop {
        let Some((name, from, to)) = header(head, at) else { return Ok(Head::Need(at as u64 + 4096)) };
        if matches!(&name, b"moov" | b"sidx") && to > head.len() as u64 {
            return Ok(Head::Need(to));
        }
        match &name {
            b"moov" => {
                let (m, fragmented) = track(&head[from..to as usize]).ok_or("it has no picture that can be shown")?;
                if !fragmented {
                    return Ok(Head::Movie(m));
                }
                movie = Some((m, fragmented));
            }
            b"sidx" => {
                let (mut m, _) = movie.ok_or("its index comes too early")?;
                m.parts = table(&head[from..to as usize], to, m.shift).ok_or("its index is damaged")?;
                return Ok(Head::Movie(m));
            }
            b"moof" => return Err("it has no index"),
            b"mdat" if movie.is_none() => return Err("its index comes last"),
            _ => {}
        }
        at = usize::try_from(to).map_err(|_| "it has no index")?;
    }
}

/// The places of all fragments. They follow right after the table, which ends at `end`.
fn table(b: &[u8], end: u64, shift: i64) -> Option<Vec<Part>> {
    let mut r = Bytes(b);
    let (version, _) = r.full()?;
    r.u32()?;
    let scale = f64::from(r.u32()?.max(1));
    let wide = if version == 0 { 4 } else { 8 };
    let mut time = r.uint(wide)? as i64;
    let mut from = end + r.uint(wide)?;
    r.take(2)?;
    let count = r.uint(2)?;
    let mut parts = vec![];
    for _ in 0..count {
        let (len, length) = (u64::from(r.u32()? & 0x7fff_ffff), r.u32()?);
        r.u32()?;
        parts.push(Part { start: (time - shift).max(0) as f64 / scale, from, len, samples: vec![] });
        (time, from) = (time + i64::from(length), from + len);
    }
    (!parts.is_empty()).then_some(parts)
}

/// The H.264 track of a file, and whether it comes in fragments.
fn track(moov: &[u8]) -> Option<(Movie, bool)> {
    let trak = boxes(moov).filter(|b| &b.0 == b"trak").map(|b| b.1).find(|t| inside(t, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)) == Some(b"vide"))?;
    let mut m = Movie::default();

    let mut r = Bytes(inside(trak, &[b"tkhd"])?);
    let (version, _) = r.full()?;
    r.take(if version == 0 { 8 } else { 16 })?;
    m.track = r.u32()?;
    let mut r = Bytes(inside(trak, &[b"mdia", b"mdhd"])?);
    let (version, _) = r.full()?;
    r.take(if version == 0 { 8 } else { 16 })?;
    m.scale = f64::from(r.u32()?.max(1));
    m.shift = inside(trak, &[b"edts", b"elst"]).and_then(first_edit).unwrap_or(0);

    let stbl = inside(trak, &[b"mdia", b"minf", b"stbl"])?;
    let entries = inside(stbl, &[b"stsd"])?.get(8..)?;
    let entry = boxes(entries).find(|b| matches!(&b.0, b"avc1" | b"avc3"))?.1;
    let mut r = Bytes(entry.get(24..)?);
    (m.width, m.height) = (r.uint(2)? as u32, r.uint(2)? as u32);
    (m.prefix, m.setup) = setup(boxes(entry.get(78..)?).find(|b| &b.0 == b"avcC")?.1)?;

    if let Some(mvex) = inside(moov, &[b"mvex"]) {
        for (_, b) in boxes(mvex).filter(|b| &b.0 == b"trex") {
            let mut r = Bytes(b.get(4..)?);
            if r.u32()? == m.track {
                r.u32()?;
                m.usual = (r.u32()?, r.u32()?, r.u32()?);
            }
        }
        return Some((m, true));
    }
    m.parts = all_samples(stbl, &m)?;
    Some((m, false))
}
/// Where the first edit starts in the media: files with reordered pictures start later than zero.
fn first_edit(b: &[u8]) -> Option<i64> {
    let mut r = Bytes(b);
    let (version, _) = r.full()?;
    for _ in 0..r.u32()? {
        let time = if version == 0 {
            r.take(4)?;
            i64::from(r.u32()? as i32)
        } else {
            r.take(8)?;
            r.uint(8)? as i64
        };
        r.take(4)?;
        // -1 is an empty stretch.
        if time >= 0 {
            return Some(time);
        }
    }
    None
}
fn setup(avcc: &[u8]) -> Option<(usize, Vec<u8>)> {
    let mut r = Bytes(avcc.get(4..)?);
    let prefix = (r.uint(1)? & 3) as usize + 1;
    let mut out = vec![];
    for mask in [0x1f, 0xff] {
        for _ in 0..r.uint(1)? & mask {
            let n = r.uint(2)? as usize;
            out.extend([0, 0, 0, 1]);
            out.extend(r.take(n)?);
        }
    }
    Some((prefix, out))
}

/// Pairs of a count and a value, written out one by one.
fn runs(b: &[u8], limit: usize) -> Option<Vec<u32>> {
    let mut r = Bytes(b.get(4..)?);
    let mut out = vec![];
    for _ in 0..r.u32()? {
        let (n, value) = (r.u32()? as usize, r.u32()?);
        out.resize((out.len() + n).min(limit), value);
    }
    Some(out)
}
/// An old file's pictures, grouped so that each part starts with a complete one.
fn all_samples(stbl: &[u8], m: &Movie) -> Option<Vec<Part>> {
    let mut r = Bytes(inside(stbl, &[b"stsz"])?.get(4..)?);
    let (same, count) = (r.u32()?, r.u32()? as usize);
    // Each one takes at least a bit of the file, so a bigger count is damage.
    if count > 5_000_000 {
        return None;
    }
    let sizes: Vec<u32> = if same > 0 { vec![same; count] } else { (0..count).map(|_| r.u32()).collect::<Option<_>>()? };
    let lengths = runs(inside(stbl, &[b"stts"])?, count)?;
    let offsets = inside(stbl, &[b"ctts"]).and_then(|b| runs(b, count)).unwrap_or_default();
    let keys: Option<Vec<u32>> = inside(stbl, &[b"stss"]).and_then(|b| {
        let mut r = Bytes(b.get(4..)?);
        (0..r.u32()?).map(|_| r.u32()).collect()
    });
    let (table, wide) = inside(stbl, &[b"stco"]).map(|b| (b, 4)).or_else(|| Some((inside(stbl, &[b"co64"])?, 8)))?;
    let mut r = Bytes(table.get(4..)?);
    let chunks: Vec<u64> = (0..r.u32()?).map(|_| r.uint(wide)).collect::<Option<_>>()?;
    let mut r = Bytes(inside(stbl, &[b"stsc"])?.get(4..)?);
    let groups: Vec<(u32, u32)> = (0..r.u32()?)
        .map(|_| {
            let g = (r.u32()?, r.u32()?);
            r.u32()?;
            Some(g)
        })
        .collect::<Option<_>>()?;

    let mut parts: Vec<Part> = vec![];
    let (mut i, mut time, mut group) = (0usize, 0i64, 0usize);
    for (c, from) in chunks.iter().enumerate() {
        while groups.get(group + 1).is_some_and(|g| g.0 as usize <= c + 1) {
            group += 1;
        }
        let mut from = *from;
        for _ in 0..groups.get(group)?.1 {
            let Some(size) = sizes.get(i) else { break };
            let key = keys.as_ref().is_none_or(|k| k.binary_search(&(i as u32 + 1)).is_ok());
            let shown = time + i64::from(offsets.get(i).copied().unwrap_or(0) as i32) - m.shift;
            let seconds = shown as f64 / m.scale;
            if key || parts.is_empty() {
                parts.push(Part { start: seconds.max(0.), from, len: 0, samples: vec![] });
            }
            let p = parts.last_mut()?;
            p.samples.push(Sample { at: usize::try_from(from.checked_sub(p.from)?).ok()?, len: *size as usize, time: seconds, key });
            from += u64::from(*size);
            p.len = from - p.from;
            time += i64::from(lengths.get(i).copied().unwrap_or(0));
            i += 1;
        }
    }
    (!parts.is_empty()).then_some(parts)
}

impl Movie {
    /// The part a moment is in.
    pub fn part_at(&self, time: f64) -> usize {
        self.parts.partition_point(|p| p.start <= time + 0.001).saturating_sub(1)
    }
    /// The pictures of a downloaded part, in decoding order.
    pub fn samples(&self, part: usize, data: &[u8]) -> Option<Vec<Sample>> {
        let known = &self.parts.get(part)?.samples;
        if !known.is_empty() {
            return Some(known.clone());
        }
        let (mut out, mut at) = (vec![], 0usize);
        while let Some((name, from, to)) = header(data, at) {
            let to = usize::try_from(to).ok()?.min(data.len());
            if &name == b"moof" {
                for (_, traf) in boxes(data.get(from..to)?).filter(|b| &b.0 == b"traf") {
                    self.fragment(traf, at, &mut out);
                }
            }
            at = to;
        }
        out.retain(|s| s.at.checked_add(s.len).is_some_and(|end| end <= data.len()));
        (!out.is_empty()).then_some(out)
    }
    fn fragment(&self, traf: &[u8], moof: usize, out: &mut Vec<Sample>) -> Option<()> {
        let mut r = Bytes(inside(traf, &[b"tfhd"])?);
        let (_, flags) = r.full()?;
        if r.u32()? != self.track {
            return None;
        }
        let has = |bit: u32| flags & bit != 0;
        if has(1) {
            r.take(8)?;
        }
        if has(2) {
            r.take(4)?;
        }
        let mut usual = self.usual;
        for (bit, v) in [(8, &mut usual.0), (0x10, &mut usual.1), (0x20, &mut usual.2)] {
            if has(bit) {
                *v = r.u32()?;
            }
        }
        let mut time = 0i64;
        if let Some(b) = inside(traf, &[b"tfdt"]) {
            let mut r = Bytes(b);
            let (version, _) = r.full()?;
            time = r.uint(if version == 0 { 4 } else { 8 })? as i64;
        }
        let mut at = moof;
        for (_, b) in boxes(traf).filter(|b| &b.0 == b"trun") {
            let mut r = Bytes(b);
            let (_, flags) = r.full()?;
            let has = |bit: u32| flags & bit != 0;
            let count = r.u32()?;
            if has(1) {
                at = moof.checked_add_signed(r.u32()? as i32 as isize)?;
            }
            let first = if has(4) { Some(r.u32()?) } else { None };
            for i in 0..count {
                let length = if has(0x100) { r.u32()? } else { usual.0 };
                let len = if has(0x200) { r.u32()? } else { usual.1 } as usize;
                let own = if has(0x400) { r.u32()? } else { usual.2 };
                let offset = if has(0x800) { r.u32()? as i32 } else { 0 };
                let own = first.filter(|_| i == 0).unwrap_or(own);
                let shown = (time + i64::from(offset) - self.shift) as f64 / self.scale;
                out.push(Sample { at, len, time: shown, key: own & 0x1_0000 == 0 });
                (time, at) = (time + i64::from(length), at.checked_add(len)?);
            }
        }
        Some(())
    }
    /// A picture as decoders take it: start codes instead of lengths, and the setup before a complete one.
    pub fn picture(&self, sample: &Sample, data: &[u8]) -> Vec<u8> {
        let mut r = Bytes(data.get(sample.at..sample.at + sample.len).unwrap_or_default());
        let mut out = Vec::with_capacity(sample.len + self.setup.len() + 16);
        if sample.key {
            out.extend(&self.setup);
        }
        while let Some(piece) = r.uint(self.prefix).and_then(|n| r.take(n as usize)) {
            out.extend([0, 0, 0, 1]);
            out.extend(piece);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
        let body = parts.concat();
        [&(body.len() as u32 + 8).to_be_bytes()[..], name, &body].concat()
    }
    fn n(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    fn moov(stbl: &[&[u8]], extra: &[u8]) -> Vec<u8> {
        let avcc = b(b"avcC", &[&[1, 100, 0, 40, 0xff, 0xe1, 0, 2, 0x67, 9, 1, 0, 1, 0x68]]);
        let mut entry = vec![0; 78];
        entry[24..28].copy_from_slice(&[7, 128, 4, 56]);
        let stsd = b(b"stsd", &[&n(&[0, 1]), &b(b"avc1", &[&entry, &avcc])]);
        let mut tables = vec![&stsd[..]];
        tables.extend(stbl);
        let mdia = b(b"mdia", &[&b(b"mdhd", &[&n(&[0, 0, 0, 1000, 0, 0])]), &b(b"hdlr", &[&n(&[0, 0]), b"vide"]), &b(b"minf", &[&b(b"stbl", &tables)])]);
        let edit = b(b"edts", &[&b(b"elst", &[&n(&[0, 2, 100, u32::MAX, 0, 0, 80, 0])])]);
        b(b"moov", &[&b(b"trak", &[&b(b"tkhd", &[&n(&[0, 0, 0, 1])]), &edit, &mdia]), extra])
    }

    #[test]
    fn fragments() {
        let trex = b(b"mvex", &[&b(b"trex", &[&n(&[0, 1, 1, 40, 0, 0x1_0000])])]);
        let sidx = b(b"sidx", &[&n(&[0, 1, 1000, 80, 0, 2]), &n(&[500, 2000, 0, 600, 2000, 0])]);
        let file = [b(b"ftyp", &[b"dash"]), moov(&[], &trex), sidx].concat();
        assert_eq!(open(&file[..40]).unwrap(), Head::Need(file.len() as u64 - 56));
        let Head::Movie(m) = open(&file).unwrap() else { panic!() };
        assert_eq!((m.width, m.height, m.setup.as_slice()), (1920, 1080, &[0, 0, 0, 1, 0x67, 9, 0, 0, 0, 1, 0x68][..]));
        let places: Vec<_> = m.parts.iter().map(|p| (p.start, p.from, p.len)).collect();
        assert_eq!(places, [(0., file.len() as u64, 500), (2., file.len() as u64 + 500, 600)]);
        assert_eq!([0., 1.99, 2., 99.].map(|t| m.part_at(t)), [0, 0, 1, 1]);

        // Three pictures, of which the third is shown before the second.
        let trun = |offset| b(b"trun", &[&n(&[0xa05, 3, offset, 0]), &n(&[7, 80, 6, 160, 5, 40])]);
        let moof = |offset| b(b"moof", &[&b(b"traf", &[&b(b"tfhd", &[&n(&[0, 1])]), &b(b"tfdt", &[&n(&[0, 2000])]), &trun(offset)])]);
        let head = moof(moof(0).len() as u32 + 8);
        let data = [head.clone(), b(b"mdat", &[&[0, 0, 0, 3, 1, 2, 3], &[0, 0, 0, 2, 4, 5], &[0, 0, 0, 1, 6]])].concat();
        let s = m.samples(1, &data).unwrap();
        assert_eq!(s.iter().map(|s| (s.time, s.key)).collect::<Vec<_>>(), [(2., true), (2.12, false), (2.04, false)]);
        assert_eq!(m.picture(&s[0], &data), [&m.setup[..], &[0, 0, 0, 1, 1, 2, 3]].concat());
        assert_eq!(m.picture(&s[2], &data), [0, 0, 0, 1, 6]);
        assert!(m.samples(1, &data[..data.len() - 1]).unwrap().len() == 2, "a cut-off picture is left out");
    }

    #[test]
    fn old_files() {
        let tables = [
            b(b"stts", &[&n(&[0, 1, 5, 40])]),
            b(b"stss", &[&n(&[0, 2, 1, 4])]),
            b(b"stsz", &[&n(&[0, 0, 5, 10, 11, 12, 13, 14])]),
            b(b"stsc", &[&n(&[0, 2, 1, 2, 1, 2, 1, 1])]),
            b(b"stco", &[&n(&[0, 4, 1000, 2000, 3000, 4000])]),
        ];
        let tables: Vec<&[u8]> = tables.iter().map(Vec::as_slice).collect();
        let Head::Movie(m) = open(&moov(&tables, &[])).unwrap() else { panic!() };
        let got: Vec<_> = m.parts.iter().map(|p| (p.from, p.len, p.samples.iter().map(|s| (s.at, s.len)).collect::<Vec<_>>())).collect();
        assert_eq!(got, [(1000, 1012, vec![(0, 10), (10, 11), (1000, 12)]), (3000, 1014, vec![(0, 13), (1000, 14)])]);
        assert!((m.parts[1].start - 0.04).abs() < 1e-9);
    }

    #[test]
    fn damage_is_refused() {
        assert!(open(&b(b"moof", &[])).is_err());
        assert!(open(&b(b"moov", &[&b(b"trak", &[])])).is_err());
        assert_eq!(open(&[]).unwrap(), Head::Need(4096));
    }
}
