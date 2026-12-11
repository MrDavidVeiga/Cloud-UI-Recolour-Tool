//! RefPack ("QFS") compressor for Sims 3 DBPF resources, built in so
//! package generation needs no external refpack_pipe executable.
//!
//! Port of the compressor s3pe/s3pi use when saving new or edited resources
//! (`Tiger.DBPFCompression`, level 5, in s3pi's `Package/Compression.cs`).
//! It follows the original step by step — same match search, same match
//! tracker and same chunk encoding — so a resource compressed here has the
//! same bytes, and therefore the same size, as one compressed by s3pe.

use std::collections::HashMap;

/// Same parameters as `Tiger.DBPFCompression(5)`, the level s3pe uses.
const BRUTE_FORCE_LENGTH: usize = 16;
const BLOCK_INTERVAL: usize = 1;
const LOOKUP_START: usize = 16;
const WINDOW_LENGTH: usize = 131_000;
const BUCKET_DEPTH: usize = 5;
const MAX_COPY: usize = 1028;

/// Compresses `data` like s3pe. Returns `None` when s3pe would store the
/// resource uncompressed (fewer than 16 bytes, larger than 4 GiB, or when
/// compression does not save at least 6 bytes).
pub fn compress(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 16 || data.len() as u64 > u32::MAX as u64 {
        return None;
    }
    Compressor {
        data,
        tracker: DeepMatchTracker::new(BLOCK_INTERVAL, LOOKUP_START, WINDOW_LENGTH, BUCKET_DEPTH),
        sequence_source: 0,
        sequence_length: 0,
        sequence_dest: 0,
        sequence_found: false,
    }
    .run()
}

struct Compressor<'a> {
    data: &'a [u8],
    tracker: DeepMatchTracker,
    sequence_source: usize,
    sequence_length: usize,
    sequence_dest: usize,
    sequence_found: bool,
}

