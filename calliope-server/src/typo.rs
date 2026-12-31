use calliope_convert::{MAX_READING_SCALARS, best_cost};
use calliope_dict::{Dictionary, user_dict::UserDictionary};
use serde_json::Value;

// 開発用の194文で決め、別の118文で確かめた。
const MIN_LENGTH: usize = 4;
const MIN_COST_PER_CHAR: i64 = 1200;
// 意味を変える補正のコスト差に余裕を持たせ、よく使う動詞の1,320文で誤補正0件を確認。
const SWAP_PENALTY: i64 = 3500;
const OTHER_PENALTY: i64 = 5500;
const MAX_ALTERNATIVES: usize = 1500;

pub(super) struct Alternatives<'a> {
    swaps: Vec<&'a str>,
    others: Vec<&'a str>,
}

impl<'a> Alternatives<'a> {
    pub(super) fn parse(value: &'a Value) -> Result<Self, ()> {
        let value = value.as_object().ok_or(())?;
        let swaps = value.get("swaps").and_then(Value::as_array).ok_or(())?;
        let others = value.get("others").and_then(Value::as_array).ok_or(())?;
        if swaps.len() + others.len() > MAX_ALTERNATIVES {
            return Err(());
        }
        let readings = |values: &'a [Value]| {
            values
                .iter()
                .map(|value| {
                    let reading = value.as_str().ok_or(())?;
                    if !(1..=MAX_READING_SCALARS).contains(&reading.chars().count()) {
                        return Err(());
                    }
                    Ok(reading)
                })
                .collect::<Result<Vec<_>, ()>>()
        };
        Ok(Self {
            swaps: readings(swaps)?,
            others: readings(others)?,
        })
    }
}

pub(super) fn choose<'a>(
    dictionary: &Dictionary,
    user: &UserDictionary,
    reading: &str,
    alternatives: &Alternatives<'a>,
) -> Option<&'a str> {
    let length = reading.chars().count();
    // 全文の登録語は、最安経路で使われなくても変換候補の先頭へ置かれる。
    if length < MIN_LENGTH
        || user.lookup(reading).next().is_some()
        || (alternatives.swaps.is_empty() && alternatives.others.is_empty())
    {
        return None;
    }
    let has_ascii = reading
        .chars()
        .any(|character| character.is_ascii_alphabetic());
    let original_cost = if has_ascii {
        None
    } else {
        let best = best_cost(dictionary, user, reading).expect("検証済みの読み");
        if best.uses_user || best.cost / (length as i64) < MIN_COST_PER_CHAR {
            return None;
        }
        Some(best.cost)
    };
    let (selected, cost) = alternatives
        .swaps
        .iter()
        .map(|&reading| (reading, SWAP_PENALTY))
        .chain(
            alternatives
                .others
                .iter()
                .map(|&reading| (reading, OTHER_PENALTY)),
        )
        .map(|(reading, penalty)| {
            let cost = best_cost(dictionary, user, reading)
                .expect("検証済みの読み")
                .cost;
            (reading, cost + if has_ascii { 0 } else { penalty })
        })
        .min_by_key(|&(_, cost)| cost)?;
    (original_cost.is_none_or(|original| cost < original) && selected != reading)
        .then_some(selected)
}
