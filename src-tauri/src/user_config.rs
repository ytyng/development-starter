//! The config that can be shared between machines (`~/.config/development-starter/config.toml`).
//! People write it by hand, so rewriting it keeps comments and unknown keys.
//! The frontend (`src/lib/actions.ts`) holds the list of action names. The names are not validated here.

use crate::files;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::ErrorKind;
use std::ops::Range;
use std::path::{Path, PathBuf};
use toml_edit::{Array, Document, DocumentMut, InlineTable, Item, Table, TableLike, Value};

const PROJECTS: &str = "projects";
const DEFAULT_ACTION: &str = "default-action";
const MENU_ACTIONS: &str = "menu-actions";
/// The actions in the ⋯ menu when `menu-actions` is not written
const DEFAULT_MENU_ACTIONS: [&str; 4] = ["claude-desktop", "codex", "github", "github-prs"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UserConfig {
    /// Absolute path of the project -> name of its default action
    pub default_actions: HashMap<String, String>,
    /// Names of the actions in the ⋯ menu
    pub menu_actions: Vec<String>,
}

impl Default for UserConfig {
    fn default() -> Self {
        UserConfig {
            default_actions: HashMap::new(),
            menu_actions: DEFAULT_MENU_ACTIONS.map(String::from).to_vec(),
        }
    }
}

/// Where the config file is, and the home directory that `~` stands for
pub struct UserConfigFile {
    path: PathBuf,
    home: PathBuf,
}

impl UserConfigFile {
    pub fn new(home: PathBuf) -> Self {
        UserConfigFile {
            path: home.join(".config/development-starter/config.toml"),
            home,
        }
    }

    /// The defaults if there is no file. An error if it cannot be read or is not written as expected
    pub fn load(&self) -> Result<UserConfig, String> {
        self.parse(&self.read()?)
    }

    /// Changes the default action of a project. `None` removes the setting, back to the built-in default
    pub fn set_default_action(
        &self,
        project_path: &str,
        action: Option<&str>,
    ) -> Result<(), String> {
        let text = self.read()?;
        let mut expected = self.parse(&text)?;
        let changed = match action {
            Some(action) => {
                expected
                    .default_actions
                    .insert(project_path.to_string(), action.to_string());
                self.with_default_action(&text, project_path, action)?
            }
            None => {
                if expected.default_actions.remove(project_path).is_none() {
                    return Ok(());
                }
                self.without_default_action(&text, project_path)?
            }
        };
        self.write(&text, &changed, &expected)
    }

    /// Puts an action into the ⋯ menu, or takes it out
    pub fn set_action_in_menu(&self, action: &str, in_menu: bool) -> Result<(), String> {
        let text = self.read()?;
        let mut expected = self.parse(&text)?;
        if expected.menu_actions.iter().any(|name| name == action) == in_menu {
            return Ok(());
        }
        // The list has to be written before it can be changed
        let listed = self.with_menu_actions(&text)?;
        let changed = if in_menu {
            expected.menu_actions.push(action.to_string());
            self.with_menu_action(&listed, action)?
        } else {
            expected.menu_actions.retain(|name| name != action);
            self.without_menu_action(&listed, action)?
        };
        self.write(&text, &changed, &expected)
    }

    fn read(&self) -> Result<String, String> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(text),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
            Err(error) => Err(format!("Failed to read {}: {}", self.path.display(), error)),
        }
    }

    /// Writes only a text that reads back as the expected config and leaves every other key as it was.
    /// TOML has many ways to write the same thing; one that the rewriting does not handle must be an
    /// error and not a silent change
    fn write(&self, before: &str, text: &str, expected: &UserConfig) -> Result<(), String> {
        if self.parse(text).as_ref() != Ok(expected)
            || other_values(self.document(before)?.as_table())
                != other_values(self.document(text)?.as_table())
        {
            return Err(format!(
                "Could not change {}. Please edit it by hand.",
                self.path.display()
            ));
        }
        files::replace(&self.path, text)
            .map_err(|error| format!("Failed to save {}: {}", self.path.display(), error))
    }

    fn parse(&self, text: &str) -> Result<UserConfig, String> {
        let document = self.document(text)?;
        let mut config = UserConfig::default();
        if let Some(item) = document.get(MENU_ACTIONS) {
            config.menu_actions = item
                .as_array()
                .and_then(|names| {
                    names
                        .iter()
                        .map(|name| name.as_str().map(String::from))
                        .collect()
                })
                .ok_or_else(|| self.invalid("menu-actions must be a list of action names"))?;
        }
        let Some(projects) = document.get(PROJECTS) else {
            return Ok(config);
        };
        let projects = projects
            .as_table_like()
            .ok_or_else(|| self.invalid("projects must be a table"))?;
        for (key, project) in projects.iter() {
            let project = project
                .as_table_like()
                .ok_or_else(|| self.invalid(&format!("projects.\"{key}\" must be a table")))?;
            let Some(action) = project.get(DEFAULT_ACTION) else {
                continue;
            };
            let action = action.as_str().ok_or_else(|| {
                self.invalid(&format!("default-action of \"{key}\" must be a string"))
            })?;
            config
                .default_actions
                .insert(self.expand(key), action.to_string());
        }
        Ok(config)
    }

    /// The document with the position of each item in the text
    fn document(&self, text: &str) -> Result<Document<String>, String> {
        Document::parse(text.to_string()).map_err(|error| self.invalid(&error.to_string()))
    }

    fn with_default_action(
        &self,
        text: &str,
        project_path: &str,
        action: &str,
    ) -> Result<String, String> {
        let mut document: DocumentMut = self.document(text)?.into_mut();
        let mut keys = self.keys_of(&document, project_path);
        if keys.is_empty() {
            keys.push(self.abbreviate(project_path));
        }
        let projects = document.entry(PROJECTS).or_insert_with(|| {
            // No `[projects]` line of its own; the project tables are enough
            let mut table = Table::new();
            table.set_implicit(true);
            Item::Table(table)
        });
        // An inline table can hold only inline tables
        let empty = if projects.is_inline_table() {
            Item::Value(InlineTable::new().into())
        } else {
            Item::Table(Table::new())
        };
        for key in keys {
            if let Some(project) = projects.as_table_like_mut().and_then(|projects| {
                projects
                    .entry(&key)
                    .or_insert(empty.clone())
                    .as_table_like_mut()
            }) {
                set_string(project, DEFAULT_ACTION, action);
            }
        }
        Ok(document.to_string())
    }

    fn without_default_action(&self, text: &str, project_path: &str) -> Result<String, String> {
        let document = self.document(text)?;
        let mut cuts = Vec::new();
        for key in self.keys_of(&document, project_path) {
            let Some(project) = document
                .get(PROJECTS)
                .and_then(|projects| projects.get(&key))
            else {
                continue;
            };
            let Some((name, value)) = project
                .as_table_like()
                .and_then(|project| project.get_key_value(DEFAULT_ACTION))
            else {
                continue;
            };
            let (Some(name), Some(value)) = (name.span(), value.span()) else {
                continue;
            };
            match project.as_table() {
                // `projects = { "~/workspace/a".default-action = "..." }`: `name` is only the last part of
                // the key. Nothing is cut, so `write` returns an error
                None if project
                    .as_inline_table()
                    .is_some_and(InlineTable::is_dotted) => {}
                None => cut_list_item(text, name.start..value.end, &mut cuts),
                Some(table) if table.is_dotted() => {
                    // `"~/workspace/a".default-action = "..."` is on one line
                    let line = text[..name.start].rfind('\n').map_or(0, |end| end + 1);
                    let indent = text[line..].len() - text[line..].trim_start().len();
                    cuts.push(line + indent..value.end);
                }
                Some(table) => {
                    cuts.push(name.start..value.end);
                    if table.len() == 1 {
                        cuts.extend(table.span().map(|table| header(text, table.start)));
                    }
                }
            }
        }
        Ok(cut(text, cuts))
    }

    fn with_menu_actions(&self, text: &str) -> Result<String, String> {
        let mut document = self.document(text)?.into_mut();
        document
            .entry(MENU_ACTIONS)
            .or_insert_with(|| Item::Value(Array::from_iter(DEFAULT_MENU_ACTIONS).into()));
        Ok(document.to_string())
    }

    fn with_menu_action(&self, text: &str, action: &str) -> Result<String, String> {
        let mut document = self.document(text)?.into_mut();
        if let Some(names) = document.get_mut(MENU_ACTIONS).and_then(Item::as_array_mut) {
            let trailing = names.trailing().as_str().unwrap_or_default().to_string();
            if trailing.contains('#') {
                // A comment after the last comma belongs to the item before it, so it stays in front of
                // the new item
                let mut name = Value::from(action);
                name.decor_mut().set_prefix(trailing + "  ");
                names.push_formatted(name);
                names.set_trailing("\n");
            } else {
                names.push(action);
            }
        }
        Ok(document.to_string())
    }

    fn without_menu_action(&self, text: &str, action: &str) -> Result<String, String> {
        let document = self.document(text)?;
        let mut cuts = Vec::new();
        for name in document
            .get(MENU_ACTIONS)
            .and_then(Item::as_array)
            .into_iter()
            .flatten()
        {
            if let (Some(action_name), Some(span)) = (name.as_str(), name.span()) {
                if action_name == action {
                    cut_list_item(text, span, &mut cuts);
                }
            }
        }
        Ok(cut(text, cuts))
    }

    fn invalid(&self, reason: &str) -> String {
        format!("Invalid config in {}: {}", self.path.display(), reason)
    }

    /// The keys that stand for this project. In a hand-written file an absolute path or a trailing `/` can
    /// stand for the same project
    fn keys_of(&self, document: &Table, project_path: &str) -> Vec<String> {
        document
            .get(PROJECTS)
            .and_then(Item::as_table_like)
            .map(|projects| {
                projects
                    .iter()
                    .map(|(key, _)| key.to_string())
                    .filter(|key| self.expand(key) == project_path)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `~/workspace/a` -> absolute path, with the separators of this OS (it is compared as a string with the
    /// paths in the project list)
    fn expand(&self, key: &str) -> String {
        let path = match key.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                let mut path = self.home.clone();
                path.extend(rest.split('/').filter(|part| !matches!(*part, "" | ".")));
                path
            }
            // Drops `.` and a trailing `/`
            _ => Path::new(key).components().collect(),
        };
        path.to_string_lossy().into_owned()
    }

    /// Absolute path -> `~/workspace/a`, separated with `/` so that the key is the same on every OS
    fn abbreviate(&self, path: &str) -> String {
        let Ok(rest) = Path::new(path).strip_prefix(&self.home) else {
            return path.to_string();
        };
        std::iter::once("~".into())
            .chain(rest.iter().map(|part| part.to_string_lossy()))
            .collect::<Vec<_>>()
            .join("/")
    }
}

/// Every value that this app does not change, with its path
fn other_values(document: &Table) -> BTreeMap<Vec<String>, String> {
    fn collect(table: &dyn TableLike, path: &[String], values: &mut BTreeMap<Vec<String>, String>) {
        for (key, item) in table.iter() {
            let path = [path, &[key.to_string()]].concat();
            let is_ours = match path.as_slice() {
                [key] => key == MENU_ACTIONS,
                [projects, _, key] => projects == PROJECTS && key == DEFAULT_ACTION,
                _ => false,
            };
            if is_ours {
                continue;
            }
            if let Some(table) = item.as_table_like() {
                collect(table, &path, values);
            } else if let Some(tables) = item.as_array_of_tables() {
                for (index, table) in tables.iter().enumerate() {
                    collect(table, &[&path[..], &[index.to_string()]].concat(), values);
                }
            } else if let Some(value) = item.as_value() {
                // Without the comments around it. Rewriting can turn CRLF into LF
                let mut value = value.clone();
                value.decor_mut().clear();
                values.insert(path, value.to_string().replace('\r', ""));
            }
        }
    }
    let mut values = BTreeMap::new();
    collect(document, &[], &mut values);
    values
}

/// The `[...]` that starts at `start`. Its keys can be quoted and contain `]`
fn header(text: &str, start: usize) -> Range<usize> {
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in text[start..].char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some('"') if character == '\\' => escaped = true,
            Some(open) if character == open => quote = None,
            Some(_) => {}
            None if matches!(character, '"' | '\'') => quote = Some(character),
            None if character == ']' => return start..start + index + 1,
            None => {}
        }
    }
    start..start
}

