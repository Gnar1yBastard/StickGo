//! A bare name starting with "-". Alone in its binary, because it changes the
//! working directory of the whole process.

mod common;

use common::{passes, Dir};
use sticker_core::OutputKind::VideoEmoji;

#[test]
fn leading_dash() {
    let dir = Dir::new();
    let webm = dir.webm("v.webm", "100x100", "30", 5);
    std::fs::copy(webm, dir.0.join("-y стикер 50%.webm")).unwrap();
    std::env::set_current_dir(&dir.0).unwrap();
    passes("-y стикер 50%.webm".as_ref(), VideoEmoji);
}
