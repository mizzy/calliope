//! 辞書と接続コストを使うかな漢字変換。
//! 入力は最大200Unicodeスカラー値、通常候補数は1〜100件。
//! 全文候補は通常limit件まで。文節では通常候補とは別に登録語の形も返す。
//! 読み全体に一致するユーザー語は行順で先頭に置く。
//! 文中の文節ではラティスの1位を保ち、一致するユーザー語を行順で続ける。
//! limitが2以上なら登録表記をすべて返し、文節と登録語に一致する全文では読み自体も含める。
//! 読み自体も通常候補の上限に数える。limitが1なら登録表記を含めて全体で1件。
//! convert_withは半角の別形を足す前の全文候補を辞書順で選ぶ関数へ渡す。None・範囲外・0番はconvertと同じ。
//! 読み全体が登録語なら選ばず、辞書1位の登録語ノードをすべて含む候補だけを渡す。
//! 選択時は区切りをExactにしたconvertの文節候補と元の全文候補を保ち、選んだ表記・半角の別形を先頭へ移す。上限は2件まで超えてよい。
//! 文節の読みが完全一致する絵文字はemojiに原本の行順ですべて返す。
//! 描画可否・重複・追加数はクライアントで判定する。
//! limitが1ならemojiは空とし、文節分割のラティス・N-bestと全文候補にも含めない。

use calliope_dict::user_dict::{Reading, UserDictionary};
use calliope_dict::{Dictionary, PosClass};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashSet};
use std::fmt;
use std::hash::Hash;
use std::rc::Rc;

mod learning;
pub use learning::{
    COST_PER_POINT, LearnSegment, LearnedWhole, LearnedWord, Learning, MAX_LEARNING_ENTRIES,
    WHOLE_BONUS, WORD_BONUS, segment_words,
};

pub const MAX_READING_SCALARS: usize = 200;
pub const DEFAULT_LIMIT: usize = 10;
const MAX_LIMIT: usize = 100;
// ponytail:登録語の形はユーザー語ノードの並びが異なる上位16件に限る。登録語を使わない空の並びも1件に数える。
const MAX_USER_NODE_SEQUENCES: usize = 16;
// ponytail:登録した読みを長く並べると置き換えが数万件になるため、1つの文節の形は1000件までにする。
const MAX_USER_FORM_CANDIDATES: usize = 1000;
/// 例文中の実語より十分高いコスト。すべての位置に1文字の未知語を置き、経路を保証する。
pub const UNKNOWN_WORD_COST: i64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRequest;

impl fmt::Display for InvalidRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Invalid conversion reading, segmentation or limit")
    }
}

