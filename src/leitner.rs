use chrono::{Datelike, NaiveDate};
use rusqlite::{params, types::Type, Connection, Result};
use std::path::PathBuf;

pub(crate) struct Leitner {
    conn: Connection,
    card_ids: Vec<i64>,
    pub selected_index: usize,
    pub word_index: Vec<String>,
    pub review_due: Vec<NaiveDate>,
    pub box_level: Vec<u8>,
}

const INTERVALS: [i64; 5] = [1, 2, 4, 6, 10];

impl Leitner {
    pub fn new(db_path: PathBuf) -> Result<Self> {
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "cache_size", -512_i64)?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS cards (
                id INTEGER PRIMARY KEY,
                word TEXT NOT NULL,
                definition TEXT NOT NULL,
                box INTEGER NOT NULL DEFAULT 1,
                next_review DATE NOT NULL DEFAULT CURRENT_DATE,
                attempts INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )?;

        let (card_ids, word_index, review_due, box_level) = {
            let mut stmt = conn.prepare(
                "SELECT id, word, next_review, box
                 FROM cards",
            )?;
            let mut rows = stmt.query([])?;
            let mut card_ids = Vec::new();
            let mut word_index = Vec::new();
            let mut review_due = Vec::new();
            let mut box_level = Vec::new();

            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                let word: String = row.get(1)?;
                let date_text: String = row.get(2)?;
                let box_n: u8 = row.get(3)?;
                let review_date = NaiveDate::parse_from_str(&date_text, "%Y-%m-%d").map_err(
                    |error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            2,
                            Type::Text,
                            Box::new(error),
                        )
                    },
                )?;

                card_ids.push(id);
                word_index.push(word);
                review_due.push(review_date);
                box_level.push(box_n.clamp(1, 5));
            }
            (card_ids, word_index, review_due, box_level)
        };

        Ok(Self {
            conn,
            card_ids,
            selected_index: 0,
            word_index,
            review_due,
            box_level,
        })
    }

    /// Select the next card due today, searching forward and then wrapping once.
    /// Returns false when there are no cards due today.
    pub fn next(&mut self) -> bool {
        let len = self.word_index.len();
        if len == 0 {
            self.selected_index = 0;
            return false;
        }

        self.selected_index = self.selected_index.min(len - 1);
        let today = chrono::Local::now().date_naive();
        let start = self.selected_index;

        for offset in 0..len {
            let index = (start + offset) % len;
            if self.review_due[index] <= today {
                self.selected_index = index;
                return true;
            }
        }

        false
    }

    pub fn update_index_by(&mut self, offset: i32) {
        let len = self.word_index.len();
        if len == 0 {
            self.selected_index = 0;
            return;
        }

        self.selected_index = (self.selected_index as i64 + i64::from(offset))
            .clamp(0, (len - 1) as i64) as usize;
    }

    pub fn add(&mut self, word: &str, definition: &str) -> Result<()> {
        let review_date = chrono::Local::now().date_naive() + chrono::Duration::days(1);
        self.conn.execute(
            "INSERT INTO cards (word, definition, box, next_review)
             VALUES (?1, ?2, 1, ?3)",
            params![word, definition, review_date.format("%Y-%m-%d").to_string()],
        )?;

        self.card_ids.push(self.conn.last_insert_rowid());
        self.word_index.push(word.to_string());
        self.review_due.push(review_date);
        self.box_level.push(1);
        Ok(())
    }

    pub fn get_definition(&self, index: usize) -> String {
        let Some(card_id) = self.card_ids.get(index) else {
            return "Not found!".to_string();
        };

        self.conn
            .query_row(
                "SELECT definition FROM cards WHERE id = ?1",
                params![card_id],
                |row| row.get::<_, String>(0),
            )
            .map(|definition| definition.replace('\r', "\n"))
            .unwrap_or_else(|_| "Not found!".to_string())
    }

    /// Review the selected card. Returns true only when a due card was updated.
    pub fn review(&mut self, success: bool) -> Result<bool> {
        let Some(&card_id) = self.card_ids.get(self.selected_index) else {
            return Ok(false);
        };

        let today = chrono::Local::now().date_naive();
        let (date_text, stored_box, attempts): (String, u8, i64) = self.conn.query_row(
            "SELECT next_review, box, attempts FROM cards WHERE id = ?1",
            params![card_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let current_date = NaiveDate::parse_from_str(&date_text, "%Y-%m-%d").map_err(
            |error| {
                rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(error))
            },
        )?;

        if current_date > today {
            return Ok(false);
        }

        let current_box = stored_box.clamp(1, 5);
        let (new_box, new_attempts, new_date, should_delete) = if success {
            let next_box = current_box + 1;
            if next_box > 5 {
                (current_box, 0, today, true)
            } else {
                let due = today + chrono::Duration::days(INTERVALS[(next_box - 1) as usize]);
                (next_box, 0, due, false)
            }
        } else {
            let updated_attempts = attempts.saturating_add(1);
            let next_box = if updated_attempts >= 2 && current_box > 1 {
                current_box - 1
            } else {
                current_box
            };
            let attempts_after_review = if next_box < current_box {
                0
            } else {
                updated_attempts.min(2)
            };
            // A missed card should come back tomorrow, not wait for its normal box interval.
            let due = today + chrono::Duration::days(1);
            (next_box, attempts_after_review, due, false)
        };

        if should_delete {
            let changed = self
                .conn
                .execute("DELETE FROM cards WHERE id = ?1", params![card_id])?;
            if changed == 0 {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }

            self.card_ids.remove(self.selected_index);
            self.word_index.remove(self.selected_index);
            self.review_due.remove(self.selected_index);
            self.box_level.remove(self.selected_index);
            self.selected_index = self.selected_index.min(self.word_index.len().saturating_sub(1));
            if self.word_index.is_empty() {
                self.selected_index = 0;
            }
        } else {
            let changed = self.conn.execute(
                "UPDATE cards
                 SET box = ?1, next_review = ?2, attempts = ?3
                 WHERE id = ?4",
                params![
                    new_box,
                    new_date.format("%Y-%m-%d").to_string(),
                    new_attempts,
                    card_id
                ],
            )?;
            if changed == 0 {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }

            self.review_due[self.selected_index] = new_date;
            self.box_level[self.selected_index] = new_box;
        }

        Ok(true)
    }
}

