mod layout;
pub mod reader;
pub mod writer;

pub use layout::MAX_METADATA_BYTES;
pub use reader::{Archive, Selector, VerifyReport};
pub use writer::{
    MAX_FASTQ_RECORD_BYTES, MAX_LINE_BYTES, MAX_THREADS, Options, Summary, validate_threads,
};
