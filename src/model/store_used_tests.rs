lib_unit_tests! {
use super::*;
use crate::engine::{library::LoopCount, parry_practice::Practice};

#[test]
fn used_store_stamps_lists_renames_and_skips_for_parry_records() {
    let root = crate::test_scratch::Scratch::new("used-parry");
    let store = Store::<Practice>::new(root.join("parry"));
    assert_eq!(used_all(&store), (vec![], 0));
    let mut ids = Vec::new();
    for n in 1..=7 {
        let file = Practice { schema_version: 1, name: format!("Practice {n}"), macro_id: "macro".into(),
            loop_count: LoopCount::Infinite, set: 1, used: 0 };
        ids.push(used_write(&store, &used_all(&store).0, None, file).unwrap());
    }
    let (files, skipped) = used_all(&store);
    assert_eq!(skipped, 0);
    let (ordered, hot) = used_listed(&files);
    assert_eq!(hot, 5);
    assert_eq!(ordered.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(),
        [ids[6].as_str(), ids[5].as_str(), ids[4].as_str(), ids[3].as_str(), ids[2].as_str(), ids[0].as_str(), ids[1].as_str()]);
    used_use(&store, &files, &ids[0], Some("  Renamed  ")).unwrap();
    let changed = store.load(&ids[0]).unwrap();
    assert_eq!((changed.name.as_str(), changed.used), ("Renamed", 8));
    let (files, _) = used_all(&store);
    used_write(&store, &files, Some(&ids[1]), changed).unwrap();
    assert_eq!(store.load(&ids[1]).unwrap().used, 9);
    std::fs::write(store.dir().join("bad.json"), b"{").unwrap();
    assert_eq!(used_all(&store).1, 1);
}
}
