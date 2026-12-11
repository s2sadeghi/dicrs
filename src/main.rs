use std::path::{Path, PathBuf};
use std::{error::Error, fs, io, io::stdout};

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    terminal::{
        disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen, SetTitle,
    },
    ExecutableCommand,
};
use ratatui::{prelude::*, widgets::*};
use rusqlite::{params, Connection, Error as SqliteError, OpenFlags};
use unicode_width::UnicodeWidthStr;

#[cfg(feature = "clipboard")]
use clipboard::{ClipboardContext, ClipboardProvider};

static DICEXTENSION: &str = "db";
static APP_DIR: &str = ".local/share/dicrs";

#[cfg(feature = "leitner")]
mod leitner;
#[cfg(feature = "leitner")]
use leitner::Leitner;

#[derive(PartialEq)]
enum Mode {
    Default,
    Minimal,
    #[cfg(feature = "leitner")]
    Leitner,
}

struct App {
    input: String,
    definition: String,
    selected_index: usize,
    dictionary_index: usize,
    conn: Connection,
    word_ids: Vec<i64>,
    databases: Vec<PathBuf>,
    #[cfg(feature = "leitner")]
    leitner: Leitner,
    mode: Mode,
    scroll: u16,
    #[cfg(feature = "clipboard")]
    clipboard: Option<ClipboardContext>,
}

#[derive(Default)]
struct DicEntry {
    word: String,
    definition: String,
}

fn main() -> Result<(), Box<dyn Error>> {
    let home_dir = std::env::var_os("HOME").ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "HOME environment variable not set")
    })?;
    let dicpath = PathBuf::from(home_dir).join(APP_DIR).join("dictionaries");
    fs::create_dir_all(&dicpath)?;
    init_error_hooks();

    // Load and validate the dictionaries before enabling raw terminal mode.
    let mut app = App::default(dicpath, Mode::Default)?;

    let terminal = init_terminal()?;
    let size = match terminal.size() {
        Ok(size) => size,
        Err(error) => {
            let _ = restore_terminal();
            return Err(Box::new(error));
        }
    };
    app.mode = if size.height > 16 && size.width > 54 {
        Mode::Default
    } else {
        Mode::Minimal
    };

    if let Err(error) = stdout().execute(SetTitle("dic.rs")) {
        let _ = restore_terminal();
        return Err(Box::new(error));
    }

    #[cfg(feature = "clipboard")]
    if let Ok(clipboard) = <ClipboardContext as ClipboardProvider>::new() {
        app.clipboard = Some(clipboard);
    }

    let run_result = app.run(terminal);
    let restore_result = restore_terminal();
    restore_result?;
    run_result?;
    Ok(())
}

fn init_error_hooks() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = restore_terminal();
        default_hook(info);
    }));
}

fn init_terminal() -> Result<Terminal<impl Backend>, Box<dyn Error>> {
    enable_raw_mode()?;
    if let Err(error) = stdout().execute(EnterAlternateScreen) {
        let _ = disable_raw_mode();
        return Err(Box::new(error));
    }

    let backend = CrosstermBackend::new(stdout());
    match Terminal::new(backend) {
        Ok(terminal) => Ok(terminal),
        Err(error) => {
            let _ = restore_terminal();
            Err(Box::new(error))
        }
    }
}

fn restore_terminal() -> io::Result<()> {
    disable_raw_mode()?;
    stdout().execute(LeaveAlternateScreen)?;
    Ok(())
}

impl App {
    fn default(dicpath: PathBuf, mode: Mode) -> Result<Self, Box<dyn Error>> {
        let mut databases = Vec::new();
        for entry in fs::read_dir(&dicpath)? {
            let path = entry?.path();
            let has_db_extension = path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| extension.eq_ignore_ascii_case(DICEXTENSION))
                .unwrap_or(false);

            if path.is_file() && has_db_extension && is_dictionary_database(&path) {
                databases.push(path);
            }
        }

