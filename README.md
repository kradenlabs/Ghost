# Ghost 1.0.0

Kraden Labs · Windows x64

Run Ghost.exe as a regular user. Ghost uses the Microsoft Edge WebView2 Runtime and keeps its webview profile under LocalAppData/Kraden Labs/Ghost. All UI resources are embedded. There is no account, analytics service or remote content.

## Getting started

- Select a volume on Overview and click Scan drive, or choose a specific folder. The scan can be paused, resumed or stopped. Starting another scan replaces the previous in-memory index.
- Open File explorer after scanning. Click a heading to sort, use Ctrl+F to search names, and open Filters for extension, size and local modification dates. Dates include both selected days. Select a row to inspect metadata and reveal the item in Windows File Explorer.
- Open Duplicates and click Find duplicates for an optional SHA-256 pass over equal-size candidates. The default size sort keeps matching hashes together. Matching content does not prove that copies can be safely removed. Hard links may share physical space.
- Memory refreshes every two seconds. Filter by process name to inspect working sets. Shared pages may appear in multiple processes.
- Scanning is read-only. Ghost provides no move, cleanup or delete operation. Review any action you take in File Explorer separately.

## Interpreting results

The dashboard uses volume capacity and available space. The category chart sums logical file sizes from the scan. Units use powers of 1024. Folder totals include descendants. Reparse points are listed without following them. Skipped counts include reparse points and access errors. Offline and recall-on-access candidates are excluded from hashing. Files can change during a scan. Rescan to update the snapshot.

Hidden and System use Windows attributes. Important is a precautionary label for sensitive paths and file types. Temporary files, caches and possible leftovers are identified by common names, locations and extensions. Files in active use can match those rules. Large items start at 100 MiB.

## Build and verification

Use Rust stable x64 MSVC, Visual Studio Build Tools with C++ support, and a Windows SDK. Run from this directory.

```powershell
cargo build --release --locked
cargo test --release --locked -- --include-ignored --nocapture
```

The executable is target/release/Ghost.exe. Tests create a small fixture under target and include an optional one-million-entry synthetic sort and search benchmark. Real drive throughput depends on the disk, filesystem, permissions and workload. The file index and SHA-256 candidate map scale with the number of items.


## Installer

`installer.iss` builds a per-user Windows x64 installer with Inno Setup. It expects `target/release/Ghost.exe` and `target/release/WebView2Loader.dll`. The latter is required for GNU builds; copy the x64 loader from the matching `webview2-com-sys` crate into that directory before compiling the installer. The installer creates a Start menu shortcut and an optional desktop shortcut. Microsoft Edge WebView2 Runtime must already be installed.
