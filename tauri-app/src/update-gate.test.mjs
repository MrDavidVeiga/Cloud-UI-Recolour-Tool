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

test("follow-up file check after declining the app prompt can show", () => {
  const gate = new StartupUpdateGate();
  gate.promptShown();
  gate.beginFollowUpCheck();
  assert.equal(gate.canShowPrompt(), true);
  // Editing during the follow-up check defers it too.
  gate.noteInteraction();
  assert.equal(gate.canShowPrompt(), false);
});

test("interaction after the check finished does not reopen the gate", () => {
  const gate = new StartupUpdateGate();
  gate.finishCheck();
  gate.noteInteraction();
  assert.equal(gate.canShowPrompt(), false);
});

import { PendingUpdateWarning } from "./update-gate.js";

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
