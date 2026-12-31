#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let path = std::env::temp_dir().join(format!("helixpack-fuzz-{}.hlx", std::process::id()));
    if std::fs::write(&path, data).is_err() {
        return;
    }
    if let Ok(mut archive) = helixpack::archive::Archive::open(&path) {
        let _ = archive.verify();
        if archive.record_count() > 0 {
            let _ = archive.read_record(helixpack::archive::Selector::Ordinal(0));
        }
    }
    let _ = std::fs::remove_file(&path);
});
