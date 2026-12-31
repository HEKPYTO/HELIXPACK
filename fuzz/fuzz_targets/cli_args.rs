#![no_main]

use std::ffi::OsString;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut args = vec![OsString::from("helixpack")];
    for part in data.split(|&byte| byte == 0) {
        args.push(OsString::from(String::from_utf8_lossy(part).into_owned()));
    }
    let _ = helixpack::cli::parse_args(args);
});
