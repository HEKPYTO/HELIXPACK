use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

use helixpack::archive::{
    Archive, MAX_FASTQ_RECORD_BYTES, MAX_LINE_BYTES, MAX_METADATA_BYTES, Options,
};
use helixpack::error::Error;
use helixpack::format::{
    ContentKind, FOOTER_LEN, Footer, HEADER_LEN, Header, encode_footer, encode_header,
};

struct OversizedFastaLine {
    prefix: &'static [u8],
    prefix_pos: usize,
    remaining: usize,
}

impl Read for OversizedFastaLine {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.prefix_pos < self.prefix.len() {
            let take = (self.prefix.len() - self.prefix_pos).min(buf.len());
            buf[..take].copy_from_slice(&self.prefix[self.prefix_pos..self.prefix_pos + take]);
            self.prefix_pos += take;
            return Ok(take);
        }
        if self.remaining == 0 {
            return Ok(0);
        }
        let take = self.remaining.min(buf.len());
        buf[..take].fill(b'A');
        self.remaining -= take;
        Ok(take)
    }
}

struct OversizedFastqRecord {
    prefix: &'static [u8],
    prefix_pos: usize,
    remaining_lines: usize,
    line_pos: usize,
}

impl Read for OversizedFastqRecord {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.prefix_pos < self.prefix.len() {
            let take = (self.prefix.len() - self.prefix_pos).min(buf.len());
            buf[..take].copy_from_slice(&self.prefix[self.prefix_pos..self.prefix_pos + take]);
            self.prefix_pos += take;
            return Ok(take);
        }
        let mut written = 0usize;
        while written < buf.len() && self.remaining_lines > 0 {
            if self.line_pos < MAX_LINE_BYTES - 1 {
                let take = (MAX_LINE_BYTES - 1 - self.line_pos).min(buf.len() - written);
                buf[written..written + take].fill(b'A');
                written += take;
                self.line_pos += take;
            } else {
                buf[written] = b'\n';
                written += 1;
                self.line_pos = 0;
                self.remaining_lines -= 1;
            }
        }
        Ok(written)
    }
}

#[test]
fn hostile_metadata_is_rejected_without_huge_allocation() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("hostile.hlx");
    let file_len: u64 = 320_000_108;
    let footer_offset = file_len - FOOTER_LEN as u64;
    let block_count: u64 = 10_000_000;
    let footer = Footer {
        metadata_crc32c: 0,
        block_table_offset: HEADER_LEN as u64,
        block_count,
        record_index_offset: footer_offset,
        record_count: 0,
        original_len: 0,
        digest: [0u8; 32],
    };
    let header = encode_header(Header {
        content_kind: ContentKind::Fasta,
    });
    let footer_bytes = encode_footer(&footer);
    let mut file = File::create(&path).expect("create hostile archive");
    file.set_len(file_len).expect("sparse length");
    file.seek(SeekFrom::Start(0)).expect("seek header");
    file.write_all(&header).expect("write header");
    file.seek(SeekFrom::Start(footer_offset))
        .expect("seek footer");
    file.write_all(&footer_bytes).expect("write footer");
    drop(file);

    assert!((block_count * 32) > MAX_METADATA_BYTES as u64);
    assert!(matches!(
        Archive::open(&path),
        Err(Error::InvalidLayout("metadata exceeds resource limit"))
    ));
}

#[test]
fn streaming_oversized_fasta_line_is_rejected_before_blocks() {
    let input = OversizedFastaLine {
        prefix: b">s\n",
        prefix_pos: 0,
        remaining: MAX_LINE_BYTES + 1,
    };
    let mut output = Vec::new();
    let result = Archive::create(input, &mut output, Options::default());
    assert!(matches!(
        result,
        Err(Error::InvalidLayout("input line exceeds resource limit"))
    ));
    let header = encode_header(Header {
        content_kind: ContentKind::Fasta,
    });
    assert_eq!(output.as_slice(), header.as_slice());
}

#[test]
fn streaming_oversized_fastq_record_is_rejected_before_blocks() {
    let input = OversizedFastqRecord {
        prefix: b"@r\n",
        prefix_pos: 0,
        remaining_lines: MAX_FASTQ_RECORD_BYTES / MAX_LINE_BYTES + 2,
        line_pos: 0,
    };
    let mut output = Vec::new();
    let result = Archive::create(input, &mut output, Options::default());
    assert!(matches!(
        result,
        Err(Error::InvalidLayout("FASTQ record exceeds resource limit"))
    ));
    let header = encode_header(Header {
        content_kind: ContentKind::Fastq,
    });
    assert_eq!(output.as_slice(), header.as_slice());
}