        let Some(first_database) = databases.first() else {
            return Err(format!(
                "No valid .db dictionary files found in '{}/dictionaries/'.",
                APP_DIR
            )
            .into());
        };
        let conn = open_dictionary(first_database)?;
        let word_ids = load_dictionary_index(&conn)?;

        #[cfg(feature = "leitner")]
        let leitner = {
            let data_dir = dicpath.parent().unwrap_or_else(|| Path::new("."));
            Leitner::new(data_dir.join("leitner.sqlite"))?
        };

        let mut app = Self {
            input: String::new(),
            definition: String::new(),
            selected_index: 0,
            dictionary_index: 0,
            conn,
            word_ids,
            databases,
            #[cfg(feature = "leitner")]
            leitner,
            mode,
            scroll: 0,
            #[cfg(feature = "clipboard")]
            clipboard: None,
        };
        app.update_by_index(0);
        Ok(app)
    }

    fn create(&mut self, db_path: PathBuf) -> rusqlite::Result<()> {
        let conn = open_dictionary(&db_path)?;
        let word_ids = load_dictionary_index(&conn)?;

        self.conn = conn;
        self.word_ids = word_ids;
        self.selected_index = 0;
        self.scroll = 0;
        self.update_by_index(0);
        Ok(())
    }

    fn update_by_index(&mut self, offset: isize) {
        let len = self.word_ids.len();
        if len == 0 {
            self.selected_index = 0;
            self.definition.clear();
            self.scroll = 0;
            return;
        }

        self.selected_index = (self.selected_index as i128 + offset as i128)
            .clamp(0, (len - 1) as i128) as usize;
        self.definition = self.query_definition_by_index(self.selected_index);
        self.scroll = 0;
    }

    fn change_database(&mut self, offset: isize) {
        let len = self.databases.len();
        if len == 0 {
            return;
        }

        let new_index = (self.dictionary_index as i128 + offset as i128)
            .rem_euclid(len as i128) as usize;
        let new_path = self.databases[new_index].clone();
        match self.create(new_path) {
            Ok(()) => {
                self.dictionary_index = new_index;
                self.query_db(self.input.clone());
            }
            Err(error) => {
                self.definition = format!("Could not open dictionary: {error}");
                self.scroll = 0;
            }
        }
    }

    fn query_db(&mut self, word: String) {
        let sql = "SELECT ROWID, definition
                   FROM dictionary
                   WHERE word LIKE ?1 ESCAPE '!'
                   LIMIT 1";
        let pattern = format!("{}%", escape_like_pattern(&word));

        match self.conn.query_row(sql, params![pattern], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        }) {
            Ok((row_id, definition)) => {
                if let Some(index) = self.word_ids.iter().position(|id| *id == row_id) {
                    self.selected_index = index;
                }
                self.definition = definition.replace('\r', "\n");
            }
            Err(SqliteError::QueryReturnedNoRows) => {
                self.definition = "Not found!".to_string();
            }
            Err(error) => {
                self.definition = format!("Database query failed: {error}");
            }
        }
        self.scroll = 0;
    }

    fn query_definition_by_index(&self, index: usize) -> String {
        let Some(row_id) = self.word_ids.get(index) else {
            return String::new();
        };

        self.conn
            .query_row(
                "SELECT definition FROM dictionary WHERE ROWID = ?1",
                params![row_id],
                |row| row.get::<_, String>(0),
            )
            .map(|definition| definition.replace('\r', "\n"))
            .unwrap_or_else(|_| "Not found!".to_string())
    }

    fn query_db_by_index(&self, index: usize) -> DicEntry {
        let Some(row_id) = self.word_ids.get(index) else {
            return DicEntry::default();
        };

        self.conn
            .query_row(
                "SELECT word, definition FROM dictionary WHERE ROWID = ?1",
                params![row_id],
                |row| {
                    Ok(DicEntry {
                        word: row.get(0)?,
                        definition: row.get::<_, String>(1)?.replace('\r', "\n"),
                    })
                },
            )
            .unwrap_or_else(|_| DicEntry {
                word: String::new(),
                definition: "Not found!".to_string(),
            })
    }

    fn run(&mut self, mut terminal: Terminal<impl Backend>) -> io::Result<()> {
        loop {
            self.draw(&mut terminal)?;
            if let Event::Key(key) = event::read()? {
                if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                    continue;
                }

                use KeyCode::*;
                #[cfg(feature = "leitner")]
                if self.mode == Mode::Leitner {
                    match key.code {
                        PageDown => self.scroll = self.scroll.saturating_add(5),
                        PageUp => self.scroll = self.scroll.saturating_sub(5),
                        _ => {}
                    }
                    match (key.code, key.modifiers) {
                        (Char('c'), KeyModifiers::CONTROL) => return Ok(()),
                        #[cfg(feature = "clipboard")]
                        (Char('y'), KeyModifiers::CONTROL) => {
                            if let Some(ref mut clipboard) = self.clipboard {
                                let _ = clipboard.set_contents(self.definition.to_owned());
                            }
                        }
                        (Char('y'), KeyModifiers::NONE) => self.review_leitner(true),
                        (Char('n'), KeyModifiers::NONE) => self.review_leitner(false),
                        (Char('l'), KeyModifiers::ALT) => {
                            self.mode = Mode::Default;
                            self.update_by_index(0);
                        }
                        (Char('m'), KeyModifiers::ALT) => {
                            self.mode = Mode::Minimal;
                            self.update_by_index(0);
                        }
                        (Up, KeyModifiers::NONE) => self.leitner.update_index_by(-1),
                        (Down, KeyModifiers::NONE) => self.leitner.update_index_by(1),
                        (Enter, KeyModifiers::NONE) | (Char(' '), KeyModifiers::NONE) => {
                            self.definition = self.leitner.get_definition(self.leitner.selected_index);
                            self.scroll = 0;
                        }
                        _ => {}
                    }
                    continue;
                }

                // These keys can carry terminal-specific modifier flags. Match their
                // key codes directly so PageUp/PageDown and Backspace remain reliable.
                match key.code {
                    PageDown => self.scroll = self.scroll.saturating_add(5),
                    PageUp => self.scroll = self.scroll.saturating_sub(5),
                    Backspace if key.modifiers == KeyModifiers::ALT => {
                        delete_last_word(&mut self.input)
                    }
                    Backspace => { self.input.pop(); }
                    _ => {}
                }

                match (key.code, key.modifiers) {
                    (Char('c'), KeyModifiers::CONTROL) => return Ok(()),
                    #[cfg(feature = "clipboard")]
                    (Char('y'), KeyModifiers::CONTROL) => {
                        if let Some(ref mut clipboard) = self.clipboard {
                            let _ = clipboard.set_contents(self.definition.to_owned());
                        }
                    }
                    (Char('m'), KeyModifiers::ALT) => {
                        self.mode = if self.mode != Mode::Minimal {
                            Mode::Minimal
                        } else {
                            Mode::Default
                        };
                    }
                    #[cfg(feature = "leitner")]
                    (Char('l'), KeyModifiers::ALT) => {
                        self.mode = Mode::Leitner;
                        self.leitner.next();
                        self.scroll = 0;
                    }
                    #[cfg(feature = "leitner")]
                    (Char('`'), KeyModifiers::NONE) => {
                        if !self.word_ids.is_empty() {
                            let entry = self.query_db_by_index(self.selected_index);
                            if !entry.word.is_empty() && entry.definition != "Not found!" {
                                if let Err(error) = self.leitner.add(&entry.word, &entry.definition) {
                                    self.definition = format!("Could not add Leitner card: {error}");
                                }
                            }
                        }
                    }
                    (Up, KeyModifiers::NONE) => self.update_by_index(-1),
                    (Down, KeyModifiers::NONE) => self.update_by_index(1),
                    (Up, KeyModifiers::SHIFT) => self.update_by_index(-10),
                    (Down, KeyModifiers::SHIFT) => self.update_by_index(10),
                    (Left, KeyModifiers::NONE) => self.change_database(-1),
                    (Right, KeyModifiers::NONE) => self.change_database(1),
                    (Enter, KeyModifiers::NONE) => self.query_db(self.input.clone()),
                    (Char(character), _) => self.input.push(character),
                    _ => {}
                }
            }
        }
    }

    #[cfg(feature = "leitner")]
    fn review_leitner(&mut self, success: bool) {
        match self.leitner.review(success) {
            Ok(true) => {
                self.leitner.next();
                self.definition.clear();
                self.scroll = 0;
            }
            Ok(false) => {}
            Err(error) => {
                self.definition = format!("Leitner review failed: {error}");
                self.scroll = 0;
            }
        }
    }

    fn draw(&mut self, terminal: &mut Terminal<impl Backend>) -> io::Result<()> {
        terminal.draw(|frame| ui(frame, self))?;
        Ok(())
    }
}

