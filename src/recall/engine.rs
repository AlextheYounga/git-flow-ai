use crate::recall::model;
use std::collections::{BTreeMap, BTreeSet};

use crate::authorship;
use crate::coordination::messages;
use crate::prompts::{display_text, prompts_for_commits};
use crate::provenance::CommitInfo;

use anyhow::{Context, Result, bail};

use crate::recall::git::GitRepository;
use crate::recall::model::{
    ChangedPath, CommitRecord, Coverage, Evidence, EvidenceSource, Reachability, RecallOptions, RecallOutput,
    evidence_from_text, legacy_scope_matches, subject_scope_matches,
};
use crate::recall::path::{Locality, PathKind, PathSearch, ResolvedPath, levels_for};
use crate::reviews::{self, NoteSection};

type Candidates = BTreeMap<String, BTreeSet<String>>;

pub(crate) fn run(options: &RecallOptions) -> Result<RecallOutput> {
    if options.locality != Locality::Exact && options.path.is_empty() && !options.changed {
        bail!("--locality requires --path or --changed");
    }

    let git = GitRepository::discover()?;
    let branch = git.branch_name();
    let head = git.head();
    let branch_mode = options.path.is_empty()
        && options.scope.is_empty()
        && !options.changed
        && options.commit.is_none()
        && options.search.is_none()
        && options.kind.is_empty();
    let changed_paths = if options.changed || branch_mode { git.changed_paths()? } else { Vec::new() };

    let mut refs_searched = Vec::new();
    let (candidates, mode, selection_window, path_searches) = if branch_mode {
        let (candidates, selection_window) = branch_candidates(&git, branch.as_deref(), head.as_deref())?;
        refs_searched =
            branch.as_ref().map_or_else(|| vec!["HEAD".to_owned()], |branch| vec![format!("refs/heads/{branch}")]);
        (candidates, "branch".to_owned(), selection_window, Vec::new())
    } else {
        let (candidates, path_searches) = query_candidates(options, &git, &changed_paths, &mut refs_searched)?;
        (candidates, "query".to_owned(), None, path_searches)
    };

    let pending_messages = match branch.as_deref() {
        Some(branch) => messages::pending_for_branch(git.repo(), branch)
            .map_err(anyhow::Error::msg)
            .context("read coordination messages for the current branch")?,
        None => Vec::new(),
    };
    let candidate_count = candidates.len();
    let reachability = git.reachability()?;
    let mut records = Vec::new();
    for (oid, reasons) in &candidates {
        let data = git.read_commit(oid)?;
        let record = make_record(options, data, reasons.iter().cloned().collect(), reachability.label(oid))?;
        if let Some(record) = record {
            records.push(record);
        }
    }
    sort_records(&mut records, &path_searches, branch_mode);

    let omitted_records = options.limit.map_or(0, |limit| records.len().saturating_sub(limit));
    if let Some(limit) = options.limit {
        records.truncate(limit);
    }
    if options.prompts {
        attach_prompts(&git, &mut records, options.full);
    }
    if options.authorship {
        attach_authorship(&git, &mut records);
    }

    Ok(RecallOutput {
        branch,
        head,
        changed_paths,
        messages: pending_messages,
        commits: records,
        coverage: Coverage {
            mode,
            selection_window,
            refs_searched,
            path_searches,
            shallow_history: git.is_shallow(),
            candidates_examined: candidate_count,
            truncated: omitted_records > 0,
            omitted_records,
            omitted_evidence: 0,
            omitted_prompts: 0,
            omitted_models: 0,
            omitted_messages: 0,
            budget_bytes: None,
        },
    })
}

fn branch_candidates(
    git: &GitRepository,
    branch: Option<&str>,
    head: Option<&str>,
) -> Result<(Candidates, Option<String>)> {
    let mut candidates = Candidates::new();
    let Some(head) = head else {
        return Ok((candidates, None));
    };
    let Some(branch) = branch else {
        candidates.insert(head.to_owned(), BTreeSet::from(["branch:detached-head".to_owned()]));
        return Ok((candidates, None));
    };
    let (history, anchor) = git.branch_history(branch, head)?;
    for oid in history {
        candidates.entry(oid).or_default().insert("branch:recent".to_owned());
    }
    let selection_window =
        anchor.is_none().then(|| "up to latest 20 first-parent commits; no branch anchor found".to_owned());
    if let Some(anchor) = anchor {
        candidates.entry(anchor).or_default().insert("branch:anchor".to_owned());
    }
    Ok((candidates, selection_window))
}

