pub mod assertions;

use calliope_dict::Dictionary;

pub fn real_dictionary() -> Dictionary {
    let path = std::env::var_os("CALLIOPE_DICTIONARY_PATH")
        .expect("CALLIOPE_DICTIONARY_PATHが未設定です。make testで実行してください。");
    Dictionary::load(path).unwrap()
}
