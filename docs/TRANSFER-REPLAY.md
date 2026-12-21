# Transfer replay: locked source, Stop, and restart

Run from this checkout on Windows:

```powershell
cargo test --locked --offline --test transfer_replay
cargo test --locked --offline --release --test transfer_replay
```

**Scenario:** `transfer-replay/locked-source-stop-reopen/v1`, based on the Fluxit beta.3 tree at `718746a28a05d204e3caffd870cb978bdef515c6`. The adapter launches the CLI built by Cargo from the current checkout. It does not launch the desktop app or use the installed or published CLI. The fixed seed is the two literal payloads in the test, checked byte for byte; the recovered target is also checked against the BLAKE3 of its literal payload.

| Order / process epoch | Event and source | Required result |
|---|---|---|
| 1 | The fixture opens `pending.txt` with Win32 sharing disabled, then starts the two-row queue. | Job 0 copies. Job 1 gets Windows sharing error 32 and produces a retryable receipt. The fixture saves that receipt and closes the lock. |
| 2 | A new process starts from the first receipt with both Pause and Stop marker files already present. | Stop wins. Only job 1 starts. It is marked stopped; no new output file exists. A continuation receipt carries the historical success unmodified and identifies it as not reverified. |
| 3 | A new process receives the continuation receipt with a reordered queue that has the same row count. | It rejects the mismatch before writing. |
| 4 | A new process uses the continuation receipt and the original queue, without marker options. | Only job 1 starts. Its result matches the expected bytes and digest. Job 0 still has its original bytes and modification time. Both old receipts and both inputs are unchanged. |

Every process uses one worker and zero automatic retries. The controller advances only after the previous process exits. A 15-second process watchdog is a failure bound, not an event clock. It kills and reaps a hung CLI. If the small fixture fills a capture pipe instead of exiting, that is also a test failure. CLI and fixture effects are restricted to a fresh temporary directory that the test removes on exit; they do not need any service, credentials, special drive, or network access. Receipts are data consumed by the CLI, not executable instructions.

This is a native sharing violation and a real CLI stop/restart. It does not measure timing, release-binary parity, a mid-file kill, a network disconnect, power loss, parallel worker races, or desktop behavior. The test is intentionally Windows-only. Duplicate receipts and other malformed inputs are covered separately in `tests/cli.rs`.
