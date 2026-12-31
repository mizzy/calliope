use crate::{ConversionRequest, DEFAULT_LIMIT, Lattice, Segmentation};
use calliope_dict::{Dictionary, user_dict::UserDictionary};
use std::collections::BTreeMap;

// 加点の単位はzenzの対数確率。値の根拠はissue #55の設計メモにある。
pub const WHOLE_BONUS: f64 = 4.0;
pub const WORD_BONUS: f64 = 0.5;
pub const COST_PER_POINT: f64 = 500.0;
pub const MAX_LEARNING_ENTRIES: usize = 10_000;

pub struct LearnSegment {
    pub reading: String,
    pub surface: String,
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnedWhole {
    pub surface: String,
    pub count: u8,
    pub last_selected: u64,
    pub segments: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnedWord {
    pub surface: String,
    pub last_selected: u64,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Learning {
    pub whole: BTreeMap<String, LearnedWhole>,
    pub words: BTreeMap<String, LearnedWord>,
}

pub fn segment_words(
    dictionary: &Dictionary,
    user: &UserDictionary,
    reading: &str,
    surface: &str,
) -> Vec<(String, String)> {
    let Ok(request) = ConversionRequest::new(reading, Segmentation::Automatic, DEFAULT_LIMIT)
    else {
        return Vec::new();
    };
    let lattice = Lattice::new(dictionary, user, &request);
    let paths = lattice.nbest(DEFAULT_LIMIT);
    paths
        .iter()
        .find(|path| path.surface == surface)
        .map_or_else(Vec::new, |path| {
            path.nodes
                .iter()
                .filter_map(|&index| {
                    let node = &lattice.nodes[index];
                    let reading = &reading[node.start..node.end];
                    (reading != node.surface).then(|| (reading.to_owned(), node.surface.to_owned()))
                })
                .collect()
        })
}

impl Learning {
    pub fn learn(
        &mut self,
        dictionary: &Dictionary,
        user: &UserDictionary,
        reading: &str,
        segments: &[LearnSegment],
        now: u64,
    ) -> bool {
        let surface: String = segments
            .iter()
            .map(|segment| segment.surface.as_str())
            .collect();
        if segments.iter().all(|segment| !segment.changed)
            && self.whole.get(reading).is_some_and(|entry| {
                entry.surface != surface
                    && entry
                        .segments
                        .iter()
                        .map(|(reading, _)| reading.as_str())
                        .eq(segments.iter().map(|segment| segment.reading.as_str()))
            })
        {
            return false;
        }
        let count = self
            .whole
            .get(reading)
            .filter(|entry| entry.surface == surface)
            .map_or(1, |entry| (entry.count + 1).min(3));
        let entry = LearnedWhole {
            surface,
            count,
            last_selected: now,
            segments: segments
                .iter()
                .map(|segment| (segment.reading.clone(), segment.surface.clone()))
                .collect(),
        };
        let mut changed = self.whole.get(reading) != Some(&entry);
        self.whole.insert(reading.to_owned(), entry);
        for segment in segments.iter().filter(|segment| segment.changed) {
            if self
                .words
                .get(&segment.reading)
                .is_some_and(|entry| entry.surface != segment.surface)
            {
                self.words.remove(&segment.reading);
                changed = true;
            }
            for (reading, surface) in
                segment_words(dictionary, user, &segment.reading, &segment.surface)
            {
                let entry = LearnedWord {
                    surface,
                    last_selected: now,
                };
                changed |= self.words.get(&reading) != Some(&entry);
                self.words.insert(reading, entry);
            }
        }
        self.trim();
        changed
    }

    pub fn forget(
        &mut self,
        dictionary: &Dictionary,
        user: &UserDictionary,
        reading: &str,
        segment_reading: &str,
        surface: &str,
    ) -> bool {
        let mut changed = self.whole.remove(reading).is_some();
        for (reading, surface) in segment_words(dictionary, user, segment_reading, surface) {
            if self
                .words
                .get(&reading)
                .is_some_and(|entry| entry.surface == surface)
            {
                self.words.remove(&reading);
                changed = true;
            }
        }
        changed
    }

    pub fn trim(&mut self) {
        let excess = (self.whole.len() + self.words.len()).saturating_sub(MAX_LEARNING_ENTRIES);
        if excess == 0 {
            return;
        }
        let mut entries: Vec<_> = self
            .whole
            .iter()
            .map(|(reading, entry)| (entry.last_selected, true, reading.clone()))
            .chain(
                self.words
                    .iter()
                    .map(|(reading, entry)| (entry.last_selected, false, reading.clone())),
            )
            .collect();
        entries.sort();
        for (_, whole, reading) in entries.into_iter().take(excess) {
            if whole {
                self.whole.remove(&reading);
            } else {
                self.words.remove(&reading);
            }
        }
    }
}