impl std::error::Error for InvalidRequest {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segmentation<'a> {
    Automatic,
    Exact(&'a [usize]),
    ResegmentTail(&'a [usize]),
}

/// 読みと境界を一緒に保持し、別の読みに検証済み境界を流用できないようにする。
pub struct ConversionRequest<'a> {
    reading: &'a str,
    char_offsets: Vec<usize>,
    forced_cuts: Vec<usize>,
    automatic_tail_start: Option<usize>,
    limit: usize,
    automatic: bool,
}

impl<'a> ConversionRequest<'a> {
    pub fn new(
        reading: &'a str,
        segmentation: Segmentation<'_>,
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
        let boundaries = match segmentation {
            Segmentation::Automatic => &[][..],
            Segmentation::Exact(boundaries) | Segmentation::ResegmentTail(boundaries) => boundaries,
        };
        let mut forced_cuts = vec![0];
        let mut previous = 0;
        for &offset in boundaries {
            if offset <= previous || offset >= length {
                return Err(InvalidRequest);
            }
            forced_cuts.push(char_offsets[offset]);
            previous = offset;
        }
        let automatic_tail_start = match segmentation {
            Segmentation::Automatic | Segmentation::ResegmentTail(_) => forced_cuts.last().copied(),
            Segmentation::Exact(_) => None,
        };
        forced_cuts.push(reading.len());
        Ok(Self {
            reading,
            char_offsets,
            forced_cuts,
            automatic_tail_start,
            limit,
            automatic: matches!(segmentation, Segmentation::Automatic),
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
    pub emoji: Vec<String>,
}

struct Node<'a> {
    start: usize,
    end: usize,
    surface: &'a str,
    lid: u16,
    rid: u16,
    cost: i64,
    best_cost: i64,
    is_user: bool,
}

struct Lattice<'a> {
    dictionary: &'a Dictionary,
    reading: &'a str,
    nodes: Vec<Node<'a>>,
    ending: Vec<Vec<usize>>,
}

fn symbol_forms(reading: &str) -> Option<(&'static str, &'static str)> {
    const HALF_WIDTH: &str = r##"!"#$%&'()*+,-./:;<=>?@[\]^_`{|}~"##;
    const FULL_WIDTH: &str = "！＂＃＄％＆＇（）＊＋，－．／：；＜＝＞？＠［＼］＾＿｀｛｜｝〜";
    // 全角記号はすべてUTF-8で3バイト。末尾の~には波ダッシュを使う。
    let index = match reading.len() {
        1 => HALF_WIDTH.find(reading)?,
        3 => FULL_WIDTH.find(reading)? / 3,
        _ => return None,
    };
    Some((
        &HALF_WIDTH[index..index + 1],
        &FULL_WIDTH[index * 3..index * 3 + 3],
    ))
}

fn connection(dictionary: &Dictionary, rid: u16, lid: u16) -> i64 {
    i64::from(
        dictionary
            .connection_cost(rid, lid)
            .expect("検証済みの品詞ID"),
    )
}

/// 登録語は名詞として扱い、同じ読みの名詞の最小コストから500引き、7820を上限にする。
fn user_word_cost(dictionary: &Dictionary, reading: &Reading) -> i64 {
    // 7820は実辞書の一般名詞268477語のコスト中央値。名詞がない場合もこの値を使う。
    let cost = dictionary
        .lookup(reading.as_str())
        .filter(|entry| {
            dictionary
                .pos_class(entry.lid)
                .expect("検証済みの品詞ID")
                .is_noun()
        })
        .map(|entry| i64::from(entry.cost))
        .min()
        .map_or(7820, |cost| 7820.min(cost - 500));
    // 1文字の名詞は「はし」の「し」や「この」の「こ」を置き換えやすい。
    // 3000は実辞書でかな1文字ずつの登録を約130の読みで測り、崩れが0になった最小値。
    if reading.as_str().chars().count() == 1 {
        cost + 3000
    } else {
        cost
    }
}

impl<'a> Lattice<'a> {
    fn new(
        dictionary: &'a Dictionary,
        user: &'a UserDictionary,
        request: &ConversionRequest<'a>,
    ) -> Self {
        let mut lattice = Self {
            dictionary,
            reading: request.reading,
            nodes: Vec::new(),
            ending: vec![Vec::new(); request.reading.len() + 1],
        };
        for offsets in request.char_offsets.windows(2) {
            let (start, next) = (offsets[0], offsets[1]);
            let end = request.forced_cuts[request.forced_cuts.partition_point(|&cut| cut <= start)];
            let symbol = symbol_forms(&request.reading[start..next]);
            let single_entries = symbol.into_iter().flat_map(|(half_width, _)| {
                dictionary
                    .lookup(half_width)
                    .map(move |entry| (next - start, entry))
            });
            let prefixes = dictionary
                .common_prefixes(&request.reading[start..end])
                .filter(|(len, _)| symbol.is_none() || *len != next - start);
            for (len, entry) in single_entries.chain(prefixes) {
                lattice.push(Node {
                    start,
                    end: start + len,
                    surface: entry.surface,
                    lid: entry.lid,
                    rid: entry.rid,
                    cost: i64::from(entry.cost),
                    best_cost: 0,
                    is_user: false,
                });
            }
            let mut previous_user_length = 0;
            for (len, entry) in user.common_prefixes(&request.reading[start..end]) {
                // 同じ読みは費用も接続も同じなので、ファイルの先頭の表記だけを探索する。
                if len == previous_user_length {
                    continue;
                }
                previous_user_length = len;
                lattice.push(Node {
                    start,
                    end: start + len,
                    surface: entry.surface().as_str(),
                    lid: dictionary.general_noun_id(),
                    rid: dictionary.general_noun_id(),
                    cost: user_word_cost(dictionary, entry.reading()),
                    best_cost: 0,
                    is_user: true,
                });
            }
            lattice.push(Node {
                start,
                end: next,
                surface: &request.reading[start..next],
                lid: dictionary.general_noun_id(),
                rid: dictionary.general_noun_id(),
                cost: UNKNOWN_WORD_COST,
                best_cost: 0,
                is_user: false,
            });
        }
        lattice
    }

