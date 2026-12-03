// English stock costume names that differ from the fighter's first costume.
// SSBU 13.0.5 ui_chara_db.prc n00_index..n07_index joins the English region-2
// msg_name.msbt nam_chr1 keys. Native HUD localization remains in the game.
pub(crate) fn stock_costume_name(kind: u32, costume: u8) -> Option<&'static str> {
    match (kind, costume) {
        (0x2b, 4..=7) => Some("Alph"),
        (0x3a, 1..=7) => {
            const KOOPALINGS: [&str; 7] = ["Larry", "Roy", "Wendy", "Iggy", "Morton", "Lemmy", "Ludwig"];
            Some(KOOPALINGS[usize::from(costume - 1)])
        }
        (0x58, 1 | 3 | 5) => Some("Alex"),
        (0x58, 6) => Some("Zombie"),
        (0x58, 7) => Some("Enderman"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    lib_unit_tests! {
        use super::*;

        #[test]
        fn stock_names_follow_costumes_and_leave_identical_names_to_the_picker() {
            let names = |kind| std::array::from_fn(|costume| stock_costume_name(kind, costume as u8));
            assert_eq!(names(0x2b), [None, None, None, None, Some("Alph"), Some("Alph"), Some("Alph"), Some("Alph")]);
            assert_eq!(names(0x3a), [None, Some("Larry"), Some("Roy"), Some("Wendy"), Some("Iggy"), Some("Morton"), Some("Lemmy"), Some("Ludwig")]);
            assert_eq!(names(0x58), [None, Some("Alex"), None, Some("Alex"), None, Some("Alex"), Some("Zombie"), Some("Enderman")]);
            assert_eq!(names(0x56), [None; 8]);
            assert_eq!(stock_costume_name(0x3a, 8), None);
            assert_eq!(stock_costume_name(0xff, 4), None);
        }
    }
}
