//! Makes the `WebM` files of a web page's recorder whole. The recorder writes them
//! as it goes, so that neither the file nor its parts say how long they are.
//! Android 13 then plays the first part, half a second, and takes that for all.

use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

const HEADER: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_A966;
const DURATION: u32 = 0x4489;
const TRACKS: u32 = 0x1654_AE6B;
const TAGS: u32 = 0x1254_C367;
const CLUSTER: u32 = 0x1F43_B675;
/// These say where others are, or keep room for that; none has to be there.
const SEEK_HEAD: u32 = 0x114D_9B74;
const CUES: u32 = 0x1C53_BB6B;
const VOID: u32 = 0xEC;
/// In a cluster.
const TIMECODE: u32 = 0xE7;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;

/// How long the last picture shows, in milliseconds.
const LAST: f64 = 33.0;

/// Makes the file at this path whole, if it is one that is not. It stays as it is
/// when that fails.
pub(super) fn mend(path: &Path) {
    // Enough to tell: most files are whole already.
    let mut start = Vec::new();
    let read = File::open(path).and_then(|file| file.take(128).read_to_end(&mut start));
    if read.is_err() || !is_open(&start) {
        return;
    }
    let part = path.with_extension("part");
    let done = fs::read(path).map(|bytes| mended(&bytes)).and_then(|whole| match whole {
        Some(whole) => fs::write(&part, whole).and_then(|()| fs::rename(&part, path)),
        None => Ok(()),
    });
    if let Err(error) = done {
        log::warn!("a round video was not made whole: {error}");
        let _ = fs::remove_file(part);
    }
}

/// Whether these bytes begin a file that does not say how long it is.
fn is_open(bytes: &[u8]) -> bool {
    let Some(header) = Element::at(bytes, 0).filter(|header| header.id == HEADER) else {
        return false;
    };
    let segment = header.end().and_then(|end| Element::at(bytes, end));
    segment.is_some_and(|segment| segment.id == SEGMENT && segment.size.is_none())
}

/// The same file with the lengths it lacks; `None`: it lacks none, or is
/// something else. What a recorder that was stopped wrote in part is left out.
pub(crate) fn mended(bytes: &[u8]) -> Option<Vec<u8>> {
    if !is_open(bytes) {
        return None;
    }
    let header = Element::at(bytes, 0)?;
    let mut at = Element::at(bytes, header.end()?)?.body;
    let (mut info, mut tracks, mut tags) = (None, None, None);
    let mut clusters: Vec<Vec<u8>> = Vec::new();
    let (mut began, mut length) = (0.0, 0.0_f64);
    while let Some(element) = Element::at(bytes, at) {
        if element.id == CLUSTER {
            clusters.push(Vec::new());
            // What it holds comes next.
            at = element.body;
            continue;
        }
        let Some((end, body)) = element.end().and_then(|end| Some((end, bytes.get(element.body..end)?))) else {
            break;
        };
        match element.id {
            INFO => info = Some(body),
            TRACKS => tracks = Some(body),
            TAGS => tags = Some(body),
            SEEK_HEAD | CUES | VOID => {}
            _ => {
                match element.id {
                    TIMECODE => began = number(body),
                    SIMPLE_BLOCK => length = length.max(began + offset(body)),
                    BLOCK_GROUP => {
                        let block = Element::at(body, 0).filter(|block| block.id == BLOCK);
                        length = length.max(began + block.map_or(0.0, |block| offset(&body[block.body..])));
                    }
                    _ => {}
                }
                clusters.last_mut()?.extend_from_slice(&bytes[at..end]);
            }
        }
        at = end;
    }
    let mut known = Vec::from(info?);
    put(&mut known, DURATION, &(length + LAST).to_be_bytes());
    let mut segment = Vec::with_capacity(bytes.len() + 64);
    put(&mut segment, INFO, &known);
    put(&mut segment, TRACKS, tracks?);
    if let Some(tags) = tags {
        put(&mut segment, TAGS, tags);
    }
    for cluster in clusters.iter().filter(|cluster| !cluster.is_empty()) {
        put(&mut segment, CLUSTER, cluster);
    }
    let mut whole = Vec::from(&bytes[..header.end()?]);
    put(&mut whole, SEGMENT, &segment);
    Some(whole)
}

struct Element {
    id: u32,
    /// Where what it holds begins.
    body: usize,
    /// `None`: it does not say.
    size: Option<usize>,
}

