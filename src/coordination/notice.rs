use crate::git::Repo;

use super::messages;

pub(crate) fn after_start(repo: &Repo) {
    println!(
        "Coordination: if you are an agent, register with 'git flow agents register --name \"<name>\" \
         --task \"<description>\"', find collaborators with 'git flow agents list', and check \
         'git flow messages inbox'."
    );
    print_pending(repo);
}

pub(crate) fn after_finish(repo: &Repo) {
    print_pending(repo);
}

pub(crate) fn after_commit(repo: &Repo) {
    print_pending(repo);
}

fn print_pending(repo: &Repo) {
    let Ok(Some((identity, count))) = messages::pending_count(repo) else {
        return;
    };
    let noun = if count == 1 { "message" } else { "messages" };
    println!("Coordination: {count} unresolved {noun} for {identity}; run 'git flow messages inbox'.");
}
