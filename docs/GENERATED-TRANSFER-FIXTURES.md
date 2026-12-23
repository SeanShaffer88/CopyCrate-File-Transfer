# Generated transfer fixtures

Run the exact CLI built from this checkout:

```powershell
cargo test --locked --offline --test generated_transfer
```

The test creates nine deterministic binary payloads in a temporary directory. It uses SplitMix64 with a fixed seed (`0x6a09e667f3bcc909`) and a size-based starting state. Sizes cover empty and single-byte files, the 1 KiB digest chunk boundary, both sides of the 1 MiB transfer buffer, and multiple buffers plus an unaligned tail. Synthetic filenames include a space and a non-ASCII character. No existing files, attached devices, services, or user data are needed.

The real CLI copies all nine files to two destinations with four workers. The test checks the 18 destination files byte for byte, together with their reported sizes and digests. It then changes only the last byte of one target and runs the CLI again with one worker and existing-file verification. It expects one failure and 17 verified-existing rows, no rewritten timestamps, no extra output files, and no source changes. It checks outcomes by target path rather than assuming a thread completion order. Failing assertions identify the target and the generator is reproducible without storing binary fixtures in Git.

The fixture validates file contents across byte boundaries and existing-target behavior. It does not measure throughput, fault recovery, disk flush durability, Explorer integration, or GUI behavior. The report-digest oracle uses BLAKE3 like the product, so the independent equality check is the file byte comparison, not a separate implementation of BLAKE3.