impl Element {
    fn at(bytes: &[u8], at: usize) -> Option<Self> {
        let first = *bytes.get(at)?;
        let long = first.leading_zeros() as usize + 1;
        if long > 4 {
            return None;
        }
        let id = bytes.get(at..at + long)?.iter().fold(0, |id, byte| id << 8 | u32::from(*byte));
        let at = at + long;
        let first = *bytes.get(at)?;
        let long = first.leading_zeros() as usize + 1;
        if long > 8 {
            return None;
        }
        let size = bytes.get(at..at + long)?.iter().fold(0, |size, byte| size << 8 | u64::from(*byte));
        // The highest bit that is set only tells how long the number is.
        let most = (1_u64 << (7 * long)) - 1;
        let size = size & most;
        let size = if size == most { None } else { Some(usize::try_from(size).ok()?) };
        Some(Self { id, body: at + long, size })
    }

    fn end(&self) -> Option<usize> {
        self.body.checked_add(self.size?)
    }
}

#[allow(clippy::cast_precision_loss)]
fn number(bytes: &[u8]) -> f64 {
    bytes.iter().fold(0_u64, |number, byte| number << 8 | u64::from(*byte)) as f64
}

/// When a block is, after its cluster began: behind the number of its track, one
/// byte for so few.
fn offset(block: &[u8]) -> f64 {
    block.get(1..3).map_or(0.0, |at| f64::from(i16::from_be_bytes([at[0], at[1]])))
}

fn put(to: &mut Vec<u8>, id: u32, body: &[u8]) {
    to.extend(id.to_be_bytes().into_iter().skip_while(|byte| *byte == 0));
    to.extend((body.len() as u64 | 1 << 56).to_be_bytes());
    to.extend_from_slice(body);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// As a recorder writes it: two clusters that do not say how long they are.
    pub(crate) fn recorded() -> Vec<u8> {
        const UNKNOWN: [u8; 8] = [1, 255, 255, 255, 255, 255, 255, 255];
        let mut file = Vec::new();
        put(&mut file, HEADER, b"webm");
        file.extend(SEGMENT.to_be_bytes());
        file.extend(UNKNOWN);
        put(&mut file, INFO, &[0x2A, 0xD7, 0xB1, 0x83, 0x0F, 0x42, 0x40]);
        put(&mut file, TRACKS, b"tracks");
        for began in [0_u16, 500] {
            file.extend(CLUSTER.to_be_bytes());
            file.extend(UNKNOWN);
            put(&mut file, TIMECODE, &began.to_be_bytes());
            put(&mut file, SIMPLE_BLOCK, &[0x81, 0, 0, 0x80, 7]);
            put(&mut file, SIMPLE_BLOCK, &[0x81, 1, 0, 0, 8]);
        }
        file
    }

    /// The elements of a file that is whole, one after the other.
    fn listed(bytes: &[u8]) -> Vec<(u32, usize)> {
        let (mut at, mut all) = (0, Vec::new());
        while at < bytes.len() {
            let element = Element::at(bytes, at).unwrap();
            all.push((element.id, element.size.expect("it says how long it is")));
            at = if matches!(element.id, SEGMENT | CLUSTER | INFO) { element.body } else { element.end().unwrap() };
        }
        all
    }

    #[test]
    fn every_part_of_a_recording_says_how_long_it_is() {
        let whole = mended(&recorded()).unwrap();
        let ids: Vec<u32> = listed(&whole).into_iter().map(|(id, _)| id).collect();
        let cluster = [CLUSTER, TIMECODE, SIMPLE_BLOCK, SIMPLE_BLOCK];
        assert_eq!(ids, [&[HEADER, SEGMENT, INFO, 0x002A_D7B1, DURATION, TRACKS], &cluster[..], &cluster[..]].concat());
        let duration = whole.windows(3).position(|at| at == [0x44, 0x89, 1]).unwrap() + 10;
        assert_eq!(f64::from_be_bytes(whole[duration..duration + 8].try_into().unwrap()), 756.0 + LAST);
        assert_eq!(mended(&whole), None, "once is enough");
    }

    #[test]
    fn a_recording_cut_short_keeps_what_is_whole() {
        let mut bytes = recorded();
        bytes.truncate(bytes.len() - 2);
        let whole = mended(&bytes).unwrap();
        assert_eq!(listed(&whole).iter().filter(|(id, _)| *id == SIMPLE_BLOCK).count(), 3);
    }

    #[test]
    fn other_files_stay_as_they_are() {
        for bytes in [&b""[..], b"round video", b"\0\0\0\x18ftypmp42", &recorded()[..14]] {
            assert_eq!(mended(bytes), None);
        }
    }
}
