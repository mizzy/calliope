//! 辞書と接続コストを使うかな漢字変換。
//! 入力は最大200Unicodeスカラー値、候補数は1〜100件。
//! 全文・文節とも候補数はlimit件まで。limitが2以上なら文節の読み自体も候補に含める。

use calliope_dict::{Dictionary, PosClass};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};
use std::fmt;
use std::rc::Rc;

pub const MAX_READING_SCALARS: usize = 200;
pub const DEFAULT_LIMIT: usize = 10;
const MAX_LIMIT: usize = 100;
/// 例文中の実語より十分高いコスト。すべての位置に1文字の未知語を置き、経路を保証する。
pub const UNKNOWN_WORD_COST: i64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRequest;

impl fmt::Display for InvalidRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Invalid conversion reading, boundaries or limit")
    }
}

impl std::error::Error for InvalidRequest {}

/// 読みと境界を一緒に保持し、別の読みに検証済み境界を流用できないようにする。
pub struct ConversionRequest<'a> {
    reading: &'a str,
    char_offsets: Vec<usize>,
    forced_cuts: Option<Vec<usize>>,
    limit: usize,
}

impl<'a> ConversionRequest<'a> {
    pub fn new(
        reading: &'a str,
        boundaries: Option<&[usize]>,
        limit: usize,
    ) -> Result<Self, InvalidRequest> {
        let mut char_offsets: Vec<_> = reading
            .char_indices()
            .take(MAX_READING_SCALARS + 1)
            .map(|(offset, _)| offset)
            .collect();
        if char_offsets.len() > MAX_READING_SCALARS || !(1..=MAX_LIMIT).contains(&limit) {
            return Err(InvalidRequest);
        }
        let length = char_offsets.len();
        char_offsets.push(reading.len());
        let forced_cuts = boundaries
            .map(|boundaries| {
                let mut cuts = vec![0];
                let mut previous = 0;
                for &offset in boundaries {
                    if offset <= previous || offset >= length {
                        return Err(InvalidRequest);
                    }
                    cuts.push(char_offsets[offset]);
                    previous = offset;
                }
                cuts.push(reading.len());
                Ok(cuts)
            })
            .transpose()?;
        Ok(Self {
            reading,
            char_offsets,
            forced_cuts,
            limit,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Conversion {
    pub candidates: Vec<String>,
    pub segments: Vec<Segment>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Segment {
    pub reading: String,
    pub candidates: Vec<String>,
}

struct Node<'a> {
    start: usize,
    end: usize,
    surface: Cow<'a, str>,
    lid: u16,
    rid: u16,
    cost: i64,
    best_cost: i64,
}

struct Lattice<'a> {
    dictionary: &'a Dictionary,
    nodes: Vec<Node<'a>>,
    ending: Vec<Vec<usize>>,
}

fn full_width_symbol(surface: &str) -> Option<char> {
    match surface.as_bytes() {
        [b'~'] => Some('〜'),
        [symbol] if symbol.is_ascii_punctuation() => char::from_u32(u32::from(*symbol) + 0xFEE0),
        _ => None,
    }
}

fn connection(dictionary: &Dictionary, rid: u16, lid: u16) -> i64 {
    i64::from(
        dictionary
            .connection_cost(rid, lid)
            .expect("検証済みの品詞ID"),
    )
}

impl<'a> Lattice<'a> {
    fn new(dictionary: &'a Dictionary, request: &ConversionRequest<'a>) -> Self {
        let mut lattice = Self {
            dictionary,
            nodes: Vec::new(),
            ending: vec![Vec::new(); request.reading.len() + 1],
        };
        for offsets in request.char_offsets.windows(2) {
            let (start, next) = (offsets[0], offsets[1]);
            let end = request
                .forced_cuts
                .as_ref()
                .map_or(request.reading.len(), |cuts| {
                    cuts[cuts.partition_point(|&cut| cut <= start)]
                });
            for (len, entry) in dictionary.common_prefixes(&request.reading[start..end]) {
                lattice.push_with_symbol_variant(
                    Node {
                        start,
                        end: start + len,
                        surface: Cow::Borrowed(entry.surface),
                        lid: entry.lid,
                        rid: entry.rid,
                        cost: i64::from(entry.cost),
                        best_cost: 0,
                    },
                    next,
                );
            }
            lattice.push_with_symbol_variant(
                Node {
                    start,
                    end: next,
                    surface: Cow::Borrowed(&request.reading[start..next]),
                    lid: dictionary.general_noun_id(),
                    rid: dictionary.general_noun_id(),
                    cost: UNKNOWN_WORD_COST,
                    best_cost: 0,
                },
                next,
            );
        }
        lattice
    }

    fn push_with_symbol_variant(&mut self, node: Node<'a>, character_end: usize) {
        if let Some(symbol) = full_width_symbol(&node.surface).filter(|_| node.end == character_end)
        {
            // ponytail:記号がk個ある文では2^k通りの全角・半角がlimit件の全文候補枠を取り合う。文節ごとの候補選択（#15）が改善先。
            self.push(Node {
                surface: Cow::Owned(symbol.to_string()),
                cost: node.cost - 1,
                ..node
            });
        }
        self.push(node);
    }

    fn push(&mut self, mut node: Node<'a>) {
        // 前向きViterbi。各ノードまでの最小コストを後ろ向きA*の完全なヒューリスティックにする。
        let prefix = if node.start == 0 {
            connection(self.dictionary, 0, node.lid)
        } else {
            self.ending[node.start]
                .iter()
                .map(|&index| {
                    let previous = &self.nodes[index];
                    previous.best_cost + connection(self.dictionary, previous.rid, node.lid)
                })
                .min()
                .expect("全位置に未知語があるため接続できる")
        };
        node.best_cost = prefix + node.cost;
        self.ending[node.end].push(self.nodes.len());
        self.nodes.push(node);
    }

    fn nbest(&self, limit: usize) -> Vec<Path> {
        let mut queue = BinaryHeap::new();
        let mut arena = Vec::<SearchState>::new();
        let mut serial = 0;
        for &index in self.ending.last().expect("EOS位置がある") {
            let node = &self.nodes[index];
            let suffix_cost = connection(self.dictionary, node.rid, 0);
            queue.push(SearchPath {
                estimate: node.best_cost + suffix_cost,
                serial,
                suffix_cost,
                node: index,
                parent: None,
            });
            serial += 1;
        }
        let mut expanded = vec![HashSet::<Rc<str>>::new(); self.nodes.len()];
        let mut surfaces = HashSet::new();
        let mut results = Vec::new();
        while let Some(path) = queue.pop() {
            let index = path.node;
            // 同一ノードの同表記の接尾経路は最安の1件だけ残す。
            // N件の異なる接尾表記に同一の最短接頭経路を足せばN件の異なる解になる。
            // したがって各ノードの展開もN件まででよく、重複経路の指数的な列挙を避けられる。
            if expanded[index].len() == limit {
                continue;
            }
            let node = &self.nodes[index];
            // 待機中の状態には表記を持たせず、取り出したときだけ作る。
            // 展開済みの表記はarenaと重複検査集合で共有し、文字列として厳密に比較する。
            let surface = match path.parent {
                Some(parent) => format!("{}{}", node.surface, arena[parent].surface),
                None => node.surface.to_string(),
            };
            if expanded[index].contains(surface.as_str()) {
                continue;
            }
            let surface: Rc<str> = Rc::from(surface);
            expanded[index].insert(Rc::clone(&surface));
            if node.start == 0 {
                if surfaces.insert(Rc::clone(&surface)) {
                    // 経路のノード列は出力する候補だけで復元する。
                    let mut nodes = vec![index];
                    let mut parent = path.parent;
                    while let Some(index) = parent {
                        let state = &arena[index];
                        nodes.push(state.node);
                        parent = state.parent;
                    }
                    results.push(Path {
                        surface: surface.to_string(),
                        nodes,
                    });
                    if results.len() == limit {
                        break;
                    }
                }
                continue;
            }
            let parent = arena.len();
            arena.push(SearchState {
                node: index,
                parent: path.parent,
                surface,
            });
            for &previous in &self.ending[node.start] {
                if expanded[previous].len() == limit {
                    continue;
                }
                let predecessor = &self.nodes[previous];
                let suffix_cost = path.suffix_cost
                    + node.cost
                    + connection(self.dictionary, predecessor.rid, node.lid);
                queue.push(SearchPath {
                    estimate: predecessor.best_cost + suffix_cost,
                    serial,
                    suffix_cost,
                    node: previous,
                    parent: Some(parent),
                });
                serial += 1;
            }
        }
        results
    }
}

struct Path {
    surface: String,
    nodes: Vec<usize>,
}

struct SearchState {
    node: usize,
    parent: Option<usize>,
    surface: Rc<str>,
}

#[derive(PartialEq, Eq)]
struct SearchPath {
    estimate: i64,
    serial: usize,
    suffix_cost: i64,
    node: usize,
    parent: Option<usize>,
}

impl Ord for SearchPath {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .estimate
            .cmp(&self.estimate)
            .then_with(|| other.serial.cmp(&self.serial))
    }
}

impl PartialOrd for SearchPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn starts_bunsetsu(previous: PosClass, current: PosClass) -> bool {
    // ponytail: Mozcのsegmenter.defによる規則表は同梱しないため、複合名詞・接頭詞・サ変名詞／サ変接尾辞＋するだけを例外にする粗い文節分割。
    let starts = match current {
        PosClass::GeneralNoun
        | PosClass::ContentNoun
        | PosClass::SahenNoun
        | PosClass::ContentOther
        | PosClass::SuruVerb
        | PosClass::Prefix
        | PosClass::Symbol => true,
        PosClass::BosEos | PosClass::Functional | PosClass::SahenSuffix => false,
    };
    starts
        && previous != PosClass::Prefix
        && !(previous.is_noun() && current.is_noun())
        && !(matches!(previous, PosClass::SahenNoun | PosClass::SahenSuffix)
            && current == PosClass::SuruVerb)
}

pub fn convert(dictionary: &Dictionary, request: &ConversionRequest<'_>) -> Conversion {
    if request.reading.is_empty() {
        return Conversion {
            candidates: Vec::new(),
            segments: Vec::new(),
        };
    }
    let lattice = Lattice::new(dictionary, request);
    let paths = lattice.nbest(request.limit);
    let best = &paths[0];
    let cuts = request.forced_cuts.clone().unwrap_or_else(|| {
        let mut cuts = vec![0];
        for pair in best.nodes.windows(2) {
            let previous = dictionary
                .pos_class(lattice.nodes[pair[0]].rid)
                .expect("検証済みの品詞ID");
            let current = &lattice.nodes[pair[1]];
            if starts_bunsetsu(
                previous,
                dictionary.pos_class(current.lid).expect("検証済みの品詞ID"),
            ) {
                cuts.push(current.start);
            }
        }
        cuts.push(request.reading.len());
        cuts
    });
    let segments = cuts
        .windows(2)
        .map(|range| {
            let reading = &request.reading[range[0]..range[1]];
            let chosen = best
                .nodes
                .iter()
                .map(|&index| &lattice.nodes[index])
                .filter(|node| node.start >= range[0] && node.end <= range[1])
                .map(|node| node.surface.as_ref())
                .collect::<String>();
            let mut candidates = vec![chosen];
            // ponytail: 隣接文節の接続文脈は無視し、各文節をBOS/EOSで独立に評価する。
            let segment_request = ConversionRequest::new(reading, None, request.limit)
                .expect("検証済みの読みの部分列");
            for path in Lattice::new(dictionary, &segment_request).nbest(request.limit) {
                if candidates.len() == request.limit {
                    break;
                }
                if !candidates.contains(&path.surface) {
                    candidates.push(path.surface);
                }
            }
            if request.limit >= 2 && !candidates.iter().any(|surface| surface == reading) {
                if candidates.len() == request.limit {
                    candidates.pop();
                }
                candidates.push(reading.to_owned());
            }
            Segment {
                reading: reading.to_owned(),
                candidates,
            }
        })
        .collect();
    Conversion {
        candidates: paths.into_iter().map(|path| path.surface).collect(),
        segments,
    }
}

#[cfg(test)]
mod tests {
    use super::full_width_symbol;

    #[test]
    fn full_width_symbol_maps_all_32_ascii_symbols() {
        let half_width = r##"!"#$%&'()*+,-./:;<=>?@[\]^_`{|}~"##;
        let full_width = "！＂＃＄％＆＇（）＊＋，－．／：；＜＝＞？＠［＼］＾＿｀｛｜｝〜";
        assert_eq!(half_width.chars().count(), 32);
        assert_eq!(full_width.chars().count(), 32);
        for (symbol, expected) in half_width.chars().zip(full_width.chars()) {
            assert_eq!(full_width_symbol(&symbol.to_string()), Some(expected));
        }
    }

    #[test]
    fn full_width_symbol_rejects_letters_digits_and_other_surfaces() {
        for symbol in "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz".chars() {
            assert_eq!(full_width_symbol(&symbol.to_string()), None);
        }
        for surface in ["", " ", "\t", "\n", "\u{7f}", "？", "〜", "あ", "!?"] {
            assert_eq!(full_width_symbol(surface), None);
        }
    }
}