fn open_dictionary(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    // Keep SQLite's per-connection page cache modest. The OS still caches file pages.
    conn.pragma_update(None, "cache_size", -1024_i64)?;
    Ok(conn)
}

fn load_dictionary_index(conn: &Connection) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT ROWID FROM dictionary")?;
    let mut rows = stmt.query([])?;
    let mut word_ids = Vec::new();

    while let Some(row) = rows.next()? {
        word_ids.push(row.get::<_, i64>(0)?);
    }
    Ok(word_ids)
}

fn load_visible_words(
    conn: &Connection,
    word_ids: &[i64],
    start: usize,
    end: usize,
) -> Vec<String> {
    let Some(ids) = word_ids.get(start..end) else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare_cached("SELECT word FROM dictionary WHERE ROWID = ?1") else {
        return Vec::new();
    };

    ids.iter()
        .filter_map(|id| stmt.query_row(params![id], |row| row.get::<_, String>(0)).ok())
        .collect()
}

fn is_dictionary_database(path: &Path) -> bool {
    let Ok(conn) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return false;
    };
    let valid = conn
        .prepare("SELECT ROWID, word, definition FROM dictionary LIMIT 0")
        .is_ok();
    valid
}

fn database_label(path: &Path) -> String {
    path.file_stem()
        .or_else(|| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn render_database_bar(f: &mut Frame, area: Rect, databases: &[PathBuf], selected_index: usize) {
    let labels: Vec<String> = databases.iter().map(|path| database_label(path)).collect();
    let lengths: Vec<usize> = labels
        .iter()
        .map(|label| UnicodeWidthStr::width(label.as_str()) + 1)
        .collect();
    let total_length: usize = lengths.iter().sum();
    let selected_index = selected_index.min(lengths.len().saturating_sub(1));
    let selected_position: usize = lengths.iter().take(selected_index).sum();
    let selected_width = lengths.get(selected_index).copied().unwrap_or(0);
    let viewport_width = area.width as usize;
    let scroll_x = if viewport_width >= total_length {
        0
    } else {
        selected_position.saturating_sub(
            viewport_width.saturating_sub(selected_width) / 2,
        )
    };

    let spans: Vec<Span> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let label = format!("{label} ");
            if index == selected_index {
                Span::styled(label, Style::default().fg(Color::Yellow).bold())
            } else {
                Span::raw(label)
            }
        })
        .collect();
    let databases = Paragraph::new(Line::from(spans)).scroll((0, scroll_x.min(u16::MAX as usize) as u16));
    f.render_widget(databases, area);
}

