import { expect, test } from "bun:test";
import os from "node:os";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { runLocal } from "../../src/browse/local.ts";

test("plugin run says when --payload isn't JSON", async () => {
  for (const payload of ["", "{bad", "hello", "{'a': 1}", '{"a": 1} x']) {
    const error = await runLocal("plugin", ["run", "demo", "lookup", "--payload", payload], os.tmpdir(), {}, os.tmpdir()).catch((caught: unknown) => caught);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).message).toStartWith("--payload isn't valid JSON (");
  }
});
