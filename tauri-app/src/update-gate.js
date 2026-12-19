// Startup update prompts must never interrupt work already in
// progress. The checks are asynchronous (network plus hashing the
// Base UI tree), so a result can arrive after the user has started
// editing a colour or a preset. In that case the prompt is deferred
// to the next start instead of appearing mid-edit.
//
// The gate starts in the "checking" phase. Any interaction outside
// the update popup during that phase marks the session as busy.
// Interactions with the update popup itself do not count: declining
// the executable prompt still allows the follow-up file check, which
// gets a fresh gate phase of its own.

export class StartupUpdateGate {
  constructor() {
    this.phase = "checking";
    this.userInteracted = false;
  }

  noteInteraction(fromUpdatePopup = false) {
    if (this.phase === "checking" && !fromUpdatePopup) {
      this.userInteracted = true;
    }
  }

  canShowPrompt() {
    return this.phase === "checking" && !this.userInteracted;
  }

  promptShown() {
    this.phase = "prompt";
  }

  // The startup check finished without a prompt (nothing newer, or
  // the prompt was deferred because the user was already editing).
  finishCheck() {
    this.phase = "done";
  }

  // A follow-up check chained from the update popup itself (the
  // file check after declining the executable update). Editing
  // during this check defers its prompt the same way.
  beginFollowUpCheck() {
    this.phase = "checking";
    this.userInteracted = false;
  }
}

// Generating before a Base UI file update is applied silently uses
// the old files, which makes a shipped fix look like it never
// landed. This tracks, for the current session only, whether an
// update is known to be pending (prompt shown), deferred (the
// startup gate hid the prompt), declined (Later), failed, or the
// startup check is still running, so Create UI can warn first.
// Offline checks and local edits never set a warning.
export class PendingUpdateWarning {
  constructor() {
    this.state = "checking";
    this.acknowledged = false;
  }

  set(state) {
    if (this.state !== state) this.acknowledged = false;
    this.state = state;
  }

  clear() {
    this.state = null;
    this.acknowledged = false;
  }

  // Returns the warning state to show before generating, or null
  // when generation can proceed without asking.
  warning() {
    if (!this.state || this.acknowledged) return null;
    return this.state;
  }

  acknowledge() {
    this.acknowledged = true;
  }
}