fn visible_range(selected_index: usize, item_count: usize, height: usize) -> (usize, usize) {
    if item_count == 0 {
        return (0, 0);
    }
    let height = height.max(1).min(item_count);
    let before = selected_index
        .min(item_count - 1)
        .saturating_sub(height / 2)
        .min(item_count - height);
    (before, before + height)
}

fn ui(frame: &mut Frame, app: &mut App) {
    match app.mode {
        Mode::Default => render_default_mode(frame, app),
        Mode::Minimal => render_minimal_mode(frame, app),
        #[cfg(feature = "leitner")]
        Mode::Leitner => render_leitner_mode(frame, app),
    }
}

fn render_default_mode(frame: &mut Frame, app: &mut App) {
    let vertical = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(1),
    ]);
    let [input_area, rest_area, databases_area] = vertical.areas(frame.area());
    let horizontal = Layout::horizontal([Constraint::Length(18), Constraint::Min(0)]);
    let [words_area, definition_area] = horizontal.areas(rest_area);

    let input = Paragraph::new(app.input.as_str())
        .style(Style::default().fg(Color::LightCyan))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::Reset))
                .title("Input"),
        );
    frame.render_widget(input, input_area);
    render_database_bar(frame, databases_area, &app.databases, app.dictionary_index);

    let height = words_area.height.saturating_sub(2).max(1) as usize;
    let (before, after) = visible_range(app.selected_index, app.word_ids.len(), height);
    let words = load_visible_words(&app.conn, &app.word_ids, before, after);
    let list = List::new(words)
        .block(Block::default().borders(Borders::ALL).title("Index"))
        .highlight_style(Style::default().fg(Color::Black).bg(Color::White));
    let selected = if app.word_ids.is_empty() {
        None
    } else {
        Some(app.selected_index.saturating_sub(before))
    };
    let mut state = ListState::default().with_selected(selected);
    frame.render_stateful_widget(list, words_area, &mut state);

    app.scroll = app.scroll.min(calculate_max_scroll(
        app.definition.as_str(),
        definition_area.width,
        definition_area.height,
    ));
    let definition = Paragraph::new(app.definition.as_str())
        .block(Block::default().borders(Borders::ALL).title("Definition"))
        .scroll((app.scroll, 0))
        .wrap(Wrap { trim: true });
    frame.render_widget(definition, definition_area);
}

