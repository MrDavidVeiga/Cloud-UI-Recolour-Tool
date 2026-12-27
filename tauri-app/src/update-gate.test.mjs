import test from "node:test";
import assert from "node:assert/strict";
import { StartupUpdateGate } from "./update-gate.js";

test("prompt shows on open when the user has not interacted yet", () => {
  const gate = new StartupUpdateGate();
  assert.equal(gate.canShowPrompt(), true);
});

test("editing a colour before the check returns defers the prompt", () => {
  const gate = new StartupUpdateGate();
  gate.noteInteraction();
  assert.equal(gate.canShowPrompt(), false);
});

test("interacting with the update popup itself does not defer", () => {
  const gate = new StartupUpdateGate();
  gate.noteInteraction(true);
  assert.equal(gate.canShowPrompt(), true);
});

test("declining the combined prompt ends the check with no follow-up", () => {
  const gate = new StartupUpdateGate();
  gate.promptShown();
  gate.finishCheck();
  assert.equal(gate.canShowPrompt(), false);
});

test("interaction after the check finished does not reopen the gate", () => {
  const gate = new StartupUpdateGate();
  gate.finishCheck();
  gate.noteInteraction();
  assert.equal(gate.canShowPrompt(), false);
});

import {
  PendingUpdateWarning,
  SerialTaskQueue,
  isNoPendingUpdateError,
} from "./update-gate.js";

test("generate warns while the startup check is still running", () => {
  const pending = new PendingUpdateWarning();
  assert.equal(pending.warning(), "checking");
});

test("deferred and declined updates warn until acknowledged once", () => {
  const pending = new PendingUpdateWarning();
  pending.set("deferred");
  assert.equal(pending.warning(), "deferred");
  pending.acknowledge();
  assert.equal(pending.warning(), null);
  pending.set("declined");
  assert.equal(pending.warning(), "declined");
});

test("up to date or completed update clears the warning", () => {
  const pending = new PendingUpdateWarning();
  pending.set("available");
  pending.clear();
  assert.equal(pending.warning(), null);
});

test("update checks run one at a time in request order", async () => {
  const queue = new SerialTaskQueue();
  const order = [];
  let releaseFirst;
  const first = queue.run(async () => {
    order.push("startup-start");
    await new Promise((resolve) => { releaseFirst = resolve; });
    order.push("startup-acknowledge-deferred");
  });
  const second = queue.run(async () => {
    order.push("manual-check");
    order.push("manual-prompt");
  });
  await Promise.resolve();
  assert.deepEqual(order, ["startup-start"]);
  releaseFirst();
  await Promise.all([first, second]);
  assert.deepEqual(order, [
    "startup-start",
    "startup-acknowledge-deferred",
    "manual-check",
    "manual-prompt",
  ]);
});

test("a failed update check does not block the next one", async () => {
  const queue = new SerialTaskQueue();
  await assert.rejects(queue.run(async () => { throw new Error("offline"); }));
  assert.equal(await queue.run(async () => "checked"), "checked");
});

test("lost pending update errors are recognized for recovery", () => {
  assert.equal(
    isNoPendingUpdateError("No update is pending. Check for updates first."),
    true,
  );
  assert.equal(
    isNoPendingUpdateError(
      "No executable update is pending. Check for updates first.",
    ),
    true,
  );
  assert.equal(isNoPendingUpdateError("Download failed"), false);
});

import {
  combinedUpdatePrompt,
  decideCombinedCheck,
  formatBytes,
} from "./update-gate.js";

const MB = 1024 * 1024;
const appAvailable = {
  available: true,
  version: "2.0.0",
  build_id: "793267f0123456789abcdef0123456789abcdef0",
  total_bytes: Math.round(125.4 * MB),
};
const filesAvailable = { count: 41, total_bytes: Math.round(28.6 * MB) };