fn query_candidates(
    options: &RecallOptions,
    git: &GitRepository,
    changed_paths: &[ChangedPath],
    refs_searched: &mut Vec<String>,
) -> Result<(Candidates, Vec<PathSearch>)> {
    let mut candidates = Candidates::new();
    let mut path_searches = Vec::new();
    if let Some(revision) = options.commit.as_deref() {
        let oid = git.resolve_commit(revision)?;
        add_candidate(&mut candidates, oid, format!("commit:{revision}"));
    }

    for path in &options.path {
        let resolved = git.resolve_path(path)?;
        add_path_levels(&mut candidates, &mut path_searches, git, resolved, options.locality, "")?;
    }

    if options.changed {
        for path in changed_paths {
            let resolved = git.resolve_repo_path(&path.path)?;
            add_path_levels(&mut candidates, &mut path_searches, git, resolved, options.locality, "changed:")?;
        }
    }

    if !options.scope.is_empty() || options.path.is_empty() && !options.changed && options.commit.is_none() {
        let (all_commits, refs) = git.all_commits()?;
        *refs_searched = refs;
        for scope in &options.scope {
            for oid in git.path_scope_commits(scope)? {
                add_candidate(&mut candidates, oid, format!("path-scope:{scope}"));
            }
            for oid in &all_commits {
                let data = git.read_commit_metadata(oid)?;
                if subject_scope_matches(&data.subject, scope) || legacy_scope_matches(&data.body, scope) {
                    add_candidate(&mut candidates, oid.clone(), format!("scope:{scope}"));
                }
            }
        }
        if options.scope.is_empty() {
            let reason = if options.search.is_some() { "search:history" } else { "history:all-refs" };
            for oid in all_commits {
                add_candidate(&mut candidates, oid, reason.to_owned());
            }
        }
    }

    if refs_searched.is_empty() && (!options.path.is_empty() || options.changed) {
        *refs_searched = git.refs_searched()?;
    }

    Ok((candidates, path_searches))
}

fn add_path_levels(
    candidates: &mut Candidates,
    path_searches: &mut Vec<PathSearch>,
    git: &GitRepository,
    resolved: ResolvedPath,
    locality: Locality,
    reason_prefix: &str,
) -> Result<()> {
    let levels = levels_for(&resolved, locality);
    for level in &levels {
        let follow = level.kind == PathKind::File;
        let reason_kind = if level.target { level.kind.as_str() } else { "ancestor-directory" };
        let reason = format!("{reason_prefix}{reason_kind}:{}", level.path);
        for oid in git.path_history(&level.path, follow)? {
            add_candidate(candidates, oid, reason.clone());
        }
    }
    path_searches.push(PathSearch { path: resolved.relative, kind: resolved.kind, locality, levels });
    Ok(())
}

fn sort_records(records: &mut Vec<CommitRecord>, path_searches: &[PathSearch], branch_mode: bool) {
    let mut ranked = records
        .drain(..)
        .map(|record| (record_priority(&record, path_searches, branch_mode), record))
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| right.1.timestamp.cmp(&left.1.timestamp))
            .then_with(|| left.1.id.cmp(&right.1.id))
    });
    *records = ranked.into_iter().map(|(_, record)| record).collect();
}

fn record_priority(record: &CommitRecord, path_searches: &[PathSearch], branch_mode: bool) -> usize {
    if branch_mode {
        return if record.matched_by.iter().any(|reason| reason == "branch:anchor" || reason == "branch:detached-head") {
            0
        } else {
            1
        };
    }

    let mut priority = 100;
    for reason in &record.matched_by {
        let reason = reason.strip_prefix("changed:").unwrap_or(reason);
        if reason.starts_with("file:") || reason.starts_with("directory:") || reason.starts_with("commit:") {
            priority = 0;
        } else if let Some(directory) = reason.strip_prefix("ancestor-directory:") {
            for search in path_searches {
                if let Some(position) = search.levels.iter().position(|level| !level.target && level.path == directory)
                {
                    priority = priority.min(position);
                }
            }
        }
    }
    priority
}

