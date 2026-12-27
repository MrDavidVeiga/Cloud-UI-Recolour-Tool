//! Combined update: executable and Base UI files in one go.
//!
//! The frontend checks both sides before showing a single prompt,
//! then asks for exactly the set that prompt offered. Applying
//! downloads and verifies everything first (executable zip against
//! its manifest SHA-256, each file against its blob SHA), installs
//! the files with backups, and only then hands the staged
//! executable to the replacement helper, which swaps it and
//! relaunches the tool once. A download or verification failure
//! installs nothing; a file-install failure never swaps the
//! executable; a helper failure after the files went in leaves the
//! new files in place and the executable is offered again on the
//! next check. On the Cowplantcartel channel the executable side
//! is never offered, so this degenerates to the files-only update.

use std::path::{Path, PathBuf};

/// Exactly what the shown prompt offered. `file_check_completed`
/// distinguishes "files were checked and none are newer" from
/// "the file check failed", which decides whether the legacy
/// pending-file-check marker is still written before the restart.
#[derive(Clone, Copy, Debug)]
pub struct CombinedPlan {
    pub include_executable: bool,
    pub include_files: bool,
    pub file_check_completed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombinedOutcome {
    pub files_installed: usize,
    /// The replacement helper was launched; the caller exits so it
    /// can swap the executable and relaunch the tool.
    pub restarting: bool,
}

/// Download sizes the single progress bar is weighted by.
#[derive(Clone, Copy, Debug)]
struct Weights {
    executable_bytes: u64,
    file_bytes: u64,
}

impl Weights {
    fn total(&self) -> u64 {
        self.executable_bytes + self.file_bytes
    }

    /// Downloads fill the bar up to 90%; installing and restarting
    /// take the last steps, as the separate updaters did.
    fn download_percent(&self, downloaded: u64) -> u32 {
        let total = self.total();
        if total == 0 {
            return 0;
        }
        ((downloaded.min(total) * 90) / total) as u32
    }
}

/// The phases of one combined apply, split so the orchestration
/// (order, failure handling, progress weighting) can be tested
/// without network or a real executable swap. Stage callbacks
/// report bytes downloaded within their own component.
trait CombinedPhases {
    type StagedExecutable;
    type StagedFiles;

    fn stage_executable(
        &mut self,
        progress: &mut dyn FnMut(u64, &str),
    ) -> Result<Self::StagedExecutable, String>;
    fn stage_files(
        &mut self,
        progress: &mut dyn FnMut(u64, &str),
    ) -> Result<Self::StagedFiles, String>;
    /// Install staged files and advance the baseline. On failure
    /// the error already reports how many files were installed.
    fn install_files(&mut self, staged: Self::StagedFiles) -> Result<usize, String>;
    fn launch_helper(&mut self, staged: Self::StagedExecutable) -> Result<(), String>;
    fn discard_executable(&mut self, staged: Self::StagedExecutable);
}

fn nothing_installed(error: String) -> String {
    format!(
        "{error}\n\nNothing was installed. You can keep using the tool and try again next time it opens."
    )
}

fn run_combined<P: CombinedPhases>(
    phases: &mut P,
    plan: CombinedPlan,
    weights: Weights,
    progress: &mut dyn FnMut(u32, &str),
) -> Result<CombinedOutcome, String> {
    // 1. Download and verify everything first. Nothing is
    //    installed while either download can still fail.
    let staged_executable = if plan.include_executable {
        match phases.stage_executable(&mut |downloaded, message| {
            let done = downloaded.min(weights.executable_bytes);
            progress(weights.download_percent(done), message);
        }) {
            Ok(staged) => Some(staged),
            Err(error) => return Err(nothing_installed(error)),
        }
    } else {
        None
    };
    let staged_files = if plan.include_files {
        match phases.stage_files(&mut |downloaded, message| {
            let done = weights.executable_bytes + downloaded.min(weights.file_bytes);
            progress(weights.download_percent(done), message);
        }) {
            Ok(staged) => Some(staged),
            Err(error) => {
                if let Some(staged) = staged_executable {
                    phases.discard_executable(staged);
                }
                return Err(nothing_installed(error));
            }
        }
    } else {
        None
    };

    // 2. Install the files (with backups, baseline advanced only
    //    on success). A failure here never swaps the executable:
    //    the next check offers the remaining files and the
    //    executable together again.
    let mut files_installed = 0usize;
    if let Some(staged) = staged_files {
        progress(93, "Installing updated files...");
        match phases.install_files(staged) {
            Ok(installed) => files_installed = installed,
            Err(error) => {
                if let Some(staged) = staged_executable {
                    phases.discard_executable(staged);
                    return Err(format!(
                        "{error}\n\nThe executable was not replaced; it will be offered again together with the remaining files."
                    ));
                }
                return Err(error);
            }
        }
    }

    // 3. Only now swap the executable and relaunch, once. The
    //    helper keeps its own rollback; if it cannot even start,
    //    the installed files stay and the executable is offered
    //    again on the next check.
    if let Some(staged) = staged_executable {
        progress(97, "Restarting with the new executable...");
        if let Err(error) = phases.launch_helper(staged) {
            let files_note = if files_installed == 1 {
                "1 Base UI file was installed and stays installed. ".to_string()
            } else if files_installed > 1 {
                format!("{files_installed} Base UI files were installed and stay installed. ")
            } else {
                String::new()
            };
            return Err(format!(
                "{error}\n\n{files_note}The current executable was not replaced and will be offered again next time the tool opens."
            ));
        }
        progress(100, "Restarting...");
        return Ok(CombinedOutcome {
            files_installed,
            restarting: true,
        });
    }

    progress(100, "Update complete.");
    Ok(CombinedOutcome {
        files_installed,
        restarting: false,
    })
}

struct RealPhases {
    base: PathBuf,
    plan: CombinedPlan,
}

impl CombinedPhases for RealPhases {
    type StagedExecutable = crate::app_update::StagedExecutable;
    type StagedFiles = crate::update::StagedFiles;