    fn push(&mut self, mut node: Node<'a>) {
        let reading = &self.reading[node.start..node.end];
        // 読みの全半角にかかわらず、同じASCII記号の表記だけを全角にそろえる。
        if let Some((_, full_width)) =
            symbol_forms(reading).filter(|&(half_width, _)| node.surface == half_width)
        {
            node.surface = full_width;
        }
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
        self.nbest_by(limit, |index, suffix: Option<&Rc<str>>| {
            let surface = self.nodes[index].surface;
            Rc::from(match suffix {
                Some(suffix) => format!("{surface}{suffix}"),
                None => surface.to_owned(),
            })
        })
    }

    fn matching_path(&self, surface: &str, user: &UserDictionary) -> Option<Path> {
        // 保存した表記が上位候補にない場合だけ、表記の接頭辞に合う最安経路を求める。
        type SurfaceMatch = (i64, Option<(usize, usize)>);
        let mut states: Vec<BTreeMap<usize, SurfaceMatch>> =
            vec![BTreeMap::new(); self.nodes.len()];
        for (index, node) in self.nodes.iter().enumerate() {
            let reading = &self.reading[node.start..node.end];
            let mut surfaces = vec![node.surface];
            if let Some((half, _)) = symbol_forms(reading).filter(|&(_, full)| node.surface == full)
            {
                surfaces.push(half);
            }
            if node.is_user {
                surfaces.extend(user.lookup(reading).map(|entry| entry.surface().as_str()));
            }
            let prefixes: Vec<_> = if node.start == 0 {
                vec![(
                    0,
                    connection(self.dictionary, 0, node.lid) + node.cost,
                    None,
                )]
            } else {
                self.ending[node.start]
                    .iter()
                    .flat_map(|&previous| {
                        states[previous].iter().map(move |(&end, &(cost, _))| {
                            (
                                end,
                                cost + connection(
                                    self.dictionary,
                                    self.nodes[previous].rid,
                                    node.lid,
                                ) + node.cost,
                                Some((previous, end)),
                            )
                        })
                    })
                    .collect()
            };
            for (start, cost, parent) in prefixes {
                for part in &surfaces {
                    if !surface[start..].starts_with(part) {
                        continue;
                    }
                    let end = start + part.len();
                    if states[index]
                        .get(&end)
                        .is_none_or(|&(previous, _)| cost < previous)
                    {
                        states[index].insert(end, (cost, parent));
                    }
                }
            }
        }
        let (mut index, cost) = self
            .ending
            .last()?
            .iter()
            .filter_map(|&index| {
                states[index].get(&surface.len()).map(|&(cost, _)| {
                    (
                        index,
                        cost + connection(self.dictionary, self.nodes[index].rid, 0),
                    )
                })
            })
            .min_by_key(|&(_, cost)| cost)?;
        let mut nodes = vec![index];
        let mut end = surface.len();
        while let Some((previous, previous_end)) = states[index][&end].1 {
            nodes.push(previous);
            index = previous;
            end = previous_end;
        }
        nodes.reverse();
        Some(Path {
            surface: surface.to_owned(),
            nodes,
            cost,
        })
    }

