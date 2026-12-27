# ardia-omnibox

Shared address bar logic for the desktop app and the phones: URL parsing and safety, search engines, bangs and suggestion ranking.

## Local read cache

`local_store::LocalStore` keeps a profile's history and bookmarks (address, title, visit and typed counts, last visit, bookmark flag, favicon address) in `omnibox-cache.sqlite`, so suggestions can be answered before Chromium starts. The desktop and phone apps don't call it yet (#17779). It holds no page text.

- `query_instant` reads memory only and never waits for the disk. `open` and every write use the disk, so call them off the main thread.
- The file is a copy that can always be rebuilt. One that is damaged, or that another version wrote, is deleted instead of set aside, so old history isn't left behind.
- When the disk refuses a delete, the file is removed and the cache goes on in memory until the next launch. The call still returns the error.
- `delete_since` forgets a page's whole count when its last visit is in the range, because the cache doesn't keep single visits. Send that page's remaining history again afterwards.
- `delete_host` covers the host with and without `www.`, not its other subdomains.
- Take a `sync_ticket` before asking the engine for history. If anything was deleted in between, `record_history` refuses the answer.
- The connection keeps an exclusive lock while it is open. On iPhone, keep the file out of the shared app group container: iOS ends an app that is suspended while it holds a lock there.

```sh
cargo test -p ardia-omnibox --test local_store
cargo test -p ardia-omnibox --release --test local_store -- --ignored --nocapture
```