    fn stage_executable(
        &mut self,
        progress: &mut dyn FnMut(u64, &str),
    ) -> Result<Self::StagedExecutable, String> {
        crate::app_update::stage_executable(progress)
    }

    fn stage_files(
        &mut self,
        progress: &mut dyn FnMut(u64, &str),
    ) -> Result<Self::StagedFiles, String> {
        crate::update::stage_pending_files(&self.base, progress)
    }

    fn install_files(&mut self, staged: Self::StagedFiles) -> Result<usize, String> {
        crate::update::install_staged_files(&self.base, staged)
    }

    fn launch_helper(&mut self, staged: Self::StagedExecutable) -> Result<(), String> {
        // The files are already installed (or were checked and
        // none are newer), so the legacy pending-file-check marker
        // is only written when the file check never completed:
        // after the restart it makes the file check run against
        // the old build's baseline, as updates from older versions
        // still rely on.
        crate::app_update::launch_helper(staged, !self.plan.file_check_completed)
    }

    fn discard_executable(&mut self, staged: Self::StagedExecutable) {
        staged.discard();
    }

}

/// Apply the set the combined prompt offered. Both pending slots
/// are verified before anything is downloaded, so a lost pending
/// update fails with the recoverable "No update is pending"
/// wording instead of installing half of the set.
pub fn apply_combined(
    base: &Path,
    plan: CombinedPlan,
    progress: &mut dyn FnMut(u32, &str),
) -> Result<CombinedOutcome, String> {
    if !plan.include_executable && !plan.include_files {
        return Err("No update is pending. Check for updates first.".to_string());
    }
    let executable_bytes = if plan.include_executable {
        crate::app_update::pending_summary()
            .ok_or_else(|| "No update is pending. Check for updates first.".to_string())?
    } else {
        0
    };
    let file_bytes = if plan.include_files {
        crate::update::pending_summary()
            .map(|(_count, total_bytes)| total_bytes)
            .ok_or_else(|| "No update is pending. Check for updates first.".to_string())?
    } else {
        0
    };
    let mut phases = RealPhases {
        base: base.to_path_buf(),
        plan,
    };
    run_combined(
        &mut phases,
        plan,
        Weights {
            executable_bytes,
            file_bytes,
        },
        progress,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakePhases {
        log: Vec<&'static str>,
        fail_stage_executable: bool,
        fail_stage_files: bool,
        fail_install: bool,
        fail_launch: bool,
    }

    impl CombinedPhases for FakePhases {
        type StagedExecutable = ();
        type StagedFiles = ();

        fn stage_executable(&mut self, progress: &mut dyn FnMut(u64, &str)) -> Result<(), String> {
            self.log.push("stage-executable");
            progress(150, "Downloading the new executable...");
            progress(300, "Verifying the download...");
            if self.fail_stage_executable {
                Err("Download failed".to_string())
            } else {
                Ok(())
            }
        }

        fn stage_files(&mut self, progress: &mut dyn FnMut(u64, &str)) -> Result<(), String> {
            self.log.push("stage-files");
            progress(50, "Downloading file 1 of 2...");
            progress(100, "Downloading file 2 of 2...");
            if self.fail_stage_files {
                Err("Download failed for Base UI/x.svg".to_string())
            } else {
                Ok(())
            }
        }

        fn install_files(&mut self, _staged: ()) -> Result<usize, String> {
            self.log.push("install-files");
            if self.fail_install {
                Err("disk full\n\n1 of 2 files were installed before the failure and stay installed. The remaining files will be offered again next time the tool opens.".to_string())
            } else {
                Ok(2)
            }
        }

        fn launch_helper(&mut self, _staged: ()) -> Result<(), String> {
            self.log.push("launch-helper");
            if self.fail_launch {
                Err("Could not start the update helper".to_string())
            } else {
                Ok(())
            }
        }

        fn discard_executable(&mut self, _staged: ()) {
            self.log.push("discard-executable");
        }

    }

    fn both_plan() -> CombinedPlan {
        CombinedPlan {
            include_executable: true,
            include_files: true,
            file_check_completed: true,
        }
    }

    fn weights() -> Weights {
        Weights {
            executable_bytes: 300,
            file_bytes: 100,
        }
    }

    #[test]
    fn both_install_files_then_restart_once_with_weighted_progress() {
        let mut phases = FakePhases::default();
        let mut percents = Vec::new();
        let outcome = run_combined(&mut phases, both_plan(), weights(), &mut |percent, _| {
            percents.push(percent)
        })
        .expect("combined apply");
        assert_eq!(
            phases.log,
            [
                "stage-executable",
                "stage-files",
                "install-files",
                "launch-helper"
            ]
        );
        assert_eq!(
            outcome,
            CombinedOutcome {
                files_installed: 2,
                restarting: true
            }
        );
        // Byte-weighted: half the 300-byte executable is 150/400 of
        // the download share (90), all downloads end at 90, then
        // install/restart finish the bar. Never goes backwards.
        assert_eq!(percents, [33, 67, 78, 90, 93, 97, 100]);
    }

    #[test]
    fn executable_download_failure_installs_nothing() {
        let mut phases = FakePhases {
            fail_stage_executable: true,
            ..Default::default()
        };
        let error = run_combined(&mut phases, both_plan(), weights(), &mut |_, _| {})
            .expect_err("stage failure");
        assert_eq!(phases.log, ["stage-executable"]);
        assert!(error.contains("Nothing was installed"), "{error}");
    }

    #[test]
    fn file_download_failure_discards_executable_and_installs_nothing() {
        let mut phases = FakePhases {
            fail_stage_files: true,
            ..Default::default()
        };
        let error = run_combined(&mut phases, both_plan(), weights(), &mut |_, _| {})
            .expect_err("stage failure");
        assert_eq!(
            phases.log,
            ["stage-executable", "stage-files", "discard-executable"]
        );
        assert!(error.contains("Nothing was installed"), "{error}");
    }

    #[test]
    fn file_install_failure_never_swaps_the_executable() {
        let mut phases = FakePhases {
            fail_install: true,
            ..Default::default()
        };
        let error = run_combined(&mut phases, both_plan(), weights(), &mut |_, _| {})
            .expect_err("install failure");
        assert_eq!(
            phases.log,
            [
                "stage-executable",
                "stage-files",
                "install-files",
                "discard-executable"
            ]
        );
        // Installed count from the install phase, plus the
        // executable staying for the next combined offer.
        assert!(error.contains("1 of 2 files were installed"), "{error}");
        assert!(error.contains("The executable was not replaced"), "{error}");
    }

    #[test]
    fn helper_failure_keeps_installed_files_and_reoffers_executable() {
        let mut phases = FakePhases {
            fail_launch: true,
            ..Default::default()
        };
        let error = run_combined(&mut phases, both_plan(), weights(), &mut |_, _| {})
            .expect_err("launch failure");
        assert_eq!(
            phases.log,
            [
                "stage-executable",
                "stage-files",
                "install-files",
                "launch-helper"
            ]
        );
        assert!(
            error.contains("2 Base UI files were installed and stay installed"),
            "{error}"
        );
        assert!(
            error.contains("current executable was not replaced"),
            "{error}"
        );
    }

    #[test]
    fn files_only_never_touches_the_executable() {
        // The Cowplantcartel shape: no executable side at all.
        let mut phases = FakePhases::default();
        let plan = CombinedPlan {
            include_executable: false,
            include_files: true,
            file_check_completed: true,
        };
        let outcome = run_combined(
            &mut phases,
            plan,
            Weights {
                executable_bytes: 0,
                file_bytes: 100,
            },
            &mut |_, _| {},
        )
        .expect("files-only apply");
        assert_eq!(phases.log, ["stage-files", "install-files"]);
        assert_eq!(
            outcome,
            CombinedOutcome {
                files_installed: 2,
                restarting: false
            }
        );
    }

    #[test]
    fn executable_only_never_touches_files() {
        let mut phases = FakePhases::default();
        let plan = CombinedPlan {
            include_executable: true,
            include_files: false,
            file_check_completed: true,
        };
        let outcome = run_combined(
            &mut phases,
            plan,
            Weights {
                executable_bytes: 300,
                file_bytes: 0,
            },
            &mut |_, _| {},
        )
        .expect("executable-only apply");
        assert_eq!(phases.log, ["stage-executable", "launch-helper"]);
        assert_eq!(
            outcome,
            CombinedOutcome {
                files_installed: 0,
                restarting: true
            }
        );
    }
}