fn render_minimal_mode(frame: &mut Frame, app: &mut App) {
    let vertical = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(1),
    ]);
    let [input_area, definition_area, databases_area] = vertical.areas(frame.area());

    let input = Paragraph::new(app.input.as_str())
        .style(Style::default().fg(Color::LightCyan))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::Reset))
                .title("Input"),
        );
    frame.render_widget(input, input_area);
    render_database_bar(frame, databases_area, &app.databases, app.dictionary_index);

    app.scroll = app.scroll.min(calculate_max_scroll(
        app.definition.as_str(),
        definition_area.width,
        definition_area.height,
    ));
    let definition = Paragraph::new(app.definition.as_str())
        .block(Block::default().borders(Borders::ALL).title("Definition"))
        .scroll((app.scroll, 0))
        .wrap(Wrap { trim: true });
    frame.render_widget(definition, definition_area);
}

#[cfg(feature = "leitner")]
fn render_leitner_mode(frame: &mut Frame, app: &mut App) {
    let horizontal = Layout::horizontal([Constraint::Length(18), Constraint::Min(24)]);
    let [words_area, definition_area] = horizontal.areas(frame.area());

    if app.leitner.word_index.is_empty() {
        let empty_list = List::new(vec![Span::from("Empty")])
            .block(Block::default().borders(Borders::ALL).title("Index"));
        frame.render_widget(empty_list, words_area);

        let empty_definition = Paragraph::new("Use ~ (`) key to add a word to Leitner.")
            .block(Block::default().borders(Borders::ALL).title("Definition"))
            .wrap(Wrap { trim: true });
        frame.render_widget(empty_definition, definition_area);
        return;
    }

    let height = words_area.height.saturating_sub(2).max(1) as usize;
    let (before, after) = visible_range(
        app.leitner.selected_index,
        app.leitner.word_index.len(),
        height,
    );
    let words = app.leitner.word_index[before..after].to_vec();
    let list = List::new(words)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(leitner::get_box_symbol(
                    app.leitner.box_level[app.leitner.selected_index],
                ))
                .title_bottom(leitner::get_relative_date(
                    app.leitner.review_due[app.leitner.selected_index],
                )),
        )
        .highlight_style(Style::default().fg(Color::Black).bg(Color::White));
    let mut state = ListState::default()
        .with_selected(Some(app.leitner.selected_index.saturating_sub(before)));
    frame.render_stateful_widget(list, words_area, &mut state);

    app.scroll = app.scroll.min(calculate_max_scroll(
        app.definition.as_str(),
        definition_area.width,
        definition_area.height,
    ));
    let definition = Paragraph::new(app.definition.as_str())
        .block(Block::default().borders(Borders::ALL).title("Definition"))
        .scroll((app.scroll, 0))
        .wrap(Wrap { trim: true });
    frame.render_widget(definition, definition_area);
}

