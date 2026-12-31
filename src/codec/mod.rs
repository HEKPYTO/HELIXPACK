use std::borrow::Cow;

use crate::error::Error;

pub const CODEC_RAW: u32 = 0;
pub const CODEC_FASTA_STREAM_V1: u32 = 1;
pub const CODEC_FASTQ_STREAM_V1: u32 = 2;

pub fn validate_codec_id(codec_id: u32, is_fasta: bool) -> Result<(), Error> {
    match codec_id {
        CODEC_RAW => Ok(()),
        CODEC_FASTA_STREAM_V1 if is_fasta => Ok(()),
        CODEC_FASTA_STREAM_V1 => Err(Error::InvalidLayout(
            "FASTA stream codec used with non-FASTA content",
        )),
        other => Err(Error::UnsupportedCodec(other)),
    }
}

pub fn decode_block<'a>(
    codec_id: u32,
    stored: &'a [u8],
    raw_len: u64,
    block_index: u64,
) -> Result<Cow<'a, [u8]>, Error> {
    match codec_id {
        CODEC_RAW => {
            if stored.len() as u64 != raw_len {
                return Err(Error::CorruptBlock {
                    block: block_index,
                    reason: "raw block length mismatch",
                });
            }
            Ok(Cow::Borrowed(stored))
        }
        CODEC_FASTA_STREAM_V1 => Err(Error::UnsupportedCodec(CODEC_FASTA_STREAM_V1)),
        CODEC_FASTQ_STREAM_V1 => Err(Error::UnsupportedCodec(CODEC_FASTQ_STREAM_V1)),
        other => Err(Error::UnsupportedCodec(other)),
    }
}
