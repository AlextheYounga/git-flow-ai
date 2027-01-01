use serde::Serialize;

use crate::coordination::agents::ObservedActivity;

pub(crate) const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct StatusOutput {
    pub schema_version: u32,
    pub complete: bool,
    pub branch: BranchSection,
    pub base: BaseSection,
    pub upstream: UpstreamSection,
    pub context: ContextSection,
    pub messages: MessagesSection,
    pub participants: ParticipantsSection,
    pub worktrees: WorktreesSection,
    pub skills: SkillsSection,
    pub attention: Vec<AttentionItem>,
}

impl StatusOutput {
    pub(crate) fn new(branch: BranchSection) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            complete: true,
            branch,
            base: BaseSection::default(),
            upstream: UpstreamSection::default(),
            context: ContextSection::default(),
            messages: MessagesSection::default(),
            participants: ParticipantsSection::default(),
            worktrees: WorktreesSection::default(),
            skills: SkillsSection::default(),
            attention: Vec::new(),
        }
    }

    pub(crate) fn attention(&mut self, kind: &str, message: String) {
        self.attention.push(AttentionItem { kind: kind.to_owned(), message });
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct BranchSection {
    pub state: String,
    pub name: Option<String>,
    pub detached: bool,
    pub flow_role: Option<String>,
    pub topic_type: Option<String>,
    pub head: Option<String>,
    pub head_subject: Option<String>,
    pub checkout: CheckoutSection,
    pub changes: ChangesSection,
    pub operation: OperationSection,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct CheckoutSection {
    pub state: String,
    pub path: Option<String>,
    pub present: Option<bool>,
    pub managed: Option<bool>,
    pub main: Option<bool>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ChangesSection {
    pub state: String,
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub conflicts: usize,
    pub total: usize,
    pub returned: usize,
    pub truncated: bool,
    pub entries: Vec<ChangeEntry>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ChangeEntry {
    pub path: String,
    pub index: String,
    pub worktree: String,
    pub conflicted: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct OperationSection {
    pub state: String,
    pub git_operation: Option<String>,
    pub action: Option<String>,
    pub step: Option<String>,
    pub branch_type: Option<String>,
    pub branch_name: Option<String>,
    pub target_branch: Option<String>,
    pub child_branches: Vec<String>,
    pub updated_branches: Vec<String>,
    pub continue_command: Option<String>,
    pub abort_command: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct BaseSection {
    pub state: String,
    pub parent: Option<String>,
    pub start_point: Option<String>,
    pub local: Option<RelationSection>,
    pub start_local: Option<RelationSection>,
    pub remote: Option<RelationSection>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct RelationSection {
    pub state: String,
    pub reference: Option<String>,
    pub source: String,
    pub ahead: Option<usize>,
    pub behind: Option<usize>,
    pub includes_reference: Option<bool>,
    pub merge_base: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct UpstreamSection {
    pub state: String,
    pub tracking_branch: Option<String>,
    pub remote: String,
    pub relation: Option<RelationSection>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ContextSection {
    pub state: String,
    pub anchor: Option<String>,
    pub note: NoteSection,
    pub commits: CommitList,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct NoteSection {
    pub state: String,
    pub content: Option<String>,
    pub total_chars: usize,
    pub truncated: bool,
    pub updated_at: Option<i64>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct CommitList {
    pub state: String,
    pub total: usize,
    pub returned: usize,
    pub truncated: bool,
    pub entries: Vec<CommitEntry>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct CommitEntry {
    pub id: String,
    pub short_id: String,
    pub timestamp: i64,
    pub subject: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct MessagesSection {
    pub state: String,
    pub identity: Option<String>,
    pub identity_source: Option<String>,
    pub branch: Option<String>,
    pub pending: MessageList,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct MessageList {
    pub total: usize,
    pub returned: usize,
    pub truncated: bool,
    pub entries: Vec<MessageEntry>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct MessageEntry {
    pub id: String,
    pub branch: String,
    pub from: String,
    pub sender_branch: Option<String>,
    pub commit: String,
    pub created_at: i64,
    pub external: bool,
    pub in_reply_to: Option<String>,
    pub body: String,
    pub body_truncated: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ParticipantsSection {
    pub state: String,
    pub total: usize,
    pub returned: usize,
    pub truncated: bool,
    pub entries: Vec<ParticipantEntry>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ParticipantEntry {
    pub id: String,
    pub name: Option<String>,
    pub identity: Option<String>,
    pub model: Option<String>,
    pub task: String,
    pub session_id: Option<String>,
    pub locations: Vec<ParticipantLocation>,
    pub registered_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_observed_activity: Option<ObservedActivity>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ParticipantLocation {
    pub path: String,
    pub branch: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct WorktreesSection {
    pub state: String,
    pub total: usize,
    pub returned: usize,
    pub truncated: bool,
    pub entries: Vec<WorktreeEntry>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct WorktreeEntry {
    pub path: String,
    pub branch: Option<String>,
    pub detached: bool,
    pub main: bool,
    pub managed: bool,
    pub present: Option<bool>,
    pub changed_files: Option<usize>,
    pub diff_stat: Option<DiffStat>,
    pub untracked_files: Option<usize>,
    pub last_commit_subject: Option<String>,
    pub last_commit_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_identity: Option<String>,
    pub reported_participant_ids: Vec<String>,
    pub detail: Option<String>,
}

/// Tracked working-tree changes versus HEAD (staged and unstaged), mirroring
/// the `git diff` summary the user's prompt shows per worktree. Untracked
/// files are reported separately because diff never counts them.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct DiffStat {
    pub files: usize,
    pub insertions: usize,
    pub deletions: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct SkillsSection {
    pub state: String,
    pub global: SkillScopeSection,
    pub local: SkillScopeSection,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct SkillScopeSection {
    pub state: String,
    pub path: Option<String>,
    pub skills: Vec<SkillEntry>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SkillEntry {
    pub name: String,
    pub status: String,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct AttentionItem {
    pub kind: String,
    pub message: String,
}