/// Cuts an item of an array or an inline table together with one comma
fn cut_list_item(text: &str, item: Range<usize>, cuts: &mut Vec<Range<usize>>) {
    let mut next = item.end;
    // The comma can come after a comment
    loop {
        let rest = &text[next..];
        next += rest.len() - rest.trim_start().len();
        if !text[next..].starts_with('#') {
            break;
        }
        next += text[next..].find('\n').unwrap_or(text.len() - next);
    }
    if text[next..].starts_with(',') {
        let rest = &text[next + 1..];
        let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let ends_line = rest[spaces..].starts_with(['#', '\r', '\n']);
        cuts.push(item);
        cuts.push(next..next + 1 + if ends_line { 0 } else { spaces });
        return;
    }
    let before = text[..item.start].trim_end_matches([' ', '\t']);
    let start = if before.ends_with(',') {
        before.len() - 1
    } else {
        item.start
    };
    cuts.push(start..item.end);
}

/// Cuts the ranges out of the text and leaves everything else, comments included, as written. Lines that
/// the cuts leave blank go too
fn cut(text: &str, mut cuts: Vec<Range<usize>>) -> String {
    cuts.sort_by_key(|range| range.start);
    let mut result = String::new();
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let line_range = line_start..line_start + line.len();
        line_start = line_range.end;
        let mut rest = String::new();
        let mut position = line_range.start;
        for range in &cuts {
            let start = range.start.clamp(position, line_range.end);
            rest.push_str(&text[position..start]);
            position = range.end.clamp(start, line_range.end);
        }
        rest.push_str(&text[position..line_range.end]);
        let is_cut = rest.len() < line.len();
        if is_cut && rest.trim().is_empty() {
            continue;
        }
        result.push_str(&rest);
    }
    result
}

