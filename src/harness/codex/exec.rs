pub(super) struct CommandSpec {
    pub(super) command: String,
    pub(super) workdir: Option<String>,
}

/// Extract literal `tools.exec_command({ cmd, workdir })` calls from a Codex
/// `exec` JavaScript tool input. Only literal string properties are accepted;
/// dynamic expressions are skipped rather than guessed.
pub(super) fn extract_exec_commands(input: &str) -> Vec<CommandSpec> {
    let mut commands = Vec::new();
    let mut search = 0;
    while let Some(relative) = input[search..].find("exec_command") {
        let position = search + relative;
        let after_name = position + "exec_command".len();
        search = after_name;
        let before = input[..position].chars().next_back();
        let after = input[after_name..].chars().next();
        if before.is_some_and(is_identifier_char) || after.is_some_and(is_identifier_char) {
            continue;
        }
        let mut index = skip_whitespace(input, after_name);
        if input.as_bytes().get(index) != Some(&b'(') {
            continue;
        }
        index = skip_whitespace(input, index + 1);
        if input.as_bytes().get(index) != Some(&b'{') {
            continue;
        }
        let Some(end) = matching_delimiter(input, index, b'{', b'}') else {
            continue;
        };
        let properties = parse_object_properties(&input[index + 1..end]);
        if let Some(command) = properties.0 {
            commands.push(CommandSpec { command, workdir: properties.1 });
        }
    }
    commands
}

fn parse_object_properties(body: &str) -> (Option<String>, Option<String>) {
    let mut command = None;
    let mut workdir = None;
    let mut index = skip_whitespace(body, 0);
    while index < body.len() {
        let Some((key, next)) = parse_key(body, index) else {
            break;
        };
        index = skip_whitespace(body, next);
        if body.as_bytes().get(index) != Some(&b':') {
            break;
        }
        index = skip_whitespace(body, index + 1);
        if matches!(body.as_bytes().get(index), Some(b'"' | b'\'' | b'`')) {
            if let Some((value, next)) = parse_js_string(body, index) {
                if key == "cmd" {
                    command = Some(value);
                } else if key == "workdir" {
                    workdir = Some(value);
                }
                index = next;
            } else {
                break;
            }
        } else {
            index = skip_value(body, index);
        }
        index = skip_whitespace(body, index);
        if body.as_bytes().get(index) == Some(&b',') {
            index = skip_whitespace(body, index + 1);
        } else if index < body.len() {
            break;
        }
    }
    (command, workdir)
}

fn parse_key(input: &str, index: usize) -> Option<(String, usize)> {
    if matches!(input.as_bytes().get(index), Some(b'"' | b'\'' | b'`')) {
        return parse_js_string(input, index);
    }
    let mut end = index;
    while input.as_bytes().get(end).is_some_and(|byte| is_identifier_char(*byte as char)) {
        end += 1;
    }
    (end > index).then(|| (input[index..end].to_owned(), end))
}

fn parse_js_string(input: &str, index: usize) -> Option<(String, usize)> {
    let quote = *input.as_bytes().get(index)?;
    if !matches!(quote, b'"' | b'\'' | b'`') {
        return None;
    }
    let mut output = String::new();
    let mut cursor = index + 1;
    while cursor < input.len() {
        let byte = input.as_bytes()[cursor];
        if byte == quote {
            return Some((output, cursor + 1));
        }
        if byte == b'\\' {
            cursor += 1;
            let escaped = *input.as_bytes().get(cursor)?;
            match escaped {
                b'n' => output.push('\n'),
                b'r' => output.push('\r'),
                b't' => output.push('\t'),
                b'b' => output.push('\u{0008}'),
                b'f' => output.push('\u{000c}'),
                b'u' => {
                    let hex = input.get(cursor + 1..cursor + 5)?;
                    let code = u32::from_str_radix(hex, 16).ok()?;
                    output.push(char::from_u32(code)?);
                    cursor += 4;
                }
                b'x' => {
                    let hex = input.get(cursor + 1..cursor + 3)?;
                    let code = u8::from_str_radix(hex, 16).ok()?;
                    output.push(char::from(code));
                    cursor += 2;
                }
                other => output.push(char::from(other)),
            }
            cursor += 1;
        } else {
            let character = input[cursor..].chars().next()?;
            output.push(character);
            cursor += character.len_utf8();
        }
    }
    None
}

fn skip_value(input: &str, index: usize) -> usize {
    let Some(&byte) = input.as_bytes().get(index) else {
        return input.len();
    };
    match byte {
        b'{' | b'[' | b'(' => {
            let (open, close) = match byte {
                b'{' => (b'{', b'}'),
                b'[' => (b'[', b']'),
                _ => (b'(', b')'),
            };
            matching_delimiter(input, index, open, close).map_or(input.len(), |end| end + 1)
        }
        _ => {
            let mut cursor = index;
            while cursor < input.len() {
                match input.as_bytes()[cursor] {
                    b',' | b'}' | b')' | b']' => break,
                    b'"' | b'\'' | b'`' => {
                        if let Some((_, next)) = parse_js_string(input, cursor) {
                            cursor = next;
                            continue;
                        }
                    }
                    _ => {}
                }
                cursor += 1;
            }
            cursor
        }
    }
}

fn matching_delimiter(input: &str, start: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0_usize;
    let mut cursor = start;
    while cursor < input.len() {
        let byte = input.as_bytes()[cursor];
        if matches!(byte, b'"' | b'\'' | b'`') {
            let (_, next) = parse_js_string(input, cursor)?;
            cursor = next;
            continue;
        }
        if byte == open {
            depth += 1;
        } else if byte == close {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(cursor);
            }
        }
        cursor += 1;
    }
    None
}

fn skip_whitespace(input: &str, mut index: usize) -> usize {
    while input.as_bytes().get(index).is_some_and(|byte| byte.is_ascii_whitespace()) {
        index += 1;
    }
    index
}

fn is_identifier_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_' || character == '$'
}
