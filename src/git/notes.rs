use std::process;
use std::{
    collections::BTreeMap,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{COMMIT_NOTES_REF, Repo, output_detail};

const BRANCH_NOTES_REF: &str = "refs/notes/gitflow-branches";
const ANCHOR_SUBJECT_PREFIX: &str = "docs(git): note anchor for branch ";

static NEXT_TEMP_REF: AtomicU64 = AtomicU64::new(0);

pub(crate) fn is_branch_note_anchor(subject: &str, branch: &str) -> bool {
    subject == format!("docs(git): note anchor for branch {branch}")
        || subject == format!("docs(note): branch {branch} initial commit")
}

impl Repo {
    pub(crate) fn read_note(&self, notes_ref: &str, commit: &str) -> Result<Option<String>, String> {
        let output = self.output(["notes", &format!("--ref={notes_ref}"), "show", commit])?;
        if output.status.success() {
            return Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()));
        }
        if output.status.code() == Some(1) && output.stdout.is_empty() {
            return Ok(None);
        }
        Err(format!("read note from {notes_ref}: {}", output_detail(&output)))
    }

    pub(crate) fn write_note(&self, notes_ref: &str, commit: &str, content: &str) -> Result<(), String> {
        let output = self.output_with_input(
            ["notes", &format!("--ref={notes_ref}"), "add", "-f", "-F", "-", commit],
            content.as_bytes(),
        )?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("write note to {notes_ref}: {}", output_detail(&output)))
        }
    }

    pub(crate) fn append_note(&self, notes_ref: &str, commit: &str, addition: &str) -> Result<(), String> {
        let mut content = self.read_note(notes_ref, commit)?.unwrap_or_default();
        if !content.is_empty() {
            if !content.ends_with('\n') {
                content.push('\n');
            }
            if !content.ends_with("\n\n") {
                content.push('\n');
            }
        }
        content.push_str(addition);
        let output = self.output_with_input(
            ["notes", &format!("--ref={notes_ref}"), "add", "-f", "--no-stripspace", "-F", "-", commit],
            content.as_bytes(),
        )?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("write note to {notes_ref}: {}", output_detail(&output)))
        }
    }

    pub(crate) fn branch_note_anchor(&self, branch: &str) -> Result<Option<String>, String> {
        let output =
            self.output(["log", "--first-parent", "--format=%H%x00%s", &format!("refs/heads/{branch}"), "--"])?;
        if !output.status.success() {
            return Err(format!("find note anchor: {}", output_detail(&output)));
        }
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let Some((commit, subject)) = line.split_once('\0') else {
                return Err(format!("find note anchor: unexpected history record '{line}'"));
            };
            if is_branch_note_anchor(subject, branch) {
                return Ok(Some(commit.to_owned()));
            }
        }
        Ok(None)
    }

    pub(crate) fn has_note_anchor_candidate(&self, branch: &str, parent: &str) -> Result<bool, String> {
        Ok(!self.note_anchor_candidates(branch, parent)?.is_empty())
    }

    pub(crate) fn note_anchor(&self, branch: &str, parent: &str) -> Result<String, String> {
        let candidates = self.note_anchor_candidates(branch, parent)?;
        if candidates.is_empty() {
            return Ok(String::new());
        }

        let branch_notes = self.note_objects(BRANCH_NOTES_REF)?;
        for (commit, subject) in candidates {
            let mut name = subject.strip_prefix(ANCHOR_SUBJECT_PREFIX).unwrap_or_default().to_owned();
            if let Some(note_object) = branch_notes.get(&commit) {
                let output = self.output(["cat-file", "blob", note_object])?;
                if !output.status.success() {
                    return Err(format!("read branch note identity: {}", output_detail(&output)));
                }
                name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            }
            if name == branch {
                return Ok(commit);
            }
        }
        Ok(String::new())
    }

    pub(crate) fn rebased_note_anchor(&self, branch: &str, parent: &str, old_anchor: &str) -> Result<String, String> {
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
            return Err(format!("cannot recreate note anchor: {branch} is not checked out"));
        }
        let anchor =
            self.create_note_anchor(branch, None).map_err(|error| format!("recreate dropped note anchor: {error}"))?;
        Ok(anchor)
    }

    pub(crate) fn rename_note_anchor(&self, anchor: &str, new_branch: &str) -> Result<(), String> {
        if anchor.is_empty() {
            return Ok(());
        }
        let output =
            self.output(["notes", &format!("--ref={BRANCH_NOTES_REF}"), "add", "-f", "-m", new_branch, anchor])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("record renamed note anchor: {}", output_detail(&output)))
        }
    }

    pub(crate) fn commit_id(&self, reference: &str) -> Result<String, String> {
        let revision = format!("{reference}^{{commit}}");
        let output = self.output(["rev-parse", "--verify", &revision])?;
        if !output.status.success() {
            return Err(format!("resolve commit {reference}: {}", output_detail(&output)));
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

    pub(crate) fn fetch_note_ref(&self, remote: &str, notes_ref: &str) -> Result<bool, String> {
        self.fetch_notes_ref(remote, notes_ref)
    }

    pub(crate) fn fetch_note_ref_with_strategy(
        &self,
        remote: &str,
        notes_ref: &str,
        strategy: &str,
    ) -> Result<bool, String> {
        self.fetch_notes_ref_with_strategy(remote, notes_ref, strategy)
    }

    pub(crate) fn push_note_ref(&self, remote: &str, notes_ref: &str) -> Result<bool, String> {
        if !self.ref_exists(notes_ref)? {
            return Ok(false);
        }
        let refspec = format!("{notes_ref}:{notes_ref}");
        let output = self.output(["push", "--", remote, &refspec])?;
        if output.status.success() {
            Ok(true)
        } else {
            Err(format!(
                "push notes: {} (run 'git flow notes sync' to merge remote notes first)",
                output_detail(&output)
            ))
        }
    }

    pub(crate) fn full_notes_ref(&self, input: &str) -> Result<String, String> {
        let reference = if input.starts_with("refs/notes/") { input.to_owned() } else { format!("refs/notes/{input}") };
        let output = self.output(["check-ref-format", &reference])?;
        if output.status.success() { Ok(reference) } else { Err(format!("invalid notes ref '{input}'")) }
    }

    pub(crate) fn list_notes(&self, notes_ref: &str) -> Result<Vec<(String, String)>, String> {
        let output = self.output(["notes", &format!("--ref={notes_ref}"), "list"])?;
        if !output.status.success() {
            return Err(format!("list notes in {notes_ref}: {}", output_detail(&output)));
        }
        let stdout = String::from_utf8(output.stdout)
            .map_err(|_| format!("list notes in {notes_ref}: git output is not valid UTF-8"))?;
        let mut notes = Vec::new();
        for line in stdout.lines() {
            let mut fields = line.split_whitespace();
            let note_object =
                fields.next().ok_or_else(|| format!("list notes in {notes_ref}: unexpected output line '{line}'"))?;
            let object =
                fields.next().ok_or_else(|| format!("list notes in {notes_ref}: unexpected output line '{line}'"))?;
            if fields.next().is_some() {
                return Err(format!("list notes in {notes_ref}: unexpected output line '{line}'"));
            }
            let blob = self.output(["cat-file", "blob", note_object])?;
            if !blob.status.success() {
                return Err(format!("read note for {object}: {}", output_detail(&blob)));
            }
            let markdown = String::from_utf8(blob.stdout)
                .map_err(|_| format!("read note for {object}: note is not valid UTF-8"))?;
            notes.push((object.to_owned(), markdown));
        }
        Ok(notes)
    }

    /// Return the newest known commit time that changed each note attached to
    /// an annotated object in `notes_ref`. Notes can be updated long after their
    /// annotated commit, so note ordering uses this history rather than the
    /// annotated object's commit time.
    pub(crate) fn note_update_times(&self, notes_ref: &str) -> Result<BTreeMap<String, i64>, String> {
        let output = self.output(["log", "--full-history", "--format=commit:%ct", "--name-only", notes_ref, "--"])?;
        if !output.status.success() {
            return Err(format!("read note update times in {notes_ref}: {}", output_detail(&output)));
        }
        let stdout = String::from_utf8(output.stdout)
            .map_err(|_| format!("read note update times in {notes_ref}: git output is not valid UTF-8"))?;
        let mut updates = BTreeMap::new();
        let mut committed_at = None;
        for line in stdout.lines() {
            let line = line.trim();
            if let Some(timestamp) = line.strip_prefix("commit:") {
                committed_at = timestamp.parse::<i64>().ok();
                continue;
            }
            if line.is_empty() {
                continue;
            }
            let Some(timestamp) = committed_at else {
                continue;
            };
            let object = line.replace('/', "");
            updates
                .entry(object)
                .and_modify(|current: &mut i64| *current = (*current).max(timestamp))
                .or_insert(timestamp);
        }
        Ok(updates)
    }

    pub(crate) fn note_bytes(&self, notes_ref: &str, object: &str) -> Result<Vec<u8>, String> {
        let output = self.output(["notes", &format!("--ref={notes_ref}"), "list", object])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        let stdout = String::from_utf8(output.stdout)
            .map_err(|_| format!("list note for {object}: git output is not valid UTF-8"))?;
        let line = stdout.lines().next().ok_or_else(|| format!("no note found for object {object}"))?;
        let note_object = line
            .split_whitespace()
            .next()
            .ok_or_else(|| format!("list note for {object}: unexpected output line '{line}'"))?;
        let blob = self.output(["cat-file", "blob", note_object])?;
        if !blob.status.success() {
            return Err(format!("read note for {object}: {}", output_detail(&blob)));
        }
        Ok(blob.stdout)
    }

    pub(crate) fn push_notes(&self, remote: &str) -> Result<Vec<String>, String> {
        self.fetch_notes(remote)?;

        let mut pushed = Vec::new();
        let mut refspecs = Vec::new();
        for notes_ref in [COMMIT_NOTES_REF, BRANCH_NOTES_REF] {
            let output = self.output(["show-ref", "--verify", "--quiet", notes_ref])?;
            match output.status.code() {
                Some(0) => {
                    refspecs.push(format!("{notes_ref}:{notes_ref}"));
                    pushed.push(notes_ref.to_owned());
                }
                Some(1) => {}
                _ => {
                    return Err(format!("inspect local notes: {}", output_detail(&output)));
                }
            }
        }
        if refspecs.is_empty() {
            return Ok(pushed);
        }

        let mut args = vec!["push".to_owned(), "--".to_owned(), remote.to_owned()];
        args.extend(refspecs);
        let output = self.output(args)?;
        if output.status.success() { Ok(pushed) } else { Err(format!("push notes: {}", output_detail(&output))) }
    }

    fn note_anchor_candidates(&self, branch: &str, parent: &str) -> Result<Vec<(String, String)>, String> {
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
                subject.starts_with(ANCHOR_SUBJECT_PREFIX).then(|| (commit.to_owned(), subject.to_owned()))
            })
            .collect())
    }

    pub(crate) fn note_objects(&self, notes_ref: &str) -> Result<BTreeMap<String, String>, String> {
        let output = self.output(["notes", &format!("--ref={notes_ref}"), "list"])?;
        if !output.status.success() {
            return Err(format!("list notes in {notes_ref}: {}", output_detail(&output)));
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

    fn copy_note_ref(&self, notes_ref: &str, source: &str, destination: &str) -> Result<(), String> {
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
            return Err(format!("cannot copy note from {source} to {target}: destination has a different note"));
        }

        let output = self.output(["notes", &format!("--ref={notes_ref}"), "copy", source, &target])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("copy note from {source} to {destination}: {}", output_detail(&output)))
        }
    }

    fn fetch_notes_ref(&self, remote: &str, notes_ref: &str) -> Result<bool, String> {
        self.fetch_notes_ref_with_strategy(remote, notes_ref, "manual")
    }

    fn fetch_notes_ref_with_strategy(&self, remote: &str, notes_ref: &str, strategy: &str) -> Result<bool, String> {
        let output = self.output(["ls-remote", "--exit-code", "--", remote, notes_ref])?;
        match output.status.code() {
            Some(0) => {}
            Some(2) => return Ok(false),
            _ => {
                return Err(format!("inspect remote notes: {}", output_detail(&output)));
            }
        }

        let ref_id = NEXT_TEMP_REF.fetch_add(1, Ordering::Relaxed);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("allocate notes fetch ref: {error}"))?
            .as_nanos();
        let temporary_ref = format!("refs/notes/gitflow-sync/{}-{timestamp}-{ref_id}", process::id());
        let cleanup_ref = |reference: &str| {
            let _ = Command::new("git").args(["update-ref", "-d", reference]).current_dir(self.work_tree()).output();
        };

        let refspec = format!("+{notes_ref}:{temporary_ref}");
        let output = self.output(["fetch", "--no-tags", "--", remote, &refspec])?;
        if !output.status.success() {
            cleanup_ref(&temporary_ref);
            return Err(format!("fetch notes: {}", output_detail(&output)));
        }
        let output = self.output(["notes", &format!("--ref={notes_ref}"), "merge", "-s", strategy, &temporary_ref])?;
        cleanup_ref(&temporary_ref);
        if output.status.success() {
            Ok(true)
        } else {
            Err(format!(
                "merge remote notes ({strategy}) (resolve conflicts in .git/NOTES_MERGE_WORKTREE, then run \
                 git notes --ref={notes_ref} merge --commit, or git notes --ref={notes_ref} merge --abort): {}",
                output_detail(&output)
            ))
        }
    }
}
