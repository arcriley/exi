//! XSD documents: any bytes compile or fail cleanly, and what compiles
//! survives the `.exig` round trip.
#![no_main]

use exi::grammar::GrammarSet;
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xsd::XsdCompiler;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(set) = XsdCompiler::new().document("main.xsd", data).compile("main.xsd")
    else {
        return;
    };
    let again = GrammarSet::from_exig(&set.to_exig().unwrap()).unwrap();
    assert_eq!(set.digest().unwrap(), again.digest().unwrap());
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    set.attach(&strings).unwrap();
});
