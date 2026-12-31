use crate::server_event::ServerEvent;
use calliope_convert::{ConversionRequest, LearnedWhole, LearnedWord, Learning, Segmentation};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) fn valid_text(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= 1000 && !text.chars().any(char::is_control)
}

pub(super) fn valid_reading(reading: &str) -> bool {
    valid_text(reading) && ConversionRequest::new(reading, Segmentation::Automatic, 1).is_ok()
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    PathBuf::from(temporary)
}

pub(super) struct LearningFile {
    path: Option<PathBuf>,
    pub(super) data: Learning,
    dirty: bool,
    last_write: u64,
    writable: bool,
    observed_file: bool,
}

impl LearningFile {
    pub(super) fn new(path: Option<PathBuf>, now: u64) -> Self {
        let mut file = Self {
            path,
            data: Learning::default(),
            dirty: false,
            last_write: now,
            writable: true,
            observed_file: false,
        };
        if let Some(path) = &file.path {
            match fs::read(path) {
                Ok(bytes) => {
                    file.observed_file = true;
                    file.read(&bytes);
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    file.writable = false;
                    ServerEvent::LearningLoadFailed(error.kind()).write();
                }
            }
        }
        file
    }

    pub(super) fn enabled(&self) -> bool {
        self.path.is_some()
    }

    fn read(&mut self, bytes: &[u8]) {
        for line in bytes.split(|&byte| byte == b'\n') {
            let Ok(line) = std::str::from_utf8(line) else {
                continue;
            };
            let fields: Vec<_> = line.trim_end_matches('\r').split('\t').collect();
            if fields.len() < 5 || !valid_reading(fields[1]) || !valid_text(fields[2]) {
                continue;
            }
            let (Ok(count), Ok(last_selected)) =
                (fields[3].parse::<u8>(), fields[4].parse::<u64>())
            else {
                continue;
            };
            match fields[0] {
                "whole"
                    if (1..=3).contains(&count) && fields.len() >= 7 && fields.len() % 2 == 1 =>
                {
                    let segments: Vec<_> = fields[5..]
                        .chunks_exact(2)
                        .map(|pair| (pair[0].to_owned(), pair[1].to_owned()))
                        .collect();
                    if !segments
                        .iter()
                        .all(|(reading, surface)| valid_reading(reading) && valid_text(surface))
                        || segments
                            .iter()
                            .map(|(reading, _)| reading.as_str())
                            .collect::<String>()
                            != fields[1]
                        || segments
                            .iter()
                            .map(|(_, surface)| surface.as_str())
                            .collect::<String>()
                            != fields[2]
                    {
                        continue;
                    }
                    self.data.whole.insert(
                        fields[1].to_owned(),
                        LearnedWhole {
                            surface: fields[2].to_owned(),
                            count,
                            last_selected,
                            segments,
                        },
                    );
                }
                "word" if fields.len() == 5 && count == 1 && fields[1] != fields[2] => {
                    self.data.words.insert(
                        fields[1].to_owned(),
                        LearnedWord {
                            surface: fields[2].to_owned(),
                            last_selected,
                        },
                    );
                }
                _ => {}
            }
        }
        let count = self.data.whole.len() + self.data.words.len();
        self.data.trim();
        self.dirty = count != self.data.whole.len() + self.data.words.len();
    }

    pub(super) fn changed(&mut self, now: u64, force: bool) {
        if self.enabled() {
            self.dirty = true;
            self.flush(now, force);
        }
    }

    pub(super) fn clear(&mut self, now: u64) -> io::Result<()> {
        if let Some(path) = &self.path {
            let temporary = temporary_path(path);
            for path in [&temporary, path] {
                match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
        }
        self.data = Learning::default();
        self.dirty = false;
        self.last_write = now;
        self.writable = true;
        self.observed_file = false;
        Ok(())
    }

    pub(super) fn flush(&mut self, now: u64, force: bool) {
        if !self.dirty || !self.writable || (!force && now.saturating_sub(self.last_write) < 300) {
            return;
        }
        self.last_write = now;
        if self.observed_file
            && let Some(path) = &self.path
        {
            match fs::metadata(path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.data = Learning::default();
                    self.dirty = false;
                    self.observed_file = false;
                    return;
                }
                Err(error) => {
                    ServerEvent::LearningWriteFailed(error.kind()).write();
                    return;
                }
                Ok(_) => {}
            }
        }
        match self.write() {
            Ok(()) => {
                self.dirty = false;
                self.observed_file = true;
            }
            Err(error) => {
                ServerEvent::LearningWriteFailed(error.kind()).write();
            }
        }
    }

