// Startup update prompts must never interrupt work already in
// progress. The combined check (executable plus Base UI files) is
// asynchronous (network plus hashing the Base UI tree), so a result
// can arrive after the user has started editing a colour or a
// preset. In that case the single prompt is deferred whole to the
// next start instead of appearing mid-edit, and the offer is not
// consumed.
//
// The gate starts in the "checking" phase. Any interaction outside
// the update popup during that phase marks the session as busy.
// Interactions with the update popup itself do not count.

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

  // The check finished without a prompt (nothing newer, the prompt
  // was deferred because the user was already editing, or the
  // prompt was declined/closed). There is no follow-up check:
  // declining the combined prompt declines the whole set.
  finishCheck() {
    this.phase = "done";
  }
}

// The backend remembers one pending executable update and one
// pending file update. Running the startup check and a manual
// check at the same time lets the later acknowledgement clear the
// pending update the earlier prompt is about to apply, which
// surfaced as "No update is pending" after clicking Update now.
// Every update flow therefore runs through this queue, one at a
// time, in the order it was requested.
export class SerialTaskQueue {
  constructor() {
    this.tail = Promise.resolve();
  }

  run(task) {
    const result = this.tail.then(task, task);
    // A failed check must not block the next one.
    this.tail = result.then(
      () => {},
      () => {},
    );
    return result;
  }
}

// The combined apply command reports a lost pending update with
// this wording. It is recoverable: run a fresh check and prompt
// again instead of showing a dead-end failure.
export function isNoPendingUpdateError(message) {
  return /No (executable )?update is pending\. Check for updates first\./.test(
    String(message || ""),
  );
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

// ---------- Combined update prompt ----------

export function formatBytes(bytes) {
  if (!bytes) return "";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function sizePart(bytes) {
  const size = formatBytes(bytes);
  return size ? ` (${size})` : "";
}

// One prompt for everything the combined check found: executable
// and Base UI files together, executable only, or files only (the
// Cowplantcartel channel always lands on files only, because its
// executable check reports nothing available). Returns null when
// neither side has an update. The include flags say exactly what
// apply_combined_update may install, so a stale pending slot from
// an earlier check can never add something the prompt did not
// offer.
export function combinedUpdatePrompt(appResult, fileResult) {
  const includeExecutable = Boolean(appResult?.available);
  const fileCount = fileResult?.count || 0;
  const includeFiles = fileCount > 0;
  if (!includeExecutable && !includeFiles) return null;

  const executableBytes = includeExecutable ? appResult.total_bytes || 0 : 0;
  const fileBytes = includeFiles ? fileResult.total_bytes || 0 : 0;
  const plan = {
    includeExecutable,
    includeFiles,
    executableBytes,
    fileBytes,
    totalBytes: executableBytes + fileBytes,
  };

  if (includeExecutable && includeFiles) {
    const build = appResult.build_id
      ? ` (build ${String(appResult.build_id).slice(0, 7)})`
      : "";
    const files =
      fileCount === 1
        ? `1 updated Base UI file${sizePart(fileBytes)}`
        : `${fileCount} updated Base UI files${sizePart(fileBytes)}`;
    // A total is only honest when both download sizes are known.
    const total =
      executableBytes && fileBytes
        ? ` — ${formatBytes(plan.totalBytes)} in total`
        : "";
    return {
      ...plan,
      title: "Tool update available",
      body:
        `A newer Cloud UI Recolour Tool is available on GitHub: version ${appResult.version}${build}, with a new executable${sizePart(executableBytes)} and ${files}${total}.\n\n` +
        "Download and install everything now? Downloads are verified first, the current executable and replaced files are backed up to the .cloud-ui/update/backups folder, and the tool restarts once with everything already updated.",
    };
  }

  if (includeExecutable) {
    const build = appResult.build_id
      ? `build ${String(appResult.build_id).slice(0, 7)}`
      : "";
    const size = formatBytes(executableBytes);
    const detail = [build, size].filter(Boolean).join(", ");
    return {
      ...plan,
      title: "Tool update available",
      body:
        `A newer Cloud UI Recolour Tool executable is available on GitHub: version ${appResult.version}${detail ? ` (${detail})` : ""}. ` +
        "Download and install it now? The download is verified first, the current executable is backed up to the .cloud-ui/update/backups folder, and the tool restarts with the new executable.",
    };
  }

  return {
    ...plan,
    title: "Update available",
    body:
      fileCount === 1
        ? `1 Base UI file has been updated on GitHub${sizePart(fileBytes)}. Download and replace it now? The replaced file will be backed up to the .cloud-ui/update/backups folder.`
        : `${fileCount} Base UI files have been updated on GitHub${sizePart(fileBytes)}. Download and replace them now? Replaced files will be backed up to the .cloud-ui/update/backups folder.`,
  };
}

// Decide what one combined check (executable result/error plus
// file result/error) means, before any prompt is shown:
//
// - "prompt": something is available and may be shown now. If one
//   side failed to check, the prompt offers only the side that is
//   known; the failed side is checked again next start.
// - "deferred": something is available but the user is already
//   editing; the whole prompt waits for the next start and the
//   offer is not consumed (acknowledgeShown false).
// - "up-to-date": both sides checked, nothing newer.
// - "error": nothing could be offered and at least one side
//   failed; manual checks surface it, startup checks stay silent.
//
// acknowledgeShown tells the caller what to record for the file
// check: true once a prompt was shown or there was nothing to
// show, false when deferred, null when the file check itself
// failed and nothing may be recorded.
export function decideCombinedCheck({
  appResult = null,
  appError = null,
  fileResult = null,
  fileError = null,
  manual = false,
  canShowPrompt = true,
} = {}) {
  const fileCheckCompleted = !fileError && Boolean(fileResult);
  const prompt = combinedUpdatePrompt(appResult, fileResult);
  if (prompt) {
    if (!manual && !canShowPrompt) {
      return {
        kind: "deferred",
        prompt,
        fileCheckCompleted,
        acknowledgeShown: fileCheckCompleted ? false : null,
      };
    }
    return {
      kind: "prompt",
      prompt: { ...prompt, fileCheckCompleted },
      fileCheckCompleted,
      acknowledgeShown: fileCheckCompleted ? true : null,
    };
  }
  if (appError || fileError) {
    return {
      kind: "error",
      // The file check error is the one manual checks have always
      // surfaced first.
      error: fileError || appError,
      fileCheckCompleted,
      acknowledgeShown: fileCheckCompleted ? true : null,
    };
  }
  return {
    kind: "up-to-date",
    fileCheckCompleted,
    acknowledgeShown: fileCheckCompleted ? true : null,
  };
}
