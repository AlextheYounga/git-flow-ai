pub(crate) const REVIEW_MARKER: &str = "<!-- git-flow:review -->";

pub(crate) enum NoteSection<'a> {
    Planning(&'a str),
    Review(&'a str),
}

pub(crate) fn sections(note: &str) -> Vec<NoteSection<'_>> {
    let mut sections = Vec::new();
    let mut planning = true;
    let mut section_start = 0usize;
    let mut offset = 0usize;

    for line in note.split_inclusive('\n') {
        let content = line.strip_suffix('\n').unwrap_or(line);
        let content = content.strip_suffix('\r').unwrap_or(content);
        if content == REVIEW_MARKER {
            push_section(&mut sections, planning, &note[section_start..offset]);
            section_start = offset + line.len();
            planning = false;
        }
        offset += line.len();
    }
    push_section(&mut sections, planning, &note[section_start..]);
    sections
}

pub(crate) fn format_record(reviewed_commit: &str, recorded_at: &str, body: &str) -> String {
    format!("{REVIEW_MARKER}\n## Review\n\nReviewed commit: {reviewed_commit}\nRecorded: {recorded_at}\n\n{body}")
}

pub(crate) fn contains_marker(body: &str) -> bool {
    body.lines().any(|line| line == REVIEW_MARKER)
}

fn push_section<'a>(sections: &mut Vec<NoteSection<'a>>, planning: bool, text: &'a str) {
    if text.trim().is_empty() {
        return;
    }
    sections.push(if planning { NoteSection::Planning(text) } else { NoteSection::Review(text) });
}