    fn write(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        fs::create_dir_all(parent)?;
        let temporary = temporary_path(path);
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary)?;
        let result = (|| {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
            let mut text = String::new();
            for (reading, entry) in &self.data.whole {
                write!(
                    text,
                    "whole\t{reading}\t{}\t{}\t{}",
                    entry.surface, entry.count, entry.last_selected
                )
                .expect("文字列へ書き込める");
                for (reading, surface) in &entry.segments {
                    write!(text, "\t{reading}\t{surface}").expect("文字列へ書き込める");
                }
                writeln!(text).expect("文字列へ書き込める");
            }
            for (reading, entry) in &self.data.words {
                writeln!(
                    text,
                    "word\t{reading}\t{}\t1\t{}",
                    entry.surface, entry.last_selected
                )
                .expect("文字列へ書き込める");
            }
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calliope_convert::{LearnSegment, LearnedWord, MAX_LEARNING_ENTRIES};
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "calliope-learning-file-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn learning_file_round_trip_throttles_writes_and_clear_writes_immediately() {
        let dir = Directory::new();
        let path = dir.0.join("learning.tsv");
        let mut file = LearningFile::new(Some(path.clone()), 1000);
        let dictionary = crate::tests::dictionary();
        let segments = [LearnSegment {
            reading: "あい".into(),
            surface: "試作乙".into(),
            changed: true,
        }];
        file.data
            .learn(&dictionary, &Default::default(), "あい", &segments, 1001);
        file.changed(1001, false);
        assert!(!path.exists());
        file.flush(1299, false);
        assert!(!path.exists());
        file.flush(1300, false);
        let bytes = fs::read(&path).unwrap();
        assert_eq!(LearningFile::new(Some(path.clone()), 1301).data, file.data);
        file.data
            .learn(&dictionary, &Default::default(), "あい", &segments, 1302);
        file.changed(1302, false);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        file.flush(1303, true);
        assert_ne!(fs::read(&path).unwrap(), bytes);
        fs::remove_file(&path).unwrap();
        file.flush(2000, true);
        assert!(!path.exists());
        file.clear(2001).unwrap();
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    }

    fn change(file: &mut LearningFile, now: u64) {
        file.data.words.insert(
            "あい".into(),
            LearnedWord {
                surface: "愛".into(),
                last_selected: now,
            },
        );
        file.changed(now, false);
    }

    #[test]
    fn unreadable_learning_is_not_replaced_but_clear_allows_saving_again() {
        let dir = Directory::new();
        let path = dir.0.join("learning.tsv");
        let original = "word\tはし\t橋\t1\t1\n".as_bytes();
        fs::write(&path, original).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(
            fs::read(&path).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        let mut file = LearningFile::new(Some(path.clone()), 0);
        change(&mut file, 300);
        file.flush(301, true);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        file.clear(302).unwrap();
        assert!(!path.exists());
        change(&mut file, 303);
        file.flush(304, true);
        assert_eq!(
            LearningFile::new(Some(path), 305).data.words["あい"].surface,
            "愛"
        );
    }

    #[test]
    fn externally_deleted_learning_is_dropped_and_new_learning_can_be_saved() {
        for loaded in [false, true] {
            let dir = Directory::new();
            let path = dir.0.join("learning.tsv");
            if loaded {
                fs::write(&path, "word\tはし\t橋\t1\t0\n").unwrap();
            }
            let mut file = LearningFile::new(Some(path.clone()), 0);
            change(&mut file, 300);
            fs::remove_file(&path).unwrap();
            change(&mut file, 301);
            file.flush(302, true);
            assert!(!path.exists());
            assert_eq!(file.data, Learning::default());
            change(&mut file, 602);
            assert!(path.exists());
            assert_eq!(file.data.words.len(), 1);
            assert_eq!(file.data.words["あい"].last_selected, 602);
            assert_eq!(LearningFile::new(Some(path), 603).data, file.data);
        }
    }

    #[test]
    fn failed_write_advances_the_interval_but_force_always_retries() {
        let dir = Directory::new();
        let path = dir.0.join("learning.tsv");
        let mut file = LearningFile::new(Some(path.clone()), 0);
        fs::create_dir(&path).unwrap();
        change(&mut file, 300);
        assert_eq!(file.last_write, 300);
        fs::remove_dir(&path).unwrap();
        file.flush(599, false);
        assert!(!path.exists());
        file.flush(599, true);
        assert!(path.exists());
        assert_eq!(file.last_write, 599);
    }

    #[test]
    fn clear_removes_both_the_saved_and_temporary_files() {
        for saved in [false, true] {
            let dir = Directory::new();
            let path = dir.0.join("learning.tsv");
            let temporary = dir.0.join("learning.tsv.tmp");
            if saved {
                fs::write(&path, "word\tあい\t愛\t1\t1\n").unwrap();
            }
            fs::write(&temporary, "保存の途中").unwrap();
            let mut file = LearningFile::new(Some(path.clone()), 0);
            file.clear(1).unwrap();
            assert!(!path.exists());
            assert!(!temporary.exists());
            assert_eq!(file.data, Learning::default());
            file.clear(2).unwrap();
        }
    }

    #[test]
    fn clear_reports_a_temporary_file_removal_failure() {
        let dir = Directory::new();
        let path = dir.0.join("learning.tsv");
        let temporary = dir.0.join("learning.tsv.tmp");
        fs::create_dir(&temporary).unwrap();
        let mut file = LearningFile::new(Some(path), 0);
        assert!(file.clear(1).is_err());
        assert!(temporary.is_dir());
    }

    #[test]
    fn save_reuses_one_temporary_file_and_keeps_permissions_private() {
        let dir = Directory::new();
        let path = dir.0.join("learning.tsv");
        let temporary = dir.0.join("learning.tsv.tmp");
        fs::write(&temporary, "前の書き込みの途中").unwrap();
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o644)).unwrap();
        let mut file = LearningFile::new(Some(path.clone()), 0);
        change(&mut file, 300);
        assert!(!temporary.exists());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        fs::write(&temporary, "前の書き込みの途中").unwrap();
        change(&mut file, 600);
        assert!(!temporary.exists());
        assert_eq!(LearningFile::new(Some(path), 601).data, file.data);
    }

