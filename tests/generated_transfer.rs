use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const SEED: u64 = 0x6a09_e667_f3bc_c909;
// Exercise the engine's current 1 MiB transfer boundary without exposing a private constant.
const MIB: usize = 1024 * 1024;
const SIZES: [usize; 9] = [0, 1, 1023, 1024, 1025, MIB - 1, MIB, MIB + 1, 2 * MIB + 17];

fn bytes(size: usize) -> Vec<u8> {
    // SplitMix64, written little-endian. Each fixture can be regenerated independently.
    let mut state = SEED ^ size as u64;
    let mut output = vec![0; size];
    for part in output.chunks_mut(8) {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        part.copy_from_slice(&(z ^ (z >> 31)).to_le_bytes()[..part.len()]);
    }
    output
}

fn run(queue: &Path, workers: &str, args: &[&str], exit: i32) -> BTreeMap<String, Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_copycrate"))
        .arg(queue)
        .args(["--workers", workers, "--retries", "0"])
        .args(args)
        .output()
        .expect("launch Cargo-built Fluxit CLI");
    assert_eq!(
        output.status.code(),
        Some(exit),
        "seed={SEED:#x}, workers={workers}, args={args:?}: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let rows: Vec<Value> = serde_json::from_slice(&output.stdout).expect("valid JSON report");
    assert_eq!(rows.len(), SIZES.len() * 2);
    let mut keyed = BTreeMap::new();
    for row in rows {
        let key = row["target"].as_str().expect("target path").to_owned();
        let mut components = Path::new(&key).components().rev();
        let name = components.next().unwrap().as_os_str();
        let destination = components.next().unwrap().as_os_str();
        let relative = Path::new(destination).join(name);
        assert!(
            keyed
                .insert(relative.to_string_lossy().into_owned(), row)
                .is_none(),
            "duplicate report target: {key}"
        );
    }
    keyed
}

#[test]
fn generated_boundary_payloads_copy_verify_and_preserve_mismatched_target() {
    let scratch = tempfile::tempdir().unwrap();
    let input = scratch.path().join("source");
    let dests = ["one", "two"].map(|name| scratch.path().join(name));
    let queue = scratch.path().join("queue.json");
    for dir in [&input, &dests[0], &dests[1]] {
        fs::create_dir(dir).unwrap();
    }
    let fixtures: Vec<_> = SIZES
        .into_iter()
        .map(|size| {
            let source = input.join(format!("pâté {size:07}.bin"));
            let expected = bytes(size);
            fs::write(&source, &expected).unwrap();
            (source, expected)
        })
        .collect();
    let sources: Vec<_> = fixtures.iter().map(|(source, _)| source).collect();
    fs::write(
        &queue,
        serde_json::to_vec(&json!({"files": sources, "destinations": dests})).unwrap(),
    )
    .unwrap();

    let results = run(&queue, "4", &[], 0);
    let mut mtimes = BTreeMap::new();
    for (source, expected) in &fixtures {
        for dest in &dests {
            let name = source.file_name().unwrap();
            let path = dest.join(name);
            assert_eq!(fs::read(&path).unwrap(), *expected, "{path:?}");
            let relative = Path::new(dest.file_name().unwrap()).join(name);
            let row = &results[relative.to_str().unwrap()];
            assert_eq!(row["status"], "copied", "{path:?}");
            assert_eq!(row["bytes"], expected.len(), "{path:?}");
            assert_eq!(
                row["blake3"],
                blake3::hash(expected).to_hex().as_str(),
                "{path:?}"
            );
            mtimes.insert(
                path.clone(),
                fs::metadata(&path).unwrap().modified().unwrap(),
            );
        }
    }

    let (last_source, last_payload) = fixtures.last().unwrap();
    let changed = dests[0].join(last_source.file_name().unwrap());
    let mut different = last_payload.clone();
    *different.last_mut().unwrap() ^= 0x80;
    fs::write(&changed, &different).unwrap();
    mtimes.insert(
        changed.clone(),
        fs::metadata(&changed).unwrap().modified().unwrap(),
    );

    let results = run(&queue, "1", &["--accept-verified-existing"], 1);
    for (source, expected) in &fixtures {
        assert_eq!(fs::read(source).unwrap(), *expected, "{source:?}");
        for dest in &dests {
            let name = source.file_name().unwrap();
            let path = dest.join(name);
            let relative = Path::new(dest.file_name().unwrap()).join(name);
            let row = &results[relative.to_str().unwrap()];
            assert_eq!(
                fs::metadata(&path).unwrap().modified().unwrap(),
                mtimes[&path],
                "{path:?}"
            );
            if path == changed {
                assert_eq!(row["status"], "failed", "{row}");
                assert_eq!(fs::read(&path).unwrap(), different, "{path:?}");
            } else {
                assert_eq!(row["status"], "verified-existing", "{row}");
                assert_eq!(row["bytes"], expected.len(), "{path:?}");
                assert_eq!(
                    row["blake3"],
                    blake3::hash(expected).to_hex().as_str(),
                    "{path:?}"
                );
                assert_eq!(fs::read(&path).unwrap(), *expected, "{path:?}");
            }
        }
    }
    for dest in dests {
        assert_eq!(
            fs::read_dir(&dest).unwrap().count(),
            SIZES.len(),
            "{dest:?}"
        );
    }
}