pub fn get_box_symbol(box_num: u8) -> String {
    match box_num {
        1 => "★☆☆☆☆".to_string(),
        2 => "★★☆☆☆".to_string(),
        3 => "★★★☆☆".to_string(),
        4 => "★★★★☆".to_string(),
        5 => "★★★★★".to_string(),
        _ => "☆☆☆☆☆".to_string(),
    }
}

pub fn get_relative_date(date: NaiveDate) -> String {
    let today = chrono::Local::now().date_naive();
    let tomorrow = today + chrono::Duration::days(1);

    if date <= today {
        "Today".to_string()
    } else if date == tomorrow {
        "Tomorrow".to_string()
    } else if date.iso_week() == today.iso_week() {
        format!("{}", date.weekday())
    } else if date.signed_duration_since(today).num_days() <= 7 {
        "Next week".to_string()
    } else if date.signed_duration_since(today).num_days() <= 10 {
        format!("In {} days", date.signed_duration_since(today).num_days())
    } else {
        date.format("%Y-%m-%d").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::Leitner;
    use chrono::Local;
    use rusqlite::params;
    use std::{env, fs, path::PathBuf, time::SystemTime};

    fn temporary_database(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        env::temp_dir().join(format!("dicrs-{label}-{}-{stamp}.sqlite", std::process::id()))
    }

    #[test]
    fn deleting_a_middle_card_keeps_the_remaining_ids_aligned() {
        let path = temporary_database("stable-ids");
        {
            let mut leitner = Leitner::new(path.clone()).unwrap();
            leitner.add("first", "first definition").unwrap();
            leitner.add("middle", "middle definition").unwrap();
            leitner.add("last", "last definition").unwrap();
            leitner.conn.execute(
                "UPDATE cards SET box = 5, next_review = ?1 WHERE word = 'middle'",
                params![Local::now().date_naive().format("%Y-%m-%d").to_string()],
            ).unwrap();

            leitner.selected_index = 1;
            assert!(leitner.review(true).unwrap());
            assert_eq!(leitner.word_index, vec!["first".to_string(), "last".to_string()]);
            assert_eq!(leitner.get_definition(1), "last definition");
        }
        let _ = fs::remove_file(path);
    }

    #[test]
    fn empty_list_navigation_and_deletion_are_safe() {
        let path = temporary_database("empty-list");
        {
            let mut leitner = Leitner::new(path.clone()).unwrap();
            leitner.add("only", "definition").unwrap();
            leitner.conn.execute(
                "UPDATE cards SET box = 5, next_review = ?1",
                params![Local::now().date_naive().format("%Y-%m-%d").to_string()],
            ).unwrap();

            assert!(leitner.review(true).unwrap());
            assert!(leitner.word_index.is_empty());
            assert_eq!(leitner.selected_index, 0);
            leitner.update_index_by(1);
            assert_eq!(leitner.selected_index, 0);
            assert!(!leitner.next());
            assert_eq!(leitner.get_definition(0), "Not found!");
        }
        let _ = fs::remove_file(path);
    }

    #[test]
    fn next_does_not_claim_future_cards_are_due() {
        let path = temporary_database("future-cards");
        {
            let mut leitner = Leitner::new(path.clone()).unwrap();
            leitner.add("tomorrow", "definition").unwrap();
            assert!(!leitner.next());
            assert!(!leitner.review(true).unwrap());
            assert_eq!(leitner.word_index.len(), 1);
        }
        let _ = fs::remove_file(path);
    }
}
