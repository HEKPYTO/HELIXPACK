#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() < 9 {
        return;
    }
    let codec = u32::from(data[0] % 4);
    let raw_len = u64::from_le_bytes([
        data[1], data[2], data[3], data[4], data[5], data[6], data[7], data[8],
    ]);
    if raw_len > 16 * 1024 * 1024 {
        return;
    }
    let _ = helixpack::codec::decode_block(codec, &data[9..], raw_len, 0);
});
