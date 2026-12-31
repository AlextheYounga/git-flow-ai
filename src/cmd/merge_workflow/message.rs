pub(super) fn nonempty_message(message: &str) -> Option<&str> {
    (!message.is_empty()).then_some(message)
}

pub(super) fn expand_message(message: &str, branch: &str, parent: &str) -> String {
    let mut expanded = String::with_capacity(message.len());
    let mut characters = message.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            expanded.push(character);
            continue;
        }
        match characters.next() {
            Some('b') => expanded.push_str(branch),
            Some('B') => expanded.push_str(&format!("refs/heads/{branch}")),
            Some('p') => expanded.push_str(parent),
            Some('P') => expanded.push_str(&format!("refs/heads/{parent}")),
            Some('%') => expanded.push('%'),
            Some(other) => {
                expanded.push('%');
                expanded.push(other);
            }
            None => expanded.push('%'),
        }
    }
    expanded
}
