"""Probe the real BTT catalog publisher across two writer passes before a fighter pass."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def item(source, start):
    at = source.index(start)
    depth = 0
    for end in range(source.index("{", at), len(source)):
        depth += (source[end] == "{") - (source[end] == "}")
        if not depth:
            return source[at:end + 1]
    raise ValueError(start)


def main():
    runtime = (ROOT / "src/runtime/features/btt.rs").read_text()
    model = (ROOT / "src/model/btt.rs").read_text()
    probe = r"""
use std::sync::atomic::{AtomicU32, Ordering};
struct Mutex<T>(std::sync::Mutex<T>);
impl<T> Mutex<T> {
    const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
    fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
}
#[path = SNAPSHOT]
mod snapshot;
use snapshot::Published;

const NONE: i32 = i32::MIN;
const HOT: usize = 5;
type Five = [Option<Hot>; HOT];
#[derive(Clone, Copy)]
struct Hot { id: Id, rules: u8 }
#[derive(Clone, Copy)]
struct Id(&'static str);
impl Id { fn as_str(self) -> &'static str { self.0 } }
struct Bank;
impl Bank { fn intern_layout(&mut self, layout: &btt::Layout) -> Option<u8> { Some(layout.1) } }
static RULES: Mutex<Bank> = Mutex::new(Bank);
#[derive(Default)]
struct CourseSweep {
    current_hot: [Option<u8>; HOT],
    previous_hot: [Option<u8>; HOT],
}
mod btt {
    use super::{Five, HOT, Hot, Id};
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    RECEIPT
    RECEIPT_IMPL
    pub struct Layout(pub &'static str, pub u8);
    pub fn five_with_rules(rows: &[(String, Layout)], hot: usize, mut rule_for: impl FnMut(&Layout) -> Option<u8>) -> Five {
        let mut out = [None; HOT];
        for (out, (id, layout)) in out.iter_mut().zip(rows.iter().take(hot)) {
            assert_eq!(id, layout.0);
            *out = rule_for(layout).map(|rules| Hot { id: Id(layout.0), rules });
        }
        out
    }
}

CATALOG_GLOBALS
CATALOG_CODE
PUBLISH
fn next_catalog(stage: i32) -> Option<(Five, btt::SaveReceipt)> {
    READ
}

fn files() -> (impl Fn() -> (String, btt::Layout), impl Fn() -> (String, btt::Layout)) {
    (|| ("layout-2".to_owned(), btt::Layout("layout-2", 2)),
     || ("layout-1".to_owned(), btt::Layout("layout-1", 1)))
}

fn partial_save_survives_later_catalog(sweep: &mut CourseSweep) {
    use btt::SaveReceipt::{Listed, Omitted, OmittedUnnamed};
    let (partial, used) = files();

    // Service the partial Save. Before the fighter can consume it, a later
    // distinct writer pass services a Use and moves that file up by recency.
    publish_hot_five(&[partial(), used()], 2, 10, Omitted, Some("layout-2"), sweep);
    publish_hot_five(&[used(), partial()], 2, 10, Listed, None, sweep);

    let (five, receipt) = next_catalog(10).expect("the latest catalog");
    assert_eq!(five.map(|slot| slot.map(|hot| hot.id.as_str())),
               [Some("layout-1"), Some("layout-2"), None, None, None], "the Use order is retained");
    assert_eq!(receipt, OmittedUnnamed, "the separate Use erased the partial Save, or the wrong layout took the warning");
    assert!(next_catalog(10).is_none(), "the warning is consumed once");
}

fn another_refresh_cannot_repeat_the_notice(sweep: &mut CourseSweep) {
    use btt::SaveReceipt::Listed;
    let (partial, used) = files();
    publish_hot_five(&[used(), partial()], 2, 10, Listed, None, sweep);
    assert_eq!(next_catalog(10).unwrap().1, Listed);
}

fn direct_receipt_stays_named_and_a_stage_change_retires_it(sweep: &mut CourseSweep) {
    use btt::SaveReceipt::{Listed, Omitted};
    let (partial, used) = files();
    publish_hot_five(&[partial(), used()], 2, 10, Omitted, Some("layout-2"), sweep);
    assert_eq!(next_catalog(10).unwrap().1, Omitted, "the original named case is preserved");
    publish_hot_five(&[partial(), used()], 2, 10, Omitted, Some("layout-2"), sweep);
    publish_hot_five(&[], 0, 11, Listed, None, sweep);
    assert_eq!(next_catalog(11).unwrap().1, Listed);
}

fn an_unread_partial_then_complete_save_warns_about_the_batch(sweep: &mut CourseSweep) {
    use btt::SaveReceipt::{BatchOmitted, Listed, Omitted, Saved};
    let (partial, used) = files();
    publish_hot_five(&[partial(), used()], 2, 10, Omitted, Some("layout-2"), sweep);
    publish_hot_five(&[used(), partial()], 2, 10, Saved, Some("layout-1"), sweep);
    assert_eq!(next_catalog(10).unwrap().1, BatchOmitted, "a new complete Save does not erase an outstanding omission");
    publish_hot_five(&[used(), partial()], 2, 10, Saved, Some("layout-1"), sweep);
    assert_eq!(next_catalog(10).unwrap().1, Saved, "an acknowledged omission is not inherited by a later Save");
    publish_hot_five(&[used(), partial()], 2, 10, Listed, None, sweep);
    assert_eq!(next_catalog(10).unwrap().1, Listed);
}

fn main() {
    let mut sweep = CourseSweep::default();
    partial_save_survives_later_catalog(&mut sweep);
    another_refresh_cannot_repeat_the_notice(&mut sweep);
    direct_receipt_stays_named_and_a_stage_change_retires_it(&mut sweep);
    an_unread_partial_then_complete_save_warns_about_the_batch(&mut sweep);
    EXTRA_ASSERTIONS
    println!("PASS: delayed partial Save, order, single delivery, direct name, stage isolation and later complete Save");
}

"""
    if "struct CatalogReceipt {" in runtime:
        catalog = "\n".join((
            "#[derive(Clone, Copy)]",
            item(runtime, "struct CatalogReceipt {"),
            item(runtime, "impl CatalogReceipt {"),
            item(runtime, "fn read_hot_five("),
        ))
        read = "    read_hot_five(stage)"
        extra = r'''
    use std::mem::size_of;
    assert_eq!(size_of::<(i32, Five, CatalogReceipt)>() - size_of::<(i32, Five, btt::SaveReceipt)>(), 16);
    assert_eq!(size_of::<Published<(i32, Five, CatalogReceipt)>>() -
               size_of::<Published<(i32, Five, btt::SaveReceipt)>>(), 32);
    let old = CatalogReceipt { catalog: u32::MAX - 1, ..CatalogReceipt::EMPTY };
    let save = old.publish(u32::MAX - 1, false, btt::SaveReceipt::Omitted);
    let refresh = save.publish(u32::MAX - 1, true, btt::SaveReceipt::Listed);
    assert_eq!(refresh.catalog, 0);
    assert_eq!(refresh.since(u32::MAX - 1), btt::SaveReceipt::OmittedUnnamed);
    assert_eq!(refresh.since(u32::MAX), btt::SaveReceipt::Listed);
    println!("PASS: snapshot serial wrap, 16 bytes per slot and 32 bytes total in the host fixture");
'''
    else:
        catalog = ""
        read = item(runtime, "if let Some((_, five, saved)) = RESULT.read_if_newer")
        read = read.replace("mode.adopt(five, saved);", "return Some((five, saved));") + "\n    None"
        extra = ""

    replace = {
        "CATALOG_CODE": catalog,
        "EXTRA_ASSERTIONS": extra,
        "CATALOG_GLOBALS": "\n".join(line for line in runtime.splitlines()
                                     if line.startswith(("static RESULT:", "static SEEN:"))),
        "PUBLISH": item(runtime, "fn publish_hot_five("),
        "READ": read,
        "RECEIPT": item(model, "pub enum SaveReceipt"),
        "RECEIPT_IMPL": item(model, "impl SaveReceipt {"),
    }
    path = ROOT / "crates/hos-lock/src/snapshot.rs"
    probe = probe.replace("SNAPSHOT", json.dumps(str(path)))
    probe = "\n".join(replace.get(line.strip(), line) for line in probe.splitlines())
    with tempfile.TemporaryDirectory() as folder:
        src = Path(folder) / "probe.rs"
        binary = Path(folder) / "probe"
        src.write_text(probe)
        subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2021", "-Awarnings", "--cfg", 'target_os="switch"',
                        "-Aexplicit_builtin_cfgs_in_flags", src, "-o", binary], check=True)
        subprocess.run([binary], check=True)


if __name__ == "__main__":
    main()