impl Compressor<'_> {
    fn run(&mut self) -> Option<Vec<u8>> {
        let data = self.data;
        let len = data.len();
        let mut chunks: Vec<u8> = Vec::with_capacity(len / 2);
        let mut end_is_valid = false;
        let mut compressed_idx = 0usize;
        let mut last_byte_stored = 0usize;

        while compressed_idx < len {
            if len - compressed_idx < 4 {
                // Just copy the rest.
                let rest = len - compressed_idx;
                chunks.push((0xFC | rest) as u8);
                chunks.extend_from_slice(&data[compressed_idx..]);
                compressed_idx += rest;
                end_is_valid = true;
                continue;
            }

            while compressed_idx + 3 > last_byte_stored {
                self.tracker.add_value(data[last_byte_stored]);
                last_byte_stored += 1;
            }

            // Search ahead in blocks of 4 bytes until a match is found,
            // keeping the best one.
            self.sequence_source = 0;
            self.sequence_length = 0;
            self.sequence_dest = usize::MAX;
            self.sequence_found = false;
            loop {
                for _ in 0..4 {
                    if last_byte_stored < len {
                        self.tracker.add_value(data[last_byte_stored]);
                        last_byte_stored += 1;
                    }
                    self.find_sequence(last_byte_stored - 4);
                }
                if self.sequence_found || last_byte_stored + 4 > len {
                    break;
                }
            }

            if !self.sequence_found {
                self.sequence_dest = len;
            }

            // Literal runs (multiples of 4, up to 112) before the match.
            while self.sequence_dest - compressed_idx >= 4 {
                let to_copy = ((self.sequence_dest - compressed_idx) & !3).min(112);
                chunks.push((0xE0 | ((to_copy >> 2) - 1)) as u8);
                chunks.extend_from_slice(&data[compressed_idx..compressed_idx + to_copy]);
                compressed_idx += to_copy;
            }

            if self.sequence_found {
                while self.sequence_length > 0 {
                    let this_length = self.sequence_length.min(MAX_COPY);
                    self.sequence_length -= this_length;

                    let offset = self.sequence_dest - self.sequence_source - 1;
                    let read_bytes = self.sequence_dest - compressed_idx;

                    self.sequence_source += this_length;
                    self.sequence_dest += this_length;

                    if this_length > 67 || offset > 16383 {
                        chunks.push(
                            (0xC0
                                | read_bytes
                                | (((this_length - 5) >> 6) & 0x0C)
                                | ((offset >> 12) & 0x10)) as u8,
                        );
                        chunks.push(((offset >> 8) & 0xFF) as u8);
                        chunks.push((offset & 0xFF) as u8);
                        chunks.push(((this_length - 5) & 0xFF) as u8);
                    } else if this_length > 10 || offset > 1023 {
                        chunks.push((0x80 | ((this_length - 4) & 0x3F)) as u8);
                        chunks.push((((read_bytes << 6) & 0xC0) | ((offset >> 8) & 0x3F)) as u8);
                        chunks.push((offset & 0xFF) as u8);
                    } else {
                        chunks.push(
                            ((read_bytes & 0x3)
                                | (((this_length - 3) << 2) & 0x1C)
                                | ((offset >> 3) & 0x60)) as u8,
                        );
                        chunks.push((offset & 0xFF) as u8);
                    }
                    chunks.extend_from_slice(&data[compressed_idx..compressed_idx + read_bytes]);
                    compressed_idx += this_length + read_bytes;
                }
            }
        }

        if chunks.len() + 6 >= len {
            return None;
        }
        let mut out = Vec::with_capacity(chunks.len() + 7);
        if len > 0xFF_FFFF {
            // Large-data bit: 4-byte uncompressed length.
            out.extend_from_slice(&[0x90, 0xFB]);
            out.extend_from_slice(&(len as u32).to_be_bytes());
        } else {
            out.extend_from_slice(&[0x10, 0xFB]);
            out.extend_from_slice(&(len as u32).to_be_bytes()[1..]);
        }
        out.extend_from_slice(&chunks);
        if !end_is_valid {
            out.push(0xFC);
        }
        Some(out)
    }

    fn find_sequence(&mut self, start_index: usize) {
        let data = self.data;
        // Straight brute force over the previous bytes first.
        let end = start_index.min(BRUTE_FORCE_LENGTH);
        let search_for = data[start_index];
        let mut back = 1usize;
        while back <= end && self.sequence_length < MAX_COPY {
            let source = start_index - back;
            if data[source] == search_for {
                let run = self.find_run_length(source, start_index);
                let skip = run <= self.sequence_length
                    || run < 3
                    || (run < 4 && back >= 1024)
                    || (run < 5 && back >= 16384);
                if !skip {
                    self.sequence_found = true;
                    self.sequence_source = source;
                    self.sequence_length = run;
                    self.sequence_dest = start_index;
                }
            }
            back += 1;
        }

        // Then the hashed look-up table. As in the original, every listed
        // location of at least 5 bytes replaces the current match.
        if self.sequence_length < MAX_COPY {
            if let Some(mut location) = self.tracker.find_match() {
                loop {
                    let run = self.find_run_length(location, start_index);
                    if run >= 5 {
                        self.sequence_found = true;
                        self.sequence_source = location;
                        self.sequence_length = run;
                        self.sequence_dest = start_index;
                    }
                    if self.sequence_length >= MAX_COPY {
                        break;
                    }
                    match self.tracker.next_match() {
                        Some(next) => location = next,
                        None => break,
                    }
                }
            }
        }
    }

    fn find_run_length(&self, source: usize, dest: usize) -> usize {
        let data = self.data;
        let mut end_source = source + 1;
        let mut end_dest = dest + 1;
        while end_dest < data.len() && data[end_source] == data[end_dest] && end_dest - dest < MAX_COPY {
            end_source += 1;
            end_dest += 1;
        }
        end_dest - dest
    }
}

