#[path = "cmd/checkout.rs"]
mod checkout;
#[path = "cmd/checkout_worktree.rs"]
mod checkout_worktree;
#[path = "cmd/checkout_worktree_paths.rs"]
mod checkout_worktree_paths;
#[path = "cmd/chronology.rs"]
mod chronology;
#[path = "cmd/config.rs"]
mod config;
#[path = "cmd/coordination_activity.rs"]
mod coordination_activity;
#[path = "cmd/coordination_agents.rs"]
mod coordination_agents;
#[path = "cmd/coordination_messages.rs"]
mod coordination_messages;
#[path = "cmd/coordination_sync.rs"]
mod coordination_sync;
#[path = "cmd/delete.rs"]
mod delete;
#[path = "cmd/delete_shorthand.rs"]
mod delete_shorthand;
#[path = "cmd/delete_sync.rs"]
mod delete_sync;
#[path = "cmd/delete_worktree.rs"]
mod delete_worktree;
#[path = "cmd/delete_worktree_merge.rs"]
mod delete_worktree_merge;
#[path = "cmd/finish.rs"]
mod finish;
#[path = "cmd/finish_nonstandard.rs"]
mod finish_nonstandard;
#[path = "cmd/finish_parent_sync.rs"]
mod finish_parent_sync;
#[path = "cmd/finish_push.rs"]
mod finish_push;
#[path = "cmd/finish_push_config.rs"]
mod finish_push_config;
#[path = "cmd/finish_push_recovery.rs"]
mod finish_push_recovery;
#[path = "cmd/finish_push_support.rs"]
mod finish_push_support;
#[path = "cmd/finish_shorthand.rs"]
mod finish_shorthand;
#[path = "cmd/finish_sync.rs"]
mod finish_sync;
#[path = "cmd/finish_worktree.rs"]
mod finish_worktree;
#[path = "cmd/finish_worktree_landing.rs"]
mod finish_worktree_landing;
#[path = "cmd/finish_worktree_preflight.rs"]
mod finish_worktree_preflight;
#[path = "cmd/finish_worktree_recovery.rs"]
mod finish_worktree_recovery;
#[path = "cmd/finish_worktree_support.rs"]
mod finish_worktree_support;
#[path = "cmd/hooks_finish.rs"]
mod hooks_finish;
#[path = "cmd/hooks_git.rs"]
mod hooks_git;
#[path = "cmd/hooks_git_fallback.rs"]
mod hooks_git_fallback;
#[path = "cmd/hooks_lifecycle.rs"]
mod hooks_lifecycle;
#[path = "cmd/hooks_start.rs"]
mod hooks_start;
#[path = "cmd/hooks_support.rs"]
mod hooks_support;
#[path = "cmd/init.rs"]
mod init;
#[path = "cmd/integrate.rs"]
mod integrate;
#[path = "cmd/integrate_autoupdate.rs"]
mod integrate_autoupdate;
#[path = "cmd/integrate_conflicts.rs"]
mod integrate_conflicts;
#[path = "cmd/integrate_errors.rs"]
mod integrate_errors;
#[path = "cmd/integrate_state.rs"]
mod integrate_state;
#[path = "cmd/integrate_strategy.rs"]
mod integrate_strategy;
#[path = "cmd/integrate_support.rs"]
mod integrate_support;
#[path = "cmd/integrate_tags.rs"]
mod integrate_tags;
#[path = "cmd/list.rs"]
mod list;
#[path = "cmd/list_worktree_cli.rs"]
mod list_worktree_cli;
#[path = "cmd/list_worktree_markers.rs"]
mod list_worktree_markers;
#[path = "cmd/list_worktrees.rs"]
mod list_worktrees;
#[path = "cmd/merge_safety.rs"]
mod merge_safety;
#[path = "cmd/note_reminders.rs"]
mod note_reminders;
#[path = "cmd/notes_add.rs"]
mod notes_add;
#[path = "cmd/notes_inspect.rs"]
mod notes_inspect;
#[path = "cmd/notes_lifecycle.rs"]
mod notes_lifecycle;
#[path = "cmd/notes_list.rs"]
mod notes_list;
#[path = "cmd/notes_remote.rs"]
mod notes_remote;
#[path = "cmd/notes_review.rs"]
mod notes_review;
#[path = "cmd/notes_start.rs"]
mod notes_start;
#[path = "cmd/notes_support.rs"]
mod notes_support;
#[path = "cmd/notes_sync.rs"]
mod notes_sync;
#[path = "cmd/overview.rs"]
mod overview;
#[path = "cmd/prompts.rs"]
mod prompts;
#[path = "cmd/publish.rs"]
mod publish;
#[path = "cmd/publish_push_option.rs"]
mod publish_push_option;
#[path = "cmd/recall.rs"]
mod recall;
#[path = "cmd/release_ship.rs"]
mod release_ship;
#[path = "cmd/remote_feature_support.rs"]
mod remote_feature_support;
#[path = "cmd/rename.rs"]
mod rename;
#[path = "cmd/skills.rs"]
mod skills;
#[path = "cmd/start.rs"]
mod start;
#[cfg(unix)]
#[path = "cmd/start_prompt.rs"]
mod start_prompt;
#[path = "cmd/start_worktree.rs"]
mod start_worktree;
#[path = "cmd/start_worktree_options.rs"]
mod start_worktree_options;
#[path = "cmd/start_worktree_paths.rs"]
mod start_worktree_paths;
#[path = "cmd/status.rs"]
mod status;
#[path = "cmd/status_worktrees.rs"]
mod status_worktrees;
#[path = "cmd/support.rs"]
mod support;
#[path = "cmd/track.rs"]
mod track;
#[path = "cmd/update.rs"]
mod update;
#[path = "cmd/update_conflicts.rs"]
mod update_conflicts;
#[path = "cmd/update_state.rs"]
mod update_state;
#[path = "cmd/update_support.rs"]
mod update_support;
#[path = "cmd/version.rs"]
mod version;
#[path = "cmd/worktree.rs"]
mod worktree;
#[path = "cmd/worktree_activity.rs"]
mod worktree_activity;
#[path = "cmd/worktree_listing_failures.rs"]
mod worktree_listing_failures;
#[path = "cmd/worktree_prune.rs"]
mod worktree_prune;
#[path = "cmd/worktree_remove_all.rs"]
mod worktree_remove_all;
#[path = "cmd/worktree_shared_config.rs"]
mod worktree_shared_config;
#[path = "cmd/worktree_validation.rs"]
mod worktree_validation;
