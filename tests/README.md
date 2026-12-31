# tests

- [golden.rs](golden.rs) pins the synthetic IUPAC FASTA golden vector, its record index, committed
  corrupt and truncated vectors, every byte flip, every truncation, empty and generic roundtrips,
  thread-count determinism, and multi-block FASTA splitting.
- [cli.rs](cli.rs) exercises compress, decompress, test, and info through the binary, including atomic
  output behavior on corrupt input and usage versus I/O exit codes.
- [codec.rs](codec.rs) pins the exact FASTA stream codec payload for a uniform block, covers raw
  fallback, padding bits, RNA alphabet selection, malformed payload rejection, varint boundaries, and
  a roundtrip corpus with FASTA record extraction.
- [vectors](vectors) holds the committed golden inputs and archives.

## Golden vectors

| File | Bytes | SHA-256 |
|---|---|---|
| `vectors/iupac.fa` | 304 | `65cc888d7fca2a3bc2193cd772bfa20400e7cc5e36ed8d67b1b5f545dac8b7ce` |
| `vectors/iupac.fa.hlx` | 541 | `f47a674d3b97a840dec4ee38161b87183341904b0825b0aea2420ffff8f7ff79` |
| `vectors/iupac-flip-20.hlx` | 541 | `ff483c0a4d51bbdff53ab95011597d142f1d6572b255664dab768cebc777f57f` |
| `vectors/iupac-flip-30.hlx` | 541 | `e381fa519f6de4681879159b43bd03b62abe6bed9fc4fa1f295b4e6bd8acdd6b` |
| `vectors/iupac-truncated.hlx` | 100 | `d375511916d9f706ce15307874cfc1a5d28268300d909fac2a8d6cf8fcb26afe` |

The synthetic input covers every IUPAC ambiguity code, lowercase bases, gaps, LF and CRLF line
endings, an empty sequence line, an empty record, irregular wrapping, a long header, and a final line
without a terminator.