/// `DeepMatchTracker` from the original: a hash of the last four bytes to
/// up to `bucket_depth` recent locations, filled with a short delay and
/// trimmed as the window moves on.
struct DeepMatchTracker {
    bucket_depth: usize,
    running_value: u32,
    interval: usize,
    rolling_interval: usize,
    queue_length: usize,
    pending_values: Vec<u32>,
    pending_offset: usize,
    data_length: i64,
    window_start: i64,
    initialized: bool,
    inserted_values: Vec<u32>,
    insert_location: usize,
    lookup_table: HashMap<u32, Vec<i64>>,
    current_match: Option<u32>,
    current_match_index: usize,
}

impl DeepMatchTracker {
    fn new(block_interval: usize, lookup_start: usize, window_length: usize, bucket_depth: usize) -> Self {
        let pending_len = lookup_start / block_interval;
        let inserted_len = window_length / block_interval - lookup_start / block_interval;
        Self {
            bucket_depth,
            running_value: 0,
            interval: block_interval,
            rolling_interval: 0,
            queue_length: pending_len * block_interval,
            pending_values: vec![0; pending_len],
            pending_offset: 0,
            data_length: 0,
            window_start: -(((inserted_len + pending_len) * block_interval) as i64) - 4,
            initialized: false,
            inserted_values: vec![0; inserted_len],
            insert_location: 0,
            lookup_table: HashMap::new(),
            current_match: None,
            current_match_index: 0,
        }
    }

    fn insert(&mut self, value: u32, location: i64) {
        // The original wraps only after passing the end; the slot it would
        // overflow on is always freed by the removal step first.
        self.inserted_values[self.insert_location] = value;
        self.insert_location += 1;
        if self.insert_location > self.inserted_values.len() {
            self.insert_location = 0;
        }
        let depth = self.bucket_depth;
        let locations = self.lookup_table.entry(value).or_default();
        if locations.len() == depth {
            locations.remove(0);
        }
        locations.push(location);
    }

    fn add_value(&mut self, value: u8) {
        if self.initialized {
            self.rolling_interval += 1;
            if self.rolling_interval == self.interval {
                self.rolling_interval = 0;
                // Drop the value the window just rolled past.
                if self.window_start > 0 {
                    if self.insert_location == self.inserted_values.len() {
                        self.insert_location = 0;
                    }
                    let old = self.inserted_values[self.insert_location];
                    if let Some(locations) = self.lookup_table.get_mut(&old) {
                        if locations.first() == Some(&self.window_start) {
                            locations.remove(0);
                            if locations.is_empty() {
                                self.lookup_table.remove(&old);
                            }
                        }
                    }
                }
                if !self.pending_values.is_empty() {
                    if self.data_length > (self.queue_length + 4) as i64 {
                        let popped = self.pending_values[self.pending_offset];
                        let location = self.data_length - self.queue_length as i64 - 4;
                        self.insert(popped, location);
                    }
                    self.pending_values[self.pending_offset] = self.running_value;
                    self.pending_offset += 1;
                    if self.pending_offset == self.pending_values.len() {
                        self.pending_offset = 0;
                    }
                } else {
                    let location = self.data_length - 4;
                    self.insert(self.running_value, location);
                }
            }
        } else {
            self.rolling_interval += 1;
            if self.rolling_interval == self.interval {
                self.rolling_interval = 0;
            }
            self.initialized = self.data_length == 3;
        }
        self.running_value = (self.running_value << 8) | value as u32;
        self.data_length += 1;
        self.window_start += 1;
    }

    fn find_match(&mut self) -> Option<usize> {
        match self.lookup_table.get(&self.running_value) {
            Some(locations) => {
                self.current_match = Some(self.running_value);
                self.current_match_index = 1;
                Some(locations[0] as usize)
            }
            None => {
                self.current_match = None;
                None
            }
        }
    }

