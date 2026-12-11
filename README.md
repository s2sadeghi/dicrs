# Dicrs

**Dicrs** is a simple and efficient dictionary application written in Rust.
---
![Alt text](screenshot.png?raw=true "dicrs")
---

### Leitner System:
- Enable the Leitner review system to learn and review words effectively.
- Cards that are due today are selected first. If no cards are due, the current selection is left unchanged.
- Correct answers advance a card through five boxes; cards are removed after successfully completing the fifth box.
- Incorrect answers schedule the card for the next day. Two consecutive incorrect answers move a card down one box (unless it is already in box 1).
- Key bindings:
  - `Y`: Mark word as "correct".
  - `N`: Mark word as "incorrect".
  - `Enter` or `Space`: Show the definition of the selected word.
  - `Alt + L`: Switch to Default Mode.
  - `Alt + M`: Switch to Compact Mode.
  - `Up/Down Arrows`: Navigate the word index.

### Compact Mode:
- Minimal user interface to focus on essential functionality.
- Toggle compact mode with `Alt + M`.

---

## Installation

1. Clone the repository:
   ```bash
   git clone https://github.com/s2sadeghi/dicrs.git
   cd dicrs
   ```

2. Build the project using Cargo:
   ```bash
   cargo build --release
    ```

3. Add valid SQLite dictionary files (`.db`) containing a `dictionary` table with `word` and `definition` columns to:
    `.local/share/dicrs/dictionaries`

4. Run the binary:
   ```bash
   ./target/release/dicrs
   ```

---

## Usage

### Navigation:
- **Search Terms:** Type a prefix and press `Enter` to find the first matching entry in the database's natural SQLite retrieval order. `%`, `_`, and `!` are treated as literal characters in the search term.
- **Navigate Entries:** `Up/Down Arrows` move one entry; `Shift + Up/Down Arrows` jump 10 entries.
- Dicrs does not alphabetically sort dictionaries or words. It keeps only SQLite row IDs in memory and loads the visible words on demand to reduce RAM usage.

### Switching Modes:
- `Alt + L`: Switch to Leitner Mode.
- `Alt + M`: Toggle Compact Mode.

### Managing Leitner Entries:
- `~` (`): Add the current word and its definition to Leitner.

---

## Configuration

Optional Cargo features:
- **Leitner Mode:** Enabled by default. Disable with `--no-default-features` (also removes the `chrono` dependency).
- **Clipboard support (`Ctrl + Y`):** Enabled by default. Disable with `--no-default-features` or build with only the features you need.

```bash
# Default build: Leitner and clipboard enabled
cargo build --release

# Lean build: Leitner enabled, clipboard disabled
cargo build --release --no-default-features --features leitner

# Minimal build: neither Leitner nor clipboard
cargo build --release --no-default-features

# Optional: optimize specifically for the CPU building the binary.
# The resulting binary may not run on older/different CPUs.
RUSTFLAGS="-C target-cpu=native" cargo build --release
```

---

## Key Bindings

| Key Combination      | Action                                     |
|----------------------|-------------------------------------------|
| `Ctrl + C`           | Exit application                          |
| `Ctrl + Y`           | Copy current definition to clipboard |
| `Alt + L`            | Switch to Leitner Mode                    |
| `Alt + M`            | Toggle Compact Mode                       |
| `Up/Down Arrows`     | Navigate entries                          |
| `Shift + Up/Down`    | Jump 10 entries                           |
| `Page Up/Page Down`  | Scroll definition                         |
| `Left/Right Arrows`  | Switch between databases                  |
| `Backspace`          | Delete last character in the search input |
| `Alt + Backspace`    | Delete last word in the search input      |
| Any Character        | Add character to the search input         |

---

## License

This project is licensed under the terms of the [GPL-3.0 License](LICENSE).

