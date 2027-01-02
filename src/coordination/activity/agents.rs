use std::{
    path::{Path, PathBuf},
    slice,
};

use crate::{harness::path_in_roots, opencode};

use super::{ACTIVITY_WINDOW_SECONDS, AgentObservation, CACHE_TTL_SECONDS, Worktree, claude, codex, pi, process};

pub(super) struct RawAgent {
    pub observation: AgentObservation,
    pub session_directory: Option<PathBuf>,
}

struct LocatedAgent {
    worktree: usize,
    observation: AgentObservation,
}

pub(super) fn discover(worktrees: &[Worktree], now: i64) -> Vec<Vec<AgentObservation>> {
    let outer_cutoff = now.saturating_sub(ACTIVITY_WINDOW_SECONDS + CACHE_TTL_SECONDS);
    let roots = worktrees.iter().map(|worktree| worktree.path.clone()).collect::<Vec<_>>();
    let cutoff_ms = outer_cutoff.saturating_mul(1_000);
    let mut store = opencode::recent_sessions(&roots, cutoff_ms).into_iter().map(opencode_agent).collect::<Vec<_>>();
    store.extend(claude::scan(outer_cutoff));
    store.extend(codex::scan(outer_cutoff));
    store.extend(pi::scan(outer_cutoff));
    let process_observations = process::scan();

    let located_store = store.into_iter().filter_map(|agent| locate(agent, worktrees)).collect::<Vec<_>>();
    let located_process =
        process_observations.into_iter().filter_map(|agent| locate(agent, worktrees)).collect::<Vec<_>>();
    let merged = merge_process(located_store, located_process);
    let mut groups = vec![Vec::new(); worktrees.len()];
    for agent in merged {
        if let Some(group) = groups.get_mut(agent.worktree) {
            group.push(agent.observation);
        }
    }
    for group in &mut groups {
        sort_agents(group);
    }
    groups
}

fn opencode_agent(activity: opencode::OpenCodeActivity) -> RawAgent {
    let opencode::OpenCodeActivity { session_id, parent_session_id, directory, workdir, last_activity_at_ms, model } =
        activity;
    RawAgent {
        observation: AgentObservation {
            harness: "opencode".to_owned(),
            evidence: "session_store".to_owned(),
            session_id: Some(session_id),
            parent_session_id,
            model,
            workdir: workdir.map(|path| path.to_string_lossy().into_owned()),
            last_activity_at: last_activity_at_ms.map(|timestamp| timestamp.div_euclid(1_000)),
            pid: None,
        },
        session_directory: (!directory.is_empty()).then(|| PathBuf::from(directory)),
    }
}

fn locate(raw: RawAgent, worktrees: &[Worktree]) -> Option<LocatedAgent> {
    let RawAgent { observation, session_directory } = raw;
    let actual =
        observation.workdir.as_deref().map(|workdir| effective_path(Path::new(workdir), session_directory.as_deref()));
    let worktree = actual
        .as_deref()
        .and_then(|path| containing_worktree(path, worktrees))
        .or_else(|| session_directory.as_deref().and_then(|path| containing_worktree(path, worktrees)));
    let worktree = worktree?;
    Some(LocatedAgent { worktree, observation })
}

fn effective_path(path: &Path, session_directory: Option<&Path>) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if let Some(directory) = session_directory {
        directory.join(path)
    } else {
        path.to_path_buf()
    }
}

fn containing_worktree(path: &Path, worktrees: &[Worktree]) -> Option<usize> {
    let mut selected: Option<(usize, usize)> = None;
    for (index, worktree) in worktrees.iter().enumerate() {
        if !path_in_roots(path, slice::from_ref(&worktree.path)) {
            continue;
        }
        let depth = worktree.path.components().count();
        if selected.is_none_or(|(_, selected_depth)| depth > selected_depth) {
            selected = Some((index, depth));
        }
    }
    selected.map(|(index, _)| index)
}

fn merge_process(mut store: Vec<LocatedAgent>, process: Vec<LocatedAgent>) -> Vec<LocatedAgent> {
    for process_agent in process {
        let matching = store.iter().position(|candidate| same_session(candidate, &process_agent));
        if let Some(index) = matching {
            let target = &mut store[index];
            if target.observation.pid.is_none() {
                target.observation.pid = process_agent.observation.pid;
            }
            if target.observation.workdir.is_none() {
                target.observation.workdir = process_agent.observation.workdir;
            }
        } else {
            store.push(process_agent);
        }
    }
    store
}

fn same_session(left: &LocatedAgent, right: &LocatedAgent) -> bool {
    left.worktree == right.worktree
        && left.observation.harness == right.observation.harness
        && left.observation.session_id.is_some()
        && left.observation.session_id == right.observation.session_id
}

pub(super) fn sort_agents(agents: &mut [AgentObservation]) {
    agents.sort_by(|left, right| {
        right
            .last_activity_at
            .cmp(&left.last_activity_at)
            .then_with(|| left.harness.cmp(&right.harness))
            .then_with(|| left.session_id.cmp(&right.session_id))
            .then_with(|| left.workdir.cmp(&right.workdir))
            .then_with(|| left.pid.cmp(&right.pid))
    });
}