fn make_record(
    options: &RecallOptions,
    data: model::CommitData,
    matched_by: Vec<String>,
    reachability: Reachability,
) -> Result<Option<CommitRecord>> {
    let mut evidence = if options.full {
        vec![Evidence { source: EvidenceSource::Commit, kind: None, text: data.message.clone() }]
    } else {
        evidence_from_text(EvidenceSource::Body, &data.body)
    };
    if let Some(note) = data.note.as_deref() {
        if options.full {
            evidence.push(Evidence { source: EvidenceSource::Note, kind: None, text: note.to_owned() });
        } else {
            for section in reviews::sections(note) {
                match section {
                    NoteSection::Planning(text) => {
                        evidence.extend(evidence_from_text(EvidenceSource::Note, text));
                    }
                    NoteSection::Review(text) => {
                        evidence.push(Evidence {
                            source: EvidenceSource::Review,
                            kind: None,
                            text: text.trim().to_owned(),
                        });
                    }
                }
            }
        }
    }

    if let Some(search) = options.search.as_deref().map(LiteralSearch::new).transpose()? {
        let mut matching = Vec::new();
        for item in evidence {
            if search.is_match(&item.text) {
                matching.push(item);
            }
        }
        evidence = matching;
        if evidence.is_empty() && !search.is_match(&data.subject) {
            return Ok(None);
        }
    }
    if !options.kind.is_empty() {
        evidence.retain(|item| item.kind.is_some_and(|kind| options.kind.contains(&kind)));
        if evidence.is_empty() {
            return Ok(None);
        }
    }

    Ok(Some(CommitRecord {
        id: data.id,
        short_id: data.short_id,
        timestamp: data.timestamp,
        subject: data.subject,
        matched_by,
        reachability,
        evidence,
        prompts: Vec::new(),
        models: if options.authorship { data.model_trailers } else { Vec::new() },
    }))
}

/// Attach recorded user prompts to already-filtered recall records. Reads and
/// (when enabled) derives missing prompt notes into the local-only
/// `refs/notes/prompts` ref. Never fails a recall when prompt storage or
/// OpenCode's database is unavailable.
fn attach_prompts(git: &GitRepository, records: &mut [CommitRecord], full: bool) {
    if records.is_empty() || git.repo().is_bare() {
        return;
    }
    let commits: Vec<CommitInfo> = records
        .iter()
        .map(|record| CommitInfo {
            id: record.id.clone(),
            short_id: record.short_id.clone(),
            time: record.timestamp,
            subject: record.subject.clone(),
        })
        .collect();
    let prompts = prompts_for_commits(git.repo(), &commits);
    for record in records.iter_mut() {
        let Some(records) = prompts.get(&record.id) else {
            continue;
        };
        record.prompts = records.iter().map(|prompt| display_text(&prompt.text, full)).collect();
    }
}

/// Attach recorded model authorship to already-filtered recall records.
/// Existing notes are always read; in notes mode, missing notes are lazily
/// derived from OpenCode and persisted in the local-only
/// `refs/notes/authorship` ref. Never fails a recall when authorship storage
/// or OpenCode's database is unavailable.
fn attach_authorship(git: &GitRepository, records: &mut [CommitRecord]) {
    if records.is_empty() || git.repo().is_bare() {
        return;
    }
    let commits: Vec<CommitInfo> = records
        .iter()
        .map(|record| CommitInfo {
            id: record.id.clone(),
            short_id: record.short_id.clone(),
            time: record.timestamp,
            subject: record.subject.clone(),
        })
        .collect();
    let notes = authorship::records_for_commits(git.repo(), &commits, true);
    for record in records.iter_mut() {
        let mut models: BTreeSet<String> = record.models.iter().cloned().collect();
        if let Some(records) = notes.get(&record.id) {
            models.extend(authorship::model_names(records));
        }
        record.models = models.into_iter().collect();
    }
}

struct LiteralSearch {
    regex: regex::Regex,
}

impl LiteralSearch {
    fn new(pattern: &str) -> Result<Self> {
        let regex = regex::RegexBuilder::new(&regex::escape(pattern))
            .case_insensitive(true)
            .build()
            .with_context(|| format!("could not build literal search for {pattern:?}"))?;
        Ok(Self { regex })
    }

    fn is_match(&self, text: &str) -> bool {
        self.regex.is_match(text)
    }
}

fn add_candidate(candidates: &mut Candidates, oid: String, reason: String) {
    candidates.entry(oid).or_default().insert(reason);
}
