# CLI group activity

Enable Command Line in Ardia and use a build that lists `groups.activity` in `ardia methods`. An external Node program can import [task.mjs](task.mjs) to create an unpinned sidebar group, show its plan and run commands on the member tabs. The browser runs no model. Ordinary CLI groups keep their usual behavior.

From the repository root, this reads the real titles of URLs supplied on the command line.

```sh
node --input-type=module - https://example.org https://example.com <<'JS'
import { runTask } from "./extras/group-activity/task.mjs";
await runTask({
  name: "Page titles",
  urls: process.argv.slice(2),
  plan: "Read the title and address of each page."
}, async ({ tabs, step }) => {
  for (const tab of tabs) {
    const page = await step(tab, "Read page details", ["call", "tabs.get", "-p", "tab=" + tab]);
    console.log(page.title, page.url);
  }
});
JS
```

Use `step` for each CLI operation and pass the supplied AbortSignal (`signal`) to other work. Stop and Take over prevent the next step and abort the runner's pending CLI process on its next status check. An operation already received by Ardia can still finish. Take over opens a member tab. Dismiss clears the activity and keeps the group and tabs.

The group is a normal saved group. Activity lasts for the current browser session and is cleared when Command Line is disabled. If the program exits abruptly, use Stop and Dismiss.