/// Changes only the value. A plain assignment would drop a comment written after the value
fn set_string(table: &mut dyn TableLike, key: &str, text: &str) {
    if let Some(value) = table.get_mut(key).and_then(Item::as_value_mut) {
        let decor = value.decor().clone();
        *value = text.into();
        *value.decor_mut() = decor;
    } else {
        table.insert(key, toml_edit::value(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each test uses its own home directory and removes it at the end
    struct TempHome(PathBuf);

    impl TempHome {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "development-starter-user-config-{}-{}",
                std::process::id(),
                name
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempHome(dir)
        }

        fn with_config(name: &str, text: &str) -> Self {
            let home = Self::new(name);
            let path = home.file().path;
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
            home
        }

        fn file(&self) -> UserConfigFile {
            UserConfigFile::new(self.0.clone())
        }

        fn text(&self) -> String {
            fs::read_to_string(self.file().path).unwrap()
        }

        /// The path as it appears in the project list
        fn project(&self, name: &str) -> String {
            let path = self.0.join("workspace").join(name);
            path.to_string_lossy().into_owned()
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        // Arrange
        let home = TempHome::new("missing");

        // Act
        let config = home.file().load().unwrap();

        // Assert
        assert!(config.default_actions.is_empty());
        assert_eq!(
            config.menu_actions,
            ["claude-desktop", "codex", "github", "github-prs"]
        );
    }

    #[test]
    fn a_default_action_is_written_with_a_tilde_and_read_back_by_the_absolute_path() {
        // Arrange
        let home = TempHome::new("tilde");

        // Act
        home.file()
            .set_default_action(&home.project("my.app"), Some("vscode"))
            .unwrap();

        // Assert
        assert_eq!(
            home.text(),
            "[projects.\"~/workspace/my.app\"]\ndefault-action = \"vscode\"\n"
        );
        let actions = home.file().load().unwrap().default_actions;
        assert_eq!(actions.get(&home.project("my.app")).unwrap(), "vscode");
    }

    #[test]
    fn a_folder_that_only_starts_with_the_name_of_the_home_is_not_abbreviated() {
        // Arrange
        let file = UserConfigFile::new(PathBuf::from("/Users/me"));

        // Act
        let key = file.abbreviate("/Users/me2/workspace/a");

        // Assert
        assert_eq!(key, "/Users/me2/workspace/a");
    }

    #[test]
    fn changing_an_action_keeps_comments_and_unknown_keys() {
        // Arrange
        let home = TempHome::with_config(
            "comments",
            r#"# my settings
future = 1

# this one is big
[projects."~/workspace/a"]
default-action = "orca" # for now
note = "keep"

[projects."~/workspace/b"]
default-action = "codex"
"#,
        );

        // Act
        home.file()
            .set_default_action(&home.project("a"), Some("vscode"))
            .unwrap();

        // Assert
        assert_eq!(
            home.text(),
            r#"# my settings
future = 1

# this one is big
[projects."~/workspace/a"]
default-action = "vscode" # for now
note = "keep"

[projects."~/workspace/b"]
default-action = "codex"
"#
        );
    }

    #[test]
    fn a_hand_written_key_for_the_same_project_is_changed_instead_of_adding_another() {
        // Arrange
        let home = TempHome::with_config(
            "same-project",
            "[projects]\n\"~/workspace/a/\" = { default-action = \"orca\" }\n",
        );

        // Act
        home.file()
            .set_default_action(&home.project("a"), Some("vscode"))
            .unwrap();

        // Assert
        assert_eq!(
            home.text(),
            "[projects]\n\"~/workspace/a/\" = { default-action = \"vscode\" }\n"
        );
    }

    #[test]
    fn resetting_removes_only_the_setting_and_never_a_comment() {
        for (name, before, after) in [
            (
                "whole-project",
                "[projects.\"~/workspace/a\"]\ndefault-action = \"vscode\"\n",
                "",
            ),
            (
                "bracket-in-another-key",
                "[projects.\"~/workspace/b]\"]\nnote = 1\n[projects . '~/workspace/a'] # ]\ndefault-action = \"vscode\"\n",
                "[projects.\"~/workspace/b]\"]\nnote = 1\n # ]\n",
            ),
            (
                "other-keys",
                "[projects.\"~/workspace/a\"]\ndefault-action = \"vscode\"\nnote = \"keep\"\n",
                "[projects.\"~/workspace/a\"]\nnote = \"keep\"\n",
            ),
            (
                "comments",
                r#"# my shared settings

[projects."~/workspace/b"]
note = 1
# default-action = "codex"

# about a
[projects."~/workspace/a"] # header
# above
default-action = "vscode" # for now

[projects."~/workspace/c"]
default-action = "orca"
"#,
                r#"# my shared settings

[projects."~/workspace/b"]
note = 1
# default-action = "codex"

# about a
 # header
# above
 # for now

[projects."~/workspace/c"]
default-action = "orca"
"#,
            ),
            (
                "crlf",
                "# top\r\n[projects.\"~/workspace/a\"]\r\ndefault-action = \"vscode\"\r\nnote = 1\r\n",
                "# top\r\n[projects.\"~/workspace/a\"]\r\nnote = 1\r\n",
            ),
            (
                "inline",
                "[projects]\n\"~/workspace/a\" = { note = 1, default-action = \"vscode\" } # c\n",
                "[projects]\n\"~/workspace/a\" = { note = 1 } # c\n",
            ),
            (
                "dotted",
                "[projects]\n\"~/workspace/a\".default-action = \"vscode\" # c\n\"~/workspace/a\".note = 1\n",
                "[projects]\n # c\n\"~/workspace/a\".note = 1\n",
            ),
            (
                "written-twice",
                "[projects.\"~/workspace/a\"]\ndefault-action = \"vscode\"\n[projects.\"~/workspace/a/\"]\ndefault-action = \"codex\"\n",
                "",
            ),
            (
                "not-set",
                "[projects.\"~/workspace/b\"]\ndefault-action = \"vscode\"\n",
                "[projects.\"~/workspace/b\"]\ndefault-action = \"vscode\"\n",
            ),
        ] {
            // Arrange
            let home = TempHome::with_config(&format!("reset-{name}"), before);

            // Act
            home.file()
                .set_default_action(&home.project("a"), None)
                .unwrap();

            // Assert
            assert_eq!(home.text(), after, "{name}");
        }
    }

    #[test]
    fn a_way_of_writing_that_cannot_be_reset_is_an_error_and_not_a_change_of_other_keys() {
        for (name, text) in [
            (
                "other-key-after",
                "projects = { \"~/workspace/a\".default-action = \"vscode\", \"~/workspace/a\".note = \"keep\" }\n",
            ),
            (
                "alone",
                "projects = { \"~/workspace/a\".default-action = \"vscode\" }\n",
            ),
        ] {
            // Arrange
            let home = TempHome::with_config(&format!("cannot-reset-{name}"), text);

            // Act
            let result = home.file().set_default_action(&home.project("a"), None);

            // Assert
            assert!(result.unwrap_err().contains("edit it by hand"), "{name}");
            assert_eq!(home.text(), text, "{name}");
        }
    }

    #[test]
    fn other_values_tells_apart_a_moved_key_and_ignores_the_keys_of_this_app() {
        // Arrange
        let values = |text: &str| other_values(&text.parse::<DocumentMut>().unwrap());
        let before =
            values("x = 1 # c\n[projects.a]\nnote = 1\ndefault-action = \"orca\"\n[[y]]\nz = 1\n");

        // Act
        let same = values("menu-actions = []\nx = 1\n[projects.a]\nnote = 1\n# c\n[[y]]\nz = 1\n");
        let moved = values("x = 1\n[projects.a.a]\nnote = 1\n[[y]]\nz = 1\n");

        // Assert
        assert_eq!(same, before);
        assert_ne!(moved, before);
    }

    #[test]
    fn a_project_is_added_however_projects_is_written() {
        for (name, before) in [
            ("inline-empty", "projects = {}\n"),
            (
                "inline",
                "projects = { \"~/workspace/b\" = { default-action = \"orca\" } }\n",
            ),
            ("header", "[projects] # c\n"),
            (
                "other-spelling",
                "[projects.\"~/workspace/./a/\"]\ndefault-action = \"orca\"\n",
            ),
            ("no-action-yet", "[projects.\"~/workspace/a\"]\nnote = 1\n"),
            ("dotted", "[projects]\n\"~/workspace/a\".note = 1\n"),
            ("other-table-last", "[projects.b]\n[future]\nx = 1\n"),
        ] {
            // Arrange
            let home = TempHome::with_config(&format!("add-{name}"), before);

            // Act
            home.file()
                .set_default_action(&home.project("a"), Some("vscode"))
                .unwrap();

            // Assert
            let actions = home.file().load().unwrap().default_actions;
            assert_eq!(
                actions.get(&home.project("a")).map(String::as_str),
                Some("vscode"),
                "{name}: {}",
                home.text()
            );
        }
    }

    #[test]
    fn comments_in_the_menu_list_stay_with_their_actions() {
        // Arrange
        let home = TempHome::with_config(
            "menu-comments",
            r#"menu-actions = [
  "claude-desktop", # A
  # B
  "codex", # C
  "github", # D
]
"#,
        );

        // Act
        home.file().set_action_in_menu("codex", false).unwrap();
        home.file().set_action_in_menu("orca", true).unwrap();

        // Assert
        assert_eq!(
            home.text(),
            r#"menu-actions = [
  "claude-desktop", # A
  # B
   # C
  "github", # D
  "orca",
]
"#
        );
    }

    #[test]
    fn an_action_is_taken_out_of_a_list_on_one_line() {
        for (action, after) in [
            ("a", "menu-actions = [\"b\", \"c\"] # few\n"),
            ("b", "menu-actions = [\"a\", \"c\"] # few\n"),
            ("c", "menu-actions = [\"a\", \"b\"] # few\n"),
        ] {
            // Arrange
            let home = TempHome::with_config(
                &format!("menu-line-{action}"),
                "menu-actions = [\"a\", \"b\", \"c\"] # few\n",
            );

            // Act
            home.file().set_action_in_menu(action, false).unwrap();

            // Assert
            assert_eq!(home.text(), after);
        }
    }

    #[test]
    fn moving_one_action_starts_from_the_default_menu() {
        // Arrange
        let home = TempHome::new("menu");
        home.file()
            .set_default_action(&home.project("a"), Some("vscode"))
            .unwrap();

        // Act
        home.file().set_action_in_menu("github", false).unwrap();
        home.file().set_action_in_menu("dagscape", true).unwrap();
        home.file().set_action_in_menu("dagscape", true).unwrap();

        // Assert
        let config = home.file().load().unwrap();
        assert_eq!(
            config.menu_actions,
            ["claude-desktop", "codex", "github-prs", "dagscape"]
        );
        assert_eq!(
            config.default_actions.get(&home.project("a")).unwrap(),
            "vscode"
        );
    }

    #[test]
    fn an_empty_menu_stays_empty_rather_than_becoming_the_default() {
        // Arrange
        let home = TempHome::with_config("empty-menu", "menu-actions = []\n");

        // Act
        let config = home.file().load().unwrap();

        // Assert
        assert!(config.menu_actions.is_empty());
    }

    #[test]
    fn an_invalid_file_is_an_error_and_is_never_overwritten() {
        for (name, text) in [
            ("broken", "[projects\n"),
            ("list", "projects = [\"~/workspace/a\"]\n"),
            ("action-type", "[projects.x]\ndefault-action = 1\n"),
            ("menu-type", "menu-actions = \"github\"\n"),
        ] {
            // Arrange
            let home = TempHome::with_config(name, text);

            // Act
            let loaded = home.file().load();
            let default_action = home
                .file()
                .set_default_action(&home.project("a"), Some("vscode"));
            let menu = home.file().set_action_in_menu("orca", true);

            // Assert
            assert!(loaded.is_err(), "{name}");
            assert!(default_action.is_err(), "{name}");
            assert!(menu.is_err(), "{name}");
            assert_eq!(home.text(), text, "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_symlink_changes_the_linked_file_even_if_it_does_not_exist_yet() {
        for exists in [true, false] {
            // Arrange
            let home = TempHome::with_config(&format!("symlink-{exists}"), "");
            let path = home.file().path;
            let linked = path.with_file_name("dotfiles.toml");
            fs::remove_file(&path).unwrap();
            if exists {
                fs::write(&linked, "").unwrap();
            }
            std::os::unix::fs::symlink("dotfiles.toml", &path).unwrap();

            // Act
            home.file().set_action_in_menu("orca", true).unwrap();

            // Assert
            assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
            assert!(fs::read_to_string(&linked).unwrap().contains("orca"));
        }
    }
}
