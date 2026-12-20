# Progress event stream

Run `copycrate.exe queue.json --progress-json`. The final report still goes to standard output. Read standard output and standard error concurrently if using pipes. Standard error contains JSON Lines after argument parsing; invalid CLI arguments still print normal usage errors. The stream is opt-in and can contain private paths and error text.

Each event adds `schema: 1` and an `event` label. Ignore unknown fields and event kinds. Event order is maintained within a transfer attempt. Separate transfers may interleave.

- `scan-start` / `scan-end`: planning begins or succeeds. Scan end gives numbers of planned file and directory rows (including separate destinations).
- `retry-selection`: emitted only with `--retry-failed`. Gives `selected` and `skipped_not_reverified`. Scan counts still describe the full plan; only selected IDs emit job events.
- `job-start`: file transfer ID and exact source/target. IDs are unique within the run. Directory rows emit `job-end` only.
- `phase-start`, `phase-progress`, `phase-end`: ID, attempt (starts at 1), phase label, bytes processed for that specific pass, and expected bytes observed at phase start. In-progress updates are limited to roughly one per 150 ms per active phase. Short passes may emit only start/end.
- Copy writes the staging file and flushes it. Verification reads staging, existing targets, or the source, depending on the operation. Verification counters restart for each pass. An interrupted or failed phase may not emit an end event.
- `retry`: the failed attempt number and reason. This means a bounded automatic retry is scheduled.
- `job-end`: the final report row for this ID, including status and an error for failures. Only this event with a success status confirms that a file was committed or an existing file independently verified. Other destinations can succeed when one fails. A directory labeled `existing-directory` is not a claim about its contents.
- `fatal`: the command could not complete processing or produce the report. Callers must also check the process exit code.

Example phase-only record: `{"schema":1,"event":"phase-end","id":3,"attempt":1,"phase":"verify-staged","bytes":1024,"expected_bytes":1024}`. This is **not** a completed copy and does not set overall progress to 100%. Expected bytes are a snapshot, not an ETA guarantee. Do not add phase counters across retries or display an ETA based on assumed hashing speed.
