# Extension action menu (#16981)

Run this from the repository root on macOS with a built framework and Ardia installed in /Applications.

```sh
bash engine/chromium/src/chrome/browser/ardia/tests/extension_summary.sh "/path/to/Chromium Framework.framework" --action-menu
```

The hidden test app installs this fixture in a fresh profile. It picks commands on the second of two tabs while the first stays active. The worker reports the clicked ID, tab ID and before and after check states in a menu title. The test checks that reply and the next menu after each click, including radio group selection and exclusion of the page-only item.