    fn next_match(&mut self) -> Option<usize> {
        let key = self.current_match?;
        let locations = self.lookup_table.get(&key)?;
        let location = *locations.get(self.current_match_index)?;
        self.current_match_index += 1;
        Some(location as usize)
    }
}


#[cfg(test)]
mod tests {
    use super::compress;
    

    fn sample(len: usize) -> Vec<u8> {
        // Text-like data with repeats near and far, plus a pseudo-random tail.
        let mut data = Vec::with_capacity(len);
        let words: [&[u8]; 6] = [b"KBPrimerSD_tone", b"<Skin>", b"\x01\x9b\x3e\x26", b"0000", b"ramp", b"\x00\x00\x10\x00"];
        let mut seed = 0x1234_5678u32;
        while data.len() < len {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            if seed % 7 == 0 {
                data.push((seed >> 16) as u8);
            } else {
                data.extend_from_slice(words[(seed >> 8) as usize % words.len()]);
            }
        }
        data.truncate(len);
        data
    }

    #[test]
    fn round_trips_through_the_s3pi_decompressor() {
        for len in [16usize, 17, 64, 1000, 4096, 70_000, 300_000] {
            let data = sample(len);
            if let Some(packed) = compress(&data) {
                assert_eq!(&packed[..2], &[0x10, 0xFB]);
                assert!(packed.len() < data.len());
                let unpacked = uncompress_stream(&packed, packed.len(), data.len()).unwrap();
                assert_eq!(unpacked, data, "length {len}");
            }
        }
    }

    #[test]
    fn long_runs_and_large_data_use_the_four_byte_length() {
        let data = vec![0xABu8; 0x0100_0010];
        let packed = compress(&data).unwrap();
        assert_eq!(&packed[..6], &[0x90, 0xFB, 0x01, 0x00, 0x00, 0x10]);
        let unpacked = uncompress_stream(&packed, packed.len(), data.len()).unwrap();
        assert_eq!(unpacked, data);
    }

    #[test]
    fn keeps_small_or_incompressible_data_uncompressed() {
        assert!(compress(&[0u8; 15]).is_none());
        let mut seed = 7u32;
        let noise: Vec<u8> = (0..4096)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        assert!(compress(&noise).is_none());
    }

    #[test]
    fn output_is_deterministic() {
        let data = sample(50_000);
        assert_eq!(compress(&data), compress(&data));
    }

    // Test-only decompressor, ported from s3pi's Compression.cs
    // (Peter L Jones, 2009), to verify round-trips.
    /// Decompresses Sims 3 DBPF "RefPack" style chunks as used by s3pi.
    /// Ported from s3pi's Compression.cs (Peter L Jones, 2009) used in the original tool.
    fn uncompress_stream(mut input: &[u8], file_size: usize, mem_size: usize) -> Result<Vec<u8>, String> {
        if input.len() < file_size {
            return Err(format!("input shorter than declared file_size"));
        }
        input = &input[..file_size];

        // Header: read 2 bytes, then read a big-endian length field whose size depends on flags.
        if input.len() < 2 {
            return Err(format!("unexpected EOF in compression header"));
        }
        let b0 = input[0];
        // let b1 = input[1]; // unused in the original; kept for parity
        let _b1 = input[1];
        input = &input[2..];

        let datalen = if (b0 & 0x80) != 0 { 4 } else { 3 } * if (b0 & 0x01) != 0 { 2 } else { 1 };
        if input.len() < datalen {
            return Err(format!("unexpected EOF reading compressed size field"));
        }
        let mut real_size: usize = 0;
        for &b in &input[..datalen] {
            real_size = (real_size << 8) + b as usize;
        }
        input = &input[datalen..];

        if real_size != mem_size {
            return Err(format!("resource indicates uncompressed size 0x{real_size:X} but index says 0x{mem_size:X}"));
        }

        let mut out = Vec::with_capacity(mem_size);
        while !input.is_empty() {
            dechunk(&mut input, &mut out)?;
        }
        if out.len() != mem_size {
            return Err(format!(
                "decompressed 0x{:X} bytes, expected 0x{:X}",
                out.len(),
                mem_size
            ));
        }
        Ok(out)
    }