fn calculate_max_scroll(content: &str, area_width: u16, area_height: u16) -> u16 {
    let inner_width = area_width.saturating_sub(2).max(1) as usize;
    let wrapped_lines = content
        .lines()
        .map(|line| UnicodeWidthStr::width(line).max(1).div_ceil(inner_width))
        .sum::<usize>();
    let inner_height = area_height.saturating_sub(2) as usize;
    wrapped_lines
        .saturating_sub(inner_height)
        .min(u16::MAX as usize) as u16
}

fn escape_like_pattern(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for character in input.chars() {
        if matches!(character, '!' | '%' | '_') {
            escaped.push('!');
        }
        escaped.push(character);
    }
    escaped
}

fn delete_last_word(buffer: &mut String) {
    if let Some(pos) = buffer.rfind(|character: char| !character.is_whitespace()) {
        let last_space = buffer[..pos].rfind(|character: char| character.is_whitespace());
        match last_space {
            Some(index) => buffer.truncate(index + 1),
            None => buffer.clear(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        calculate_max_scroll, escape_like_pattern, load_dictionary_index, load_visible_words,
        visible_range,
    };
    use rusqlite::Connection;

    #[test]
    fn dictionary_index_preserves_non_contiguous_row_ids() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute("CREATE TABLE dictionary (word TEXT, definition TEXT)", [])
            .unwrap();
        conn.execute("INSERT INTO dictionary VALUES ('alpha', 'A')", [])
            .unwrap();
        conn.execute("INSERT INTO dictionary VALUES ('bravo', 'B')", [])
            .unwrap();
        conn.execute("INSERT INTO dictionary VALUES ('charlie', 'C')", [])
            .unwrap();
        conn.execute("DELETE FROM dictionary WHERE word = 'bravo'", [])
            .unwrap();

        let ids = load_dictionary_index(&conn).unwrap();
        assert_eq!(ids, vec![1, 3]);
        assert_eq!(
            load_visible_words(&conn, &ids, 0, 2),
            vec!["alpha".to_string(), "charlie".to_string()]
        );
    }

    #[test]
    fn unicode_scrolling_handles_narrow_areas() {
        assert_eq!(calculate_max_scroll("界界", 4, 3), 1);
        assert_eq!(calculate_max_scroll("x", 0, 0), 1);
    }

    #[test]
    fn visible_range_stays_inside_the_list() {
        assert_eq!(visible_range(0, 10, 4), (0, 4));
        assert_eq!(visible_range(9, 10, 4), (6, 10));
        assert_eq!(visible_range(4, 10, 4), (2, 6));
        assert_eq!(visible_range(0, 0, 4), (0, 0));
    }

    #[test]
    fn search_wildcards_are_escaped() {
        assert_eq!(escape_like_pattern("a%b_c!d"), "a!%b!_c!!d");
    }
}