    fn nbest_by<K: Clone + Eq + Hash>(
        &self,
        limit: usize,
        key: impl Fn(usize, Option<&K>) -> K,
    ) -> Vec<Path> {
        let mut queue = BinaryHeap::new();
        let mut arena = Vec::<SearchState<K>>::new();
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
        let mut expanded = vec![HashSet::<K>::new(); self.nodes.len()];
        let mut seen = HashSet::new();
        let mut results = Vec::new();
        while let Some(path) = queue.pop() {
            let index = path.node;
            // 同一ノードで鍵が等しい接尾経路は最安の1件だけ残す。
            // N件の異なる接尾の鍵に同一の最短接頭経路を足せばN件の異なる解になる。
            // したがって各ノードの展開もN件まででよく、重複経路の指数的な列挙を避けられる。
            if expanded[index].len() == limit {
                continue;
            }
            let node = &self.nodes[index];
            // 鍵は取り出したときだけ作る。登録語の形の重複判定では表記を作らない。
            let key = key(index, path.parent.map(|parent| &arena[parent].key));
            if !expanded[index].insert(key.clone()) {
                continue;
            }
            if node.start == 0 {
                if seen.insert(key) {
                    // 経路のノード列は出力する候補だけで復元する。
                    let mut nodes = vec![index];
                    let mut parent = path.parent;
                    while let Some(index) = parent {
                        let state = &arena[index];
                        nodes.push(state.node);
                        parent = state.parent;
                    }
                    results.push(Path {
                        surface: nodes
                            .iter()
                            .map(|&index| self.nodes[index].surface)
                            .collect(),
                        nodes,
                        cost: path.estimate,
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
                key,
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

    fn segment_path(&self, path: &Path, range: &[usize]) -> Path {
        let nodes: Vec<_> = path
            .nodes
            .iter()
            .copied()
            .filter(|&index| {
                let node = &self.nodes[index];
                node.start >= range[0] && node.end <= range[1]
            })
            .collect();
        let mut surface = String::new();
        let mut cost = 0;
        let mut rid = 0;
        for &index in &nodes {
            let node = &self.nodes[index];
            surface.push_str(node.surface);
            cost += connection(self.dictionary, rid, node.lid) + node.cost;
            rid = node.rid;
        }
        Path {
            surface,
            nodes,
            cost: cost + connection(self.dictionary, rid, 0),
        }
    }

    fn candidates(&self, best: &Path, paths: &[Path], limit: usize) -> Vec<Candidate> {
        let mut half_width = String::new();
        for &index in &best.nodes {
            let node = &self.nodes[index];
            let reading = &self.reading[node.start..node.end];
            half_width.push_str(
                symbol_forms(reading)
                    .filter(|&(_, full_width)| node.surface == full_width)
                    .map_or(node.surface, |(half_width, _)| half_width),
            );
        }
        let mut candidates = vec![Candidate {
            surface: best.surface.clone(),
            cost: best.cost,
        }];
        // ponytail: 各候補は最良経路の全角・半角だけを先頭に置く。幅の混在は文節ごとの候補選択で行う。
        if limit >= 2 && half_width != best.surface {
            candidates.push(Candidate {
                surface: half_width,
                cost: best.cost,
            });
        }
        for path in paths {
            if candidates.len() == limit {
                break;
            }
            if !candidates
                .iter()
                .any(|candidate| candidate.surface == path.surface)
            {
                candidates.push(Candidate {
                    surface: path.surface.clone(),
                    cost: path.cost,
                });
            }
        }
        candidates
    }

    fn normal_segment_candidates(
        &self,
        best: &Path,
        reading: &str,
        empty_user: &UserDictionary,
        limit: usize,
    ) -> Vec<Candidate> {
        // ponytail: 隣接文節の接続文脈は無視し、各文節をBOS/EOSで独立に評価する。
        let segment_request = ConversionRequest::new(reading, Segmentation::Automatic, limit)
            .expect("検証済みの読みの部分列");
        let paths = Lattice::new(self.dictionary, empty_user, &segment_request).nbest(limit);
        let mut candidates = self.candidates(best, &paths, limit);
        if limit >= 2
            && !candidates
                .iter()
                .any(|candidate| candidate.surface == reading)
        {
            // 読みを末尾に入れるときも、置き換えた通常候補の費用を差し込みの境目に使う。
            let cost = if candidates.len() == limit {
                candidates.pop().expect("通常候補がある").cost
            } else {
                i64::MAX
            };
            candidates.push(Candidate {
                surface: reading.to_owned(),
                cost,
            });
        }
        candidates
    }

    fn user_form(&self, path: &Path) -> Option<UserForm<'a>> {
        let parts: Vec<_> = path
            .nodes
            .iter()
            .map(|&index| {
                let node = &self.nodes[index];
                (
                    node.surface,
                    node.is_user.then_some(&self.reading[node.start..node.end]),
                )
            })
            .collect();
        parts
            .iter()
            .any(|(_, reading)| reading.is_some())
            .then_some(UserForm {
                parts,
                cost: path.cost,
            })
    }

    fn user_candidates(
        &self,
        user: &UserDictionary,
        contextual: Option<UserForm<'a>>,
        normal: &[Candidate],
        limit: usize,
    ) -> Vec<Candidate> {
        // 登録表記は後で展開し、登録数で探索量を増やさない。
        let paths = self.nbest_by(
            MAX_USER_NODE_SEQUENCES,
            |index, suffix: Option<&Rc<[usize]>>| {
                if self.nodes[index].is_user {
                    std::iter::once(index)
                        .chain(suffix.into_iter().flat_map(|suffix| suffix.iter().copied()))
                        .collect()
                } else {
                    suffix.cloned().unwrap_or_default()
                }
            },
        );
        let mut sequences = HashSet::new();
        let mut forms: Vec<_> = contextual
            .into_iter()
            .chain(paths.iter().filter_map(|path| self.user_form(path)))
            .filter(|form| sequences.insert(form.sequence()))
            .collect();
        forms.sort_by_key(|form| form.cost);
        let cutoff = normal.get(limit - 1).map(|candidate| candidate.cost);
        let normal_surfaces: HashSet<_> =
            normal.iter().map(|candidate| &candidate.surface).collect();
        forms
            .iter()
            .take_while(|form| cutoff.is_none_or(|cost| form.cost <= cost))
            .flat_map(|form| form.expand(user))
            .filter(|candidate| !normal_surfaces.contains(&candidate.surface))
            .take(MAX_USER_FORM_CANDIDATES)
            .collect()
    }
}

struct Candidate {
    surface: String,
    cost: i64,
}

struct UserForm<'a> {
    parts: Vec<(&'a str, Option<&'a str>)>,
    cost: i64,
}

impl<'a> UserForm<'a> {
    fn sequence(&self) -> Vec<&'a str> {
        self.parts
            .iter()
            .filter_map(|&(_, reading)| reading)
            .collect()
    }

    fn expand<'b>(&'b self, user: &'b UserDictionary) -> impl Iterator<Item = Candidate> + 'b {
        let replacements =
            self.parts
                .iter()
                .enumerate()
                .flat_map(move |(index, &(surface, reading))| {
                    reading
                        .into_iter()
                        .flat_map(move |reading| user.lookup(reading))
                        .filter(move |entry| entry.surface().as_str() != surface)
                        .map(move |entry| (index, entry.surface().as_str()))
                });
        std::iter::once(None)
            .chain(replacements.map(Some))
            .map(move |replacement| Candidate {
                surface: self
                    .parts
                    .iter()
                    .enumerate()
                    .map(|(index, &(surface, _))| match replacement {
                        Some((position, replacement)) if position == index => replacement,
                        _ => surface,
                    })
                    .collect(),
                cost: self.cost,
            })
    }
}

struct Path {
    surface: String,
    nodes: Vec<usize>,
    cost: i64,
}

struct SearchState<K> {
    node: usize,
    parent: Option<usize>,
    key: K,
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

fn user_surfaces<'a>(user: &'a UserDictionary, reading: &str) -> Vec<&'a str> {
    user.lookup(reading)
        .map(|entry| entry.surface().as_str())
        .collect()
}

fn select_candidates(
    normal: Vec<Candidate>,
    first: Option<String>,
    user_surfaces: &[&str],
    user_candidates: Vec<Candidate>,
    limit: usize,
) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |surface: String| {
        if seen.insert(surface.clone()) {
            candidates.push(surface);
        }
    };
    for surface in first
        .into_iter()
        .chain(user_surfaces.iter().map(|&surface| surface.to_owned()))
    {
        push(surface);
    }
    if limit == 1 {
        candidates.truncate(1);
        return candidates;
    }
    let mut forms = user_candidates.into_iter().peekable();
    for candidate in normal {
        while forms.peek().is_some_and(|form| form.cost < candidate.cost) {
            let form = forms.next().expect("登録語の形がある");
            push(form.surface);
        }
        push(candidate.surface);
    }
    for form in forms {
        push(form.surface);
    }
    candidates
}

fn choose_path_index(
    lattice: &Lattice<'_>,
    paths: &[Path],
    choose: impl FnOnce(&[&str]) -> Option<usize>,
) -> usize {
    if paths.len() < 2 {
        return 0;
    }
    let indices = eligible_path_indices(lattice, paths);
    if indices.len() < 2 {
        return 0;
    }
    let surfaces: Vec<_> = indices
        .iter()
        .map(|&index| paths[index].surface.as_str())
        .collect();
    choose(&surfaces)
        .and_then(|index| indices.get(index).copied())
        .unwrap_or(0)
}

fn eligible_path_indices(lattice: &Lattice<'_>, paths: &[Path]) -> Vec<usize> {
    let required: Vec<_> = paths[0]
        .nodes
        .iter()
        .copied()
        .filter(|&index| lattice.nodes[index].is_user)
        .collect();
    paths
        .iter()
        .enumerate()
        .filter(|(_, path)| required.iter().all(|index| path.nodes.contains(index)))
        .map(|(index, _)| index)
        .collect()
}

fn segment_cuts(
    lattice: &Lattice<'_>,
    request: &ConversionRequest<'_>,
    best: &Path,
    whole_user_reading: bool,
) -> Vec<usize> {
    let mut cuts = request.forced_cuts.clone();
    // 読み全体が登録語なら、指定境界がないときは自動で区切らない。
    if let Some(tail_start) = request.automatic_tail_start.filter(|_| !whole_user_reading) {
        // 最後の指定境界までは厳密に保ち、その後ろだけ通常の文節分割を行う。
        cuts.pop();
        for pair in best.nodes.windows(2) {
            let previous = lattice
                .dictionary
                .pos_class(lattice.nodes[pair[0]].rid)
                .expect("検証済みの品詞ID");
            let current = &lattice.nodes[pair[1]];
            if current.start > tail_start
                && starts_bunsetsu(
                    previous,
                    lattice
                        .dictionary
                        .pos_class(current.lid)
                        .expect("検証済みの品詞ID"),
                )
            {
                cuts.push(current.start);
            }
        }
        cuts.push(request.reading.len());
    }
    cuts
}

fn put_first(candidates: &mut Vec<String>, mut surfaces: Vec<String>) {
    candidates.retain(|candidate| !surfaces.contains(candidate));
    surfaces.append(candidates);
    *candidates = surfaces;
}

fn restore_segmented_whole(
    mut result: Conversion,
    whole: Option<&LearnedWhole>,
    limit: usize,
) -> Conversion {
    let Some(whole) = whole.filter(|whole| {
        result
            .segments
            .iter()
            .map(|segment| segment.reading.as_str())
            .eq(whole.segments.iter().map(|(reading, _)| reading.as_str()))
    }) else {
        return result;
    };
    for (segment, (_, surface)) in result.segments.iter_mut().zip(&whole.segments) {
        put_first(&mut segment.candidates, vec![surface.clone()]);
        if limit == 1 {
            segment.candidates.truncate(limit);
        }
    }
    put_first(&mut result.candidates, vec![whole.surface.clone()]);
    result.candidates.truncate(limit);
    result
}

pub struct BestCost {
    pub cost: i64,
    pub uses_user: bool,
}

pub fn best_cost(
    dictionary: &Dictionary,
    user: &UserDictionary,
    reading: &str,
) -> Result<BestCost, InvalidRequest> {
    let request = ConversionRequest::new(reading, Segmentation::Automatic, 1)?;
    if reading.is_empty() {
        return Ok(BestCost {
            cost: 0,
            uses_user: false,
        });
    }
    let lattice = Lattice::new(dictionary, user, &request);
    let best = lattice.nbest(1).remove(0);
    Ok(BestCost {
        cost: best.cost,
        uses_user: best.nodes.iter().any(|&index| lattice.nodes[index].is_user),
    })
}

pub fn convert(
    dictionary: &Dictionary,
    user: &UserDictionary,
    request: &ConversionRequest<'_>,
) -> Conversion {
    convert_with(dictionary, user, request, |_| None)
}

pub fn convert_with(
    dictionary: &Dictionary,
    user: &UserDictionary,
    request: &ConversionRequest<'_>,
    choose: impl FnOnce(&[&str]) -> Option<usize>,
) -> Conversion {
    convert_using(dictionary, user, request, None, |lattice, paths, _| {
        choose_path_index(lattice, paths, choose)
    })
}

pub fn convert_with_learning(
    dictionary: &Dictionary,
    user: &UserDictionary,
    request: &ConversionRequest<'_>,
    learning: Option<&Learning>,
    context: &str,
    score: impl FnOnce(&[&str]) -> Option<Vec<f64>>,
) -> Conversion {
    let saved = learning.and_then(|learning| learning.whole.get(request.reading));
    let learning = learning.filter(|_| request.automatic);
    convert_using(dictionary, user, request, saved, |lattice, paths, whole| {
        let indices = eligible_path_indices(lattice, paths);
        let candidates: Vec<_> = indices
            .iter()
            .map(|&index| paths[index].surface.as_str())
            .collect();
        let scores = (indices.len() > 1)
            .then(|| score(&candidates))
            .flatten()
            .filter(|scores| {
                scores.len() == indices.len() && scores.iter().all(|score| score.is_finite())
            });
        let remembered = |index: usize| {
            let node = &lattice.nodes[index];
            learning
                .and_then(|learning| learning.words.get(&lattice.reading[node.start..node.end]))
                .is_some_and(|entry| entry.surface == node.surface)
        };
        let mut selected = 0;
        let mut best_score = f64::NEG_INFINITY;
        for (position, &index) in indices.iter().enumerate() {
            let path = &paths[index];
            let bonus = whole
                .filter(|entry| entry.surface == path.surface)
                .map_or(0.0, |entry| WHOLE_BONUS * f64::from(entry.count))
                + path.nodes.iter().filter(|&&node| remembered(node)).count() as f64 * WORD_BONUS;
            let value = scores
                .as_ref()
                .map_or(-(path.cost as f64) / COST_PER_POINT, |scores| {
                    scores[position]
                })
                + bonus;
            if value > best_score {
                selected = index;
                best_score = value;
            }
        }
        let selected_segments = whole
            .filter(|entry| entry.surface == paths[selected].surface)
            .map_or_else(
                || segment_cuts(lattice, request, &paths[selected], false).len() - 1,
                |entry| entry.segments.len(),
            );
        if context.is_empty()
            && selected_segments == 1
            && let Some(&index) = indices.iter().find(|&&index| {
                saved.is_none_or(|entry| entry.surface == paths[index].surface)
                    && !paths[index].nodes.is_empty()
                    && paths[index].nodes.iter().all(|&node| remembered(node))
                    && segment_cuts(lattice, request, &paths[index], false).len() == 2
            })
        {
            return index;
        }
        selected
    })
}

fn convert_using(
    dictionary: &Dictionary,
    user: &UserDictionary,
    request: &ConversionRequest<'_>,
    whole: Option<&LearnedWhole>,
    choose: impl FnOnce(&Lattice<'_>, &[Path], Option<&LearnedWhole>) -> usize,
) -> Conversion {
    if request.reading.is_empty() {
        return Conversion {
            candidates: Vec::new(),
            segments: Vec::new(),
        };
    }
    let lattice = Lattice::new(dictionary, user, request);
    let empty_user = UserDictionary::default();
    let has_user_nodes = lattice.nodes.iter().any(|node| node.is_user);
    let whole_user_reading =
        request.forced_cuts.len() == 2 && user.lookup(request.reading).next().is_some();
    let mut paths = lattice.nbest(request.limit);
    let original_count = paths.len();
    let whole = whole.filter(|_| {
        user.lookup(request.reading).next().is_none()
            && !paths[0]
                .nodes
                .iter()
                .any(|&index| lattice.nodes[index].is_user)
    });
    // 区切り指定時は採点や分割に使わず、結果の読みが一致するときだけ表記を戻す。
    let segmented_whole = whole.filter(|_| !request.automatic);
    let whole = whole.filter(|_| request.automatic);
    let whole_index = whole.map(|entry| {
        paths
            .iter()
            .position(|path| path.surface == entry.surface)
            .unwrap_or_else(|| {
                paths.push(
                    lattice
                        .matching_path(&entry.surface, user)
                        .unwrap_or_else(|| Path {
                            surface: entry.surface.clone(),
                            nodes: Vec::new(),
                            cost: UNKNOWN_WORD_COST * request.reading.chars().count() as i64,
                        }),
                );
                paths.len() - 1
            })
    });
    let selected = if whole_user_reading {
        0
    } else {
        choose(&lattice, &paths, whole)
    };
    let best = &paths[selected];
    let learned = whole.filter(|_| whole_index == Some(selected));
    let cuts = learned.map_or_else(
        || segment_cuts(&lattice, request, best, whole_user_reading),
        |entry| {
            let mut cuts = vec![0];
            for (reading, _) in &entry.segments {
                cuts.push(cuts.last().unwrap() + reading.len());
            }
            cuts
        },
    );
    if selected != 0 || learned.is_some() {
        let exact_request = ConversionRequest {
            reading: request.reading,
            char_offsets: request.char_offsets.clone(),
            forced_cuts: cuts.clone(),
            automatic_tail_start: None,
            limit: request.limit,
            automatic: false,
        };
        let mut result = convert(dictionary, user, &exact_request);
        for (index, (segment, range)) in result.segments.iter_mut().zip(cuts.windows(2)).enumerate()
        {
            put_first(
                &mut segment.candidates,
                learned.map_or_else(
                    || {
                        lattice
                            .candidates(&lattice.segment_path(best, range), &[], 2)
                            .into_iter()
                            .map(|candidate| candidate.surface)
                            .collect()
                    },
                    |entry| vec![entry.segments[index].1.clone()],
                ),
            );
        }
        result.candidates = lattice
            .candidates(&paths[0], &paths[..original_count], request.limit)
            .into_iter()
            .map(|candidate| candidate.surface)
            .collect();
        put_first(
            &mut result.candidates,
            learned.map_or_else(
                || {
                    lattice
                        .candidates(best, &[], 2)
                        .into_iter()
                        .map(|candidate| candidate.surface)
                        .collect()
                },
                |entry| vec![entry.surface.clone()],
            ),
        );
        if learned.is_some() {
            result.candidates.truncate(request.limit);
            if request.limit == 1 {
                for segment in &mut result.segments {
                    segment.candidates.truncate(request.limit);
                }
            }
        }
        return restore_segmented_whole(result, segmented_whole, request.limit);
    }
    let normal_context = has_user_nodes.then(|| {
        let context_request = ConversionRequest {
            reading: request.reading,
            char_offsets: request.char_offsets.clone(),
            forced_cuts: cuts.clone(),
            automatic_tail_start: None,
            limit: 1,
            automatic: false,
        };
        let context = Lattice::new(dictionary, &empty_user, &context_request);
        let best = context.nbest(1).remove(0);
        (context, best)
    });
    let (normal_lattice, normal_best) = normal_context
        .as_ref()
        .map_or((&lattice, best), |(context, best)| (context, best));
    let segments: Vec<Segment> =
        cuts.windows(2)
            .map(|range| {
                let reading = &request.reading[range[0]..range[1]];
                let normal_path = normal_lattice.segment_path(normal_best, range);
                let normal = normal_lattice.normal_segment_candidates(
                    &normal_path,
                    reading,
                    &empty_user,
                    request.limit,
                );
                let candidates = if has_user_nodes {
                    let contextual = lattice.segment_path(best, range);
                    let forms = if request.limit > 1
                        && lattice.nodes.iter().any(|node| {
                            node.is_user && node.start >= range[0] && node.end <= range[1]
                        }) {
                        let segment_request =
                            ConversionRequest::new(reading, Segmentation::Automatic, request.limit)
                                .expect("検証済みの読みの部分列");
                        Lattice::new(dictionary, user, &segment_request).user_candidates(
                            user,
                            lattice.user_form(&contextual),
                            &normal,
                            request.limit,
                        )
                    } else {
                        Vec::new()
                    };
                    select_candidates(
                        normal,
                        (!whole_user_reading).then_some(contextual.surface),
                        &user_surfaces(user, reading),
                        forms,
                        request.limit,
                    )
                } else {
                    normal
                        .into_iter()
                        .map(|candidate| candidate.surface)
                        .collect()
                };
                Segment {
                    reading: reading.to_owned(),
                    candidates,
                    emoji: if request.limit == 1 {
                        Vec::new()
                    } else {
                        dictionary.emoji(reading).map(str::to_owned).collect()
                    },
                }
            })
            .collect();
    let candidates = if whole_user_reading {
        segments[0].candidates.clone()
    } else {
        lattice
            .candidates(best, &paths, request.limit)
            .into_iter()
            .map(|candidate| candidate.surface)
            .collect()
    };
    restore_segmented_whole(
        Conversion {
            candidates,
            segments,
        },
        segmented_whole,
        request.limit,
    )
}

#[cfg(test)]
mod tests {
    use super::symbol_forms;

    #[test]
    fn symbol_forms_maps_all_32_ascii_symbols_and_their_full_width_forms() {
        let symbols: Vec<_> = ('!'..='~').filter(char::is_ascii_punctuation).collect();
        assert_eq!(symbols.len(), 32);
        for symbol in symbols {
            let expected = if symbol == '~' {
                '\u{301C}'
            } else {
                char::from_u32(u32::from(symbol) + 0xFEE0).unwrap()
            };
            let half_width = symbol.to_string();
            let full_width = expected.to_string();
            for reading in [&half_width, &full_width] {
                assert_eq!(
                    symbol_forms(reading),
                    Some((half_width.as_str(), full_width.as_str())),
                    "reading={reading}"
                );
            }
        }
    }

    #[test]
    fn symbol_forms_rejects_letters_digits_and_other_readings() {
        for symbol in "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz".chars() {
            assert_eq!(symbol_forms(&symbol.to_string()), None);
        }
        for reading in ["", " ", "\t", "\n", "\u{7f}", "あ", "!?", "Ａ", "１", "～"] {
            assert_eq!(symbol_forms(reading), None);
        }
    }
}