    fn dechunk(input: &mut &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        if input.is_empty() {
            return Err(format!("unexpected EOF (no packing byte)"));
        }
        let packing = input[0];
        *input = &input[1..];

        let mut copy_size: usize = 0;
        let mut copy_offset: usize = 0;
        let datalen: usize;

        if packing < 0x80 {
            // 0.......; new data 0-3; copy data 3-10; offset 1-1024
            if input.len() < 1 {
                return Err(format!("unexpected EOF in chunk header"));
            }
            let b = input[0];
            *input = &input[1..];

            datalen = (packing & 0x03) as usize;
            copy_size = (((packing >> 2) & 0x07) + 3) as usize;
            copy_offset = ((((packing as usize) << 3) & 0x300) | (b as usize)) + 1;
        } else if packing < 0xC0 {
            // 10......; new data 0-3; copy data 4-67; offset 1-16384
            if input.len() < 2 {
                return Err(format!("unexpected EOF in chunk header"));
            }
            let b0 = input[0];
            let b1 = input[1];
            *input = &input[2..];

            datalen = ((b0 >> 6) & 0x03) as usize;
            copy_size = ((packing & 0x3F) + 4) as usize;
            copy_offset = ((((b0 as usize) << 8) & 0x3F00) | (b1 as usize)) + 1;
        } else if packing < 0xE0 {
            // 110.....; new data 0-3; copy data 5-1028; offset 1-131072
            if input.len() < 3 {
                return Err(format!("unexpected EOF in chunk header"));
            }
            let b0 = input[0];
            let b1 = input[1];
            let b2 = input[2];
            *input = &input[3..];

            datalen = (packing & 0x03) as usize;
            copy_size = ((((packing as usize) << 6) & 0x300) | (b2 as usize)) + 5;
            copy_offset =
                ((((packing as usize) << 12) & 0x10000) | ((b0 as usize) << 8) | (b1 as usize)) + 1;
        } else if packing < 0xFC {
            // 11100000-11111011; uncompressed run: 4..128 bytes
            datalen = (((packing & 0x1F) as usize + 1) << 2) as usize;
        } else {
            // 111111..; uncompressed run: 0..3 bytes
            datalen = (packing & 0x03) as usize;
        }

        if datalen > 0 {
            if input.len() < datalen {
                return Err(format!("unexpected EOF reading literal data"));
            }
            out.extend_from_slice(&input[..datalen]);
            *input = &input[datalen..];
        }

        if copy_size > 0 {
            if copy_offset == 0 || copy_offset > out.len() {
                return Err(format!(
                    "invalid copy offset {copy_offset} at output pos {}",
                    out.len()
                ));
            }

            // Copy strategy: if len < offset and offset > 8, copy blocks (CopyA), else bytewise (CopyB)
            if copy_size < copy_offset && copy_offset > 8 {
                copy_a(out, copy_offset, copy_size);
            } else {
                copy_b(out, copy_offset, copy_size);
            }
        }
        Ok(())
    }

    fn copy_a(out: &mut Vec<u8>, offset: usize, mut len: usize) {
        while len > 0 {
            let chunk = offset.min(len);
            let start = out.len() - offset;
            let src = out[start..start + chunk].to_vec();
            out.extend_from_slice(&src);
            len -= chunk;
        }
    }

    fn copy_b(out: &mut Vec<u8>, offset: usize, mut len: usize) {
        while len > 0 {
            let b = out[out.len() - offset];
            out.push(b);
            len -= 1;
        }
    }
}
