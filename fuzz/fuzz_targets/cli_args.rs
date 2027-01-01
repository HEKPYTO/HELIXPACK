#![no_main]

use std::ffi::OsString;

use libfuzzer_sys::fuzz_target;

fn arg_from_bytes(bytes: &[u8]) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(bytes.to_vec())
    }
    #[cfg(not(unix))]
    {
        OsString::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

fuzz_target!(|data: &[u8]| {
    let mut args = vec![OsString::from("helixpack")];
    for part in data.split(|&byte| byte == 0) {
        args.push(arg_from_bytes(part));
    }
    let _ = helixpack::cli::parse_args(args);
});
