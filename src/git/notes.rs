use std::{
    collections::BTreeMap,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{Repo, output_detail};

const COMMIT_NOTES_REF: &str = "refs/notes/commits";
const BRANCH_NOTES_REF: &str = "refs/notes/gitflow-branches";
const ANCHOR_SUBJECT_PREFIX: &str = "docs(git): note anchor for branch ";

static NEXT_TEMP_REF: AtomicU64 = AtomicU64::new(0);

impl Repo {
    pub(crate) fn read_note(
        &self,
        notes_ref: &str,
        commit: &str,
    ) -> Result<Option<String>, String> {
        let output = self.output(["notes", &format!("--ref={notes_ref}"), "show", commit])?;
        if output.status.success() {
            return Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()));
        }
        if output.status.code() == Some(1) && output.stdout.is_empty() {
            return Ok(None);
        }
        Err(format!(
            "read note from {notes_ref}: {}",
            output_detail(&output)
        ))
    }

    pub(crate) fn write_note(
        &self,
        notes_ref: &str,
        commit: &str,
        content: &str,
    ) -> Result<(), String> {
        let output = self.output_with_input(
            [
                "notes",
                &format!("--ref={notes_ref}"),
                "add",
                "-f",
                "-F",
                "-",
                commit,
            ],
            content.as_bytes(),
        )?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "write note to {notes_ref}: {}",
                output_detail(&output)
            ))
        }
    }

    pub(crate) fn has_note_anchor_candidate(
        &self,
        branch: &str,
        parent: &str,
    ) -> Result<bool, String> {
        Ok(!self.note_anchor_candidates(branch, parent)?.is_empty())
    }

    pub(crate) fn note_anchor(&self, branch: &str, parent: &str) -> Result<String, String> {
        let candidates = self.note_anchor_candidates(branch, parent)?;
        if candidates.is_empty() {
            return Ok(String::new());
        }

        let branch_notes = self.note_objects(BRANCH_NOTES_REF)?;
        for (commit, subject) in candidates {
            let mut name = subject
                .strip_prefix(ANCHOR_SUBJECT_PREFIX)
                .unwrap_or_default()
                .to_owned();
            if let Some(note_object) = branch_notes.get(&commit) {
                let output = self.output(["cat-file", "blob", note_object])?;
                if !output.status.success() {
                    return Err(format!(
                        "read branch note identity: {}",
                        output_detail(&output)
                    ));
                }
                name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            }
            if name == branch {
                return Ok(commit);
            }
        }
        Ok(String::new())
    }

    pub(crate) fn rebased_note_anchor(
        &self,
        branch: &str,
        parent: &str,
        old_anchor: &str,
    ) -> Result<String, String> {
        let output = self.output(["show", "-s", "--format=%s", old_anchor])?;
        if !output.status.success() {
            return Err(format!("read note anchor: {}", output_detail(&output)));
        }
        let subject = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        for (commit, candidate_subject) in self.note_anchor_candidates(branch, parent)? {
            if candidate_subject == subject {
                return Ok(commit);
            }
        }

        let current = self
            .current_branch()?
            .ok_or_else(|| format!("cannot recreate note anchor: {branch} is not checked out"))?;
        if current != branch {
            return Err(format!(
                "cannot recreate note anchor: {branch} is not checked out"
            ));
        }
        self.create_note_anchor(branch, None)
            .map_err(|error| format!("recreate dropped note anchor: {error}"))?;
        self.commit_id("HEAD")
    }

    pub(crate) fn rename_note_anchor(&self, anchor: &str, new_branch: &str) -> Result<(), String> {
        if anchor.is_empty() {
            return Ok(());
        }
        let output = self.output([
            "notes",
            &format!("--ref={BRANCH_NOTES_REF}"),
            "add",
            "-f",
            "-m",
            new_branch,
            anchor,
        ])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "record renamed note anchor: {}",
                output_detail(&output)
            ))
        }
    }

    pub(crate) fn commit_id(&self, reference: &str) -> Result<String, String> {
        let revision = format!("{reference}^{{commit}}");
        let output = self.output(["rev-parse", "--verify", &revision])?;
        if !output.status.success() {
            return Err(format!(
                "resolve commit {reference}: {}",
                output_detail(&output)
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    pub(crate) fn copy_note(&self, source: &str, destination: &str) -> Result<(), String> {
        self.copy_note_ref(COMMIT_NOTES_REF, source, destination)
    }

    pub(crate) fn copy_note_anchor(&self, source: &str, destination: &str) -> Result<(), String> {
        self.copy_note(source, destination)?;
        self.copy_note_ref(BRANCH_NOTES_REF, source, destination)
    }

    pub(crate) fn fetch_notes(&self, remote: &str) -> Result<(), String> {
        for notes_ref in [COMMIT_NOTES_REF, BRANCH_NOTES_REF] {
            self.fetch_notes_ref(remote, notes_ref)?;
        }
        Ok(())
    }

    pub(crate) fn push_notes(&self, remote: &str) -> Result<(), String> {
        self.fetch_notes(remote)?;

        let mut refspecs = Vec::new();
        for notes_ref in [COMMIT_NOTES_REF, BRANCH_NOTES_REF] {
            let output = self.output(["show-ref", "--verify", "--quiet", notes_ref])?;
            match output.status.code() {
                Some(0) => refspecs.push(format!("{notes_ref}:{notes_ref}")),
                Some(1) => {}
                _ => {
                    return Err(format!("inspect local notes: {}", output_detail(&output)));
                }
            }
        }
        if refspecs.is_empty() {
            return Ok(());
        }

        let mut args = vec!["push".to_owned(), "--".to_owned(), remote.to_owned()];
        args.extend(refspecs);
        let output = self.output(args)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("push notes: {}", output_detail(&output)))
        }
    }

    fn note_anchor_candidates(
        &self,
        branch: &str,
        parent: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let branch_ref = format!("refs/heads/{branch}");
        let mut args = vec!["log".to_owned(), "--format=%H%x00%s".to_owned(), branch_ref];
        if !parent.is_empty() && self.branch_exists(parent)? {
            args.push(format!("^refs/heads/{parent}"));
        }
        args.push("--".to_owned());

        let output = self.output(args)?;
        if !output.status.success() {
            return Err(format!("find note anchor: {}", output_detail(&output)));
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let (commit, subject) = line.split_once('\0')?;
                subject
                    .starts_with(ANCHOR_SUBJECT_PREFIX)
                    .then(|| (commit.to_owned(), subject.to_owned()))
            })
            .collect())
    }

    fn note_objects(&self, notes_ref: &str) -> Result<BTreeMap<String, String>, String> {
        let output = self.output(["notes", &format!("--ref={notes_ref}"), "list"])?;
        if !output.status.success() {
            return Err(format!(
                "list notes in {notes_ref}: {}",
                output_detail(&output)
            ));
        }

        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let note_object = fields.next()?;
                let commit = fields.next()?;
                (fields.next().is_none()).then(|| (commit.to_owned(), note_object.to_owned()))
            })
            .collect())
    }

    fn copy_note_ref(
        &self,
        notes_ref: &str,
        source: &str,
        destination: &str,
    ) -> Result<(), String> {
        if source.is_empty() || source == destination {
            return Ok(());
        }
        let notes = self.note_objects(notes_ref)?;
        let Some(source_note) = notes.get(source) else {
            return Ok(());
        };
        let target = self.commit_id(destination)?;
        if let Some(existing_note) = notes.get(&target) {
            if existing_note == source_note {
                return Ok(());
            }
            return Err(format!(
                "cannot copy note from {source} to {target}: destination has a different note"
            ));
        }

        let output = self.output([
            "notes",
            &format!("--ref={notes_ref}"),
            "copy",
            source,
            &target,
        ])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "copy note from {source} to {destination}: {}",
                output_detail(&output)
            ))
        }
    }

    fn fetch_notes_ref(&self, remote: &str, notes_ref: &str) -> Result<(), String> {
        let output = self.output(["ls-remote", "--exit-code", "--", remote, notes_ref])?;
        match output.status.code() {
            Some(0) => {}
            Some(2) => return Ok(()),
            _ => {
                return Err(format!("inspect remote notes: {}", output_detail(&output)));
            }
        }

        let ref_id = NEXT_TEMP_REF.fetch_add(1, Ordering::Relaxed);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("allocate notes fetch ref: {error}"))?
            .as_nanos();
        let temporary_ref = format!(
            "refs/notes/gitflow-sync/{}-{timestamp}-{ref_id}",
            std::process::id()
        );
        let cleanup_ref = |reference: &str| {
            let _ = Command::new("git")
                .args(["update-ref", "-d", reference])
                .current_dir(self.work_tree())
                .output();
        };

        let refspec = format!("+{notes_ref}:{temporary_ref}");
        let output = self.output(["fetch", "--no-tags", "--", remote, &refspec])?;
        if !output.status.success() {
            cleanup_ref(&temporary_ref);
            return Err(format!("fetch notes: {}", output_detail(&output)));
        }
        let output = self.output([
            "notes",
            &format!("--ref={notes_ref}"),
            "merge",
            "-s",
            "manual",
            &temporary_ref,
        ])?;
        cleanup_ref(&temporary_ref);
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "merge remote notes (resolve with git notes --ref={notes_ref} merge --commit or --abort): {}",
                output_detail(&output)
            ))
        }
    }
}
