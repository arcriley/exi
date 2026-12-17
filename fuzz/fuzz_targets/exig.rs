//! `.exig` files: any bytes load or fail cleanly, and what loads saves
//! and loads again to the same digest.
#![no_main]

use exi::grammar::GrammarSet;
use exi::strings::{GlobalConfig, GlobalStrings};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(set) = GrammarSet::from_exig(data) else { return };
    let saved = set.to_exig().unwrap();
    let again = GrammarSet::from_exig(&saved).unwrap();
    assert_eq!(set.digest().unwrap(), again.digest().unwrap());
    assert_eq!(saved, again.to_exig().unwrap(), "saving is not stable");
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    set.attach(&strings).unwrap();
});
