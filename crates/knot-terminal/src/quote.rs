use std::path::Path;

/// The paths as shell words to type at a prompt, each followed by a space.
/// A path with control characters is left out, since a newline would run a
/// command, and so is one that is not Unicode.
pub fn quote_paths<P: AsRef<Path>>(paths: &[P]) -> String {
    paths
        .iter()
        .filter_map(|path| path.as_ref().to_str())
        .filter(|path| !path.chars().any(char::is_control))
        .map(|path| quote(path) + " ")
        .collect()
}

fn quote(path: &str) -> String {
    let plain =
        |c: char| c.is_alphanumeric() || "/._-+,:@%=".contains(c) || (cfg!(windows) && c == '\\');
    if path.chars().all(plain) {
        path.to_owned()
    } else if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn quotes_only_what_a_shell_would_interpret() {
        assert_eq!(
            quote_paths(&["/a/plain-é.txt", "/a b", "/it's", "/$HOME"]),
            r"/a/plain-é.txt '/a b' '/it'\''s' '/$HOME' "
        );
    }

    #[test]
    fn leaves_out_paths_with_control_characters() {
        assert_eq!(quote_paths(&["/a\nrm", "/b\x1b", "/c"]), "/c ");
        assert_eq!(quote_paths(&["/a\r"]), "");
    }
}