    #[test]
    fn surface_limits_apply_to_loaded_whole_words_and_segments() {
        assert!(valid_text(&"漢".repeat(1000)));
        assert!(!valid_text(&"漢".repeat(1001)));
        let dir = Directory::new();
        let path = dir.0.join("learning.tsv");
        let large = "漢".repeat(1001);
        fs::write(&path, format!("word\tあ\t{}\t1\t0\nword\tい\t{large}\t1\t0\nwhole\tう\t{large}\t1\t0\tう\t{large}\n", "漢".repeat(1000))).unwrap();
        let file = LearningFile::new(Some(path), 0);
        assert_eq!(file.data.words.len(), 1);
        assert!(file.data.words.contains_key("あ"));
        assert!(file.data.whole.is_empty());
    }

    #[test]
    fn learning_file_skips_broken_lines_and_limits_both_record_kinds_together() {
        let dir = Directory::new();
        let path = dir.0.join("learning.tsv");
        fs::write(&path, b"whole\t\xff\nword\tbroken\nwhole\t\n").unwrap();
        assert_eq!(
            LearningFile::new(Some(path.clone()), 0).data,
            Learning::default()
        );
        let mut file = LearningFile::new(Some(path.clone()), 0);
        file.data.whole.insert(
            "あい".into(),
            LearnedWhole {
                surface: "試作乙".into(),
                count: 2,
                last_selected: 10002,
                segments: vec![("あい".into(), "試作乙".into())],
            },
        );
        for index in 0..MAX_LEARNING_ENTRIES + 1 {
            file.data.words.insert(
                format!("よみ{index}"),
                LearnedWord {
                    surface: "表記".into(),
                    last_selected: index as u64,
                },
            );
        }
        file.data.trim();
        assert_eq!(
            file.data.whole.len() + file.data.words.len(),
            MAX_LEARNING_ENTRIES
        );
        assert!(!file.data.words.contains_key("よみ0"));
        assert!(!file.data.words.contains_key("よみ1"));
        file.changed(300, false);
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(b"whole\ta\tb\t4\t1\ta\tb\nword\ta\tb\t0\t1\nwhole\ta\tb\t1\t1\tc\tb\nword\tx\ty\t1\tbad\n");
        fs::write(&path, bytes).unwrap();
        assert_eq!(LearningFile::new(Some(path), 301).data, file.data);
    }
}
