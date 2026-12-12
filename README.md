# Dicrs

**Dicrs** is a lightweight terminal dictionary application written in Rust. It reads SQLite dictionary databases from `~/.local/share/dicrs/dictionaries/` and does not modify them.
---
![Alt text](screenshot.png?raw=true "dicrs")
---

## Modes

Dicrs has three display modes. Press `Alt + M` to cycle through them:

1. **All** (default): searches all selected dictionaries and displays every matching definition together. It does not show dictionary names or a word index. Dictionaries without a match are omitted.
2. **Indexed**: shows the dictionary selector, word index, and definition pane.
3. **Compact**: hides the word index while keeping the dictionary selector and definition pane.

The cycle is `All → Indexed → Compact → All`. `Alt + L` opens Leitner mode when Leitner support is enabled.

## Installation

1. Clone the repository:
   ```bash
   git clone https://github.com/s2sadeghi/dicrs.git
   cd dicrs
   ```
2. Build:
   ```bash
   cargo build --release
   ```
3. Put valid `.db` SQLite dictionaries in:
   ```text
   ~/.local/share/dicrs/dictionaries/
   ```
   Each database must contain a `dictionary` table with `word` and `definition` columns.
4. Run:
   ```bash
   ./target/release/dicrs
   ```

## Command-line options

| Option | Description |
|---|---|
| `-w`, `--word WORD` | Search for a word on startup. |
| `-m`, `--mode MODE` | Start in `all` (default), `indexed`, `compact`, or `leitner` mode. |
| `-o`, `--output` | Print matching definitions and exit without starting the TUI. Requires `--word`. |
| `-d`, `--dictionary NAME` | Restrict the search to one or more dictionaries. Use a database filename or filename without `.db`; repeat `-d` or use comma-separated names. |
| `-h`, `--help` | Show help. |

Examples:

```bash
# Start in the default all-dictionaries mode
dicrs

# Open the TUI with a word already searched
dicrs --word apple

# Search only selected dictionaries in all mode
dicrs --word apple --dictionary oxford,cambridge

# Repeat the dictionary option
dicrs -w apple -d oxford.db -d cambridge

# Print definitions from all dictionaries and exit
dicrs --word apple --output

# Print definitions from selected dictionaries and exit
dicrs -w apple -d oxford,cambridge -o

# Start with the indexed or compact interface
dicrs --mode indexed
dicrs --mode compact

# Enable search-as-you-type (including Backspace)
dicrs --live-search
```

`--dictionary` is intended for all-dictionaries searches (the default mode) and output-only searches. In output mode, results are printed without dictionary labels or TUI formatting. If no dictionary contains a match, nothing is printed.

## Navigation and key bindings

| Key | Action |
|---|---|
| `Ctrl + C` | Exit |
| `Ctrl + Y` | Copy the current definition |
| `Alt + M` | Cycle All → Indexed → Compact → All |
| `Alt + L` | Enter/leave Leitner mode |
| `Up` / `Down` | Move through the word index in Indexed mode |
| `Shift + Up` / `Shift + Down` | Jump 10 entries |
| `Left` / `Right` | Switch dictionaries in Indexed and Compact modes |
| `Enter` | Search the current input in every mode |
| `Backspace` | Delete the last character; supports Backspace, Ctrl+H, and raw BS/DEL terminal encodings. Does not search unless `--live-search` is enabled. |
| `Alt + Backspace` | Delete the last word |
| `Page Up` / `Page Down` | Scroll the definition pane |
| `` ` `` | Add the selected word to Leitner |

## Search behavior

- By default, typing and Backspace only edit the input. Press `Enter` to search.
- In Indexed and Compact modes, changing dictionaries with Left/Right searches the current input automatically.
- Use `-s` or `--live-search` to search after every input change, including typing and Backspace.
- Searches use a prefix match.
- `%`, `_`, and `!` are treated as literal characters.
- Dictionary and word order are not alphabetically sorted. Dicrs preserves SQLite's natural retrieval order.
- Dictionary files are opened read-only.
- The app stores row IDs rather than copying every word into memory, and loads visible words on demand.

## Leitner

Leitner support is enabled by default. Use `Y` to mark a card correct and `N` to mark it incorrect. Press `Enter` or `Space` to show the definition. Cards that are due today are selected first.

## Build features

Clipboard and Leitner support are enabled by default:

```bash
cargo build --release
```

Build without clipboard but keep Leitner:

```bash
cargo build --release --no-default-features --features leitner
```

Build without either optional feature:

```bash
cargo build --release --no-default-features
```

## License

GPL-3.0. See [LICENSE](LICENSE).