test("combined prompt offers executable and files together with sizes", () => {
  const prompt = combinedUpdatePrompt(appAvailable, filesAvailable);
  assert.equal(prompt.title, "Tool update available");
  assert.equal(prompt.includeExecutable, true);
  assert.equal(prompt.includeFiles, true);
  assert.match(prompt.body, /version 2\.0\.0 \(build 793267f\)/);
  assert.match(prompt.body, /new executable \(125\.4 MB\)/);
  assert.match(prompt.body, /41 updated Base UI files \(28\.6 MB\)/);
  assert.match(prompt.body, /154\.0 MB in total/);
  assert.match(prompt.body, /restarts once with everything already updated/);
  assert.doesNotMatch(prompt.body, /checked separately/);
});

test("executable-only prompt has no file offer", () => {
  const prompt = combinedUpdatePrompt(appAvailable, { count: 0, total_bytes: 0 });
  assert.equal(prompt.includeExecutable, true);
  assert.equal(prompt.includeFiles, false);
  assert.match(prompt.body, /executable is available/);
  assert.doesNotMatch(prompt.body, /Base UI files have been updated/);
});

test("files-only prompt keeps the file wording (Cowplant shape)", () => {
  const prompt = combinedUpdatePrompt(
    { available: false, total_bytes: 0 },
    filesAvailable,
  );
  assert.equal(prompt.title, "Update available");
  assert.equal(prompt.includeExecutable, false);
  assert.equal(prompt.includeFiles, true);
  assert.match(prompt.body, /^41 Base UI files have been updated on GitHub \(28\.6 MB\)\./);
});

test("single file and unknown sizes are worded without a fake total", () => {
  const prompt = combinedUpdatePrompt(
    { ...appAvailable, total_bytes: 0 },
    { count: 1, total_bytes: 2048 },
  );
  assert.match(prompt.body, /1 updated Base UI file \(2 KB\)/);
  assert.doesNotMatch(prompt.body, /in total/);
  assert.equal(formatBytes(0), "");
});

test("nothing available means no prompt", () => {
  assert.equal(
    combinedUpdatePrompt({ available: false }, { count: 0, total_bytes: 0 }),
    null,
  );
  assert.equal(combinedUpdatePrompt(null, null), null);
});

test("editing before the combined check returns defers the whole prompt", () => {
  const decision = decideCombinedCheck({
    appResult: appAvailable,
    fileResult: filesAvailable,
    canShowPrompt: false,
  });
  assert.equal(decision.kind, "deferred");
  // Offer not consumed: the file check is acknowledged as not shown.
  assert.equal(decision.acknowledgeShown, false);
});

test("manual combined check bypasses the interaction gate", () => {
  const decision = decideCombinedCheck({
    appResult: appAvailable,
    fileResult: filesAvailable,
    manual: true,
    canShowPrompt: false,
  });
  assert.equal(decision.kind, "prompt");
  assert.equal(decision.acknowledgeShown, true);
  assert.equal(decision.prompt.fileCheckCompleted, true);
});

test("one failed side still prompts for the known side only", () => {
  const exeOnly = decideCombinedCheck({
    appResult: appAvailable,
    fileError: "offline",
    manual: true,
  });
  assert.equal(exeOnly.kind, "prompt");
  assert.equal(exeOnly.prompt.includeExecutable, true);
  assert.equal(exeOnly.prompt.includeFiles, false);
  assert.equal(exeOnly.prompt.fileCheckCompleted, false);
  // The failed file check records nothing.
  assert.equal(exeOnly.acknowledgeShown, null);

  const filesOnly = decideCombinedCheck({
    appError: "rate-limited",
    fileResult: filesAvailable,
    manual: true,
  });
  assert.equal(filesOnly.kind, "prompt");
  assert.equal(filesOnly.prompt.includeExecutable, false);
  assert.equal(filesOnly.prompt.includeFiles, true);
  assert.equal(filesOnly.acknowledgeShown, true);
});

test("up to date and double failure decisions", () => {
  const upToDate = decideCombinedCheck({
    appResult: { available: false },
    fileResult: { count: 0, total_bytes: 0 },
  });
  assert.equal(upToDate.kind, "up-to-date");
  assert.equal(upToDate.acknowledgeShown, true);

  const failed = decideCombinedCheck({
    appError: "app offline",
    fileError: "files offline",
    manual: true,
  });
  assert.equal(failed.kind, "error");
  assert.equal(failed.error, "files offline");
  assert.equal(failed.acknowledgeShown, null);
});
