//! The install line's worst-case length, as a constant computed from the tables it reports (lead ruling 2026-11-02, after the line
//! was cut twice by fixed buffers that the next package's rows outgrew: 2,048 B, then 8,192 B).
//!
//! The runtime renders the line once, on the boot thread and outside every hook scope, into a buffer of exactly
//! [`INSTALL_LINE_CAPACITY`] bytes taken from the boot heap and freed after the write (`model::install_line::render_into`: a fixed
//! sink that never grows the buffer; `heap_allocations` counts hook scopes only, so it stays 0). That satisfies the playbook's
//! "fixed buffers" and "no heap in hooks", and nothing of it stays resident after boot: a static buffer or a thread stack of this
//! size (about 110 KB, most of it the seam lists' worst case) would. A line that would not fit ends `result=line_overflow`; the
//! test below renders the worst case and fails before that can happen.
//!
//! Every bound is a sum over the rows as they are: a new site or seam row grows the constant by itself.

use crate::engine::seams::native_seams::{self, report};
use crate::model::install_line::OVERFLOW_TAIL;
use crate::model::sites::{self, Site};
use crate::model::{sites_pkg3, sites_pkg4, sites_pkg6, sites_u4, sites_ui};

/// The feature reports the boot writes, at most (`runtime::boot`, its `features` array: a compile-time check there).
pub const MAX_FEATURE_REPORTS: usize = 38;
/// The longest feature name in a report.
pub const MAX_FEATURE_NAME: usize = 32;
/// The longest `reason=` value a feature report names (a provider's state, or `site:<row>`).
pub const MAX_REASON: usize = 128;
/// The longest label the seam installer lists as asked for but missing, and how many it lists (`seam_install::MAX_MISSING`).
pub const MAX_MISSING_LABEL: usize = 128;
pub const MISSING_SHOWN: usize = 8;
/// The longest outcome word of a site (`GuardOutcome::code`: `occupied`) and of a write (`Written::word`: `restored`).
const MAX_FOUND_WORD: usize = 8;
const MAX_WRITTEN_WORD: usize = 8;
/// The longest stand-in form word of the hook-sharing drill (its only reader, `drill_fields`, is compiled with `seam-drill`).
#[cfg(feature = "seam-drill")]
const MAX_DRILL_FORM: usize = 16;

/// The fields every line has, at their longest: tick (20 digits), ` plugin=training_rooms/` and the version (32), ` game=` and the
/// display version (16 bytes, one character each), ` build=` and a build id of up to 64 bytes in hex, ` developer=off reason=` and
/// its reason (32), ` settings: input_delay=255 lra_reset=off stage_hazards=off`, ` migration=` and its 96-byte value, ` result=`
/// with an unsupported game's `reason=`, ` heap_allocations=` and 20 digits, the seams' leading space, ` main_image=` with four
/// 64-bit hex addresses (99): 689, rounded up.
pub const FIXED_FIELDS: usize = 1024;

const fn site_fields(tables: &[&[Site]]) -> usize {
    let mut total = 0;
    let mut t = 0;
    while t < tables.len() {
        let rows = tables[t];
        let mut i = 0;
        while i < rows.len() {
            // ` <name>=<found>/<written>`
            total += 1 + rows[i].name.len() + 1 + MAX_FOUND_WORD + 1 + MAX_WRITTEN_WORD;
            i += 1;
        }
        t += 1;
    }
    total
}

const fn longest_name(tables: &[&[Site]]) -> usize {
    let mut longest = 0;
    let mut t = 0;
    while t < tables.len() {
        let rows = tables[t];
        let mut i = 0;
        while i < rows.len() {
            if rows[i].name.len() > longest {
                longest = rows[i].name.len();
            }
            i += 1;
        }
        t += 1;
    }
    longest
}

/// Every table whose rows the line reports, once each (base/packages, UI, Hitbox, Developer, Tech and Mash).
const TABLES: [&[Site]; 10] =
    [&sites::SITES, &sites_pkg3::STATE_SITES, &sites_pkg4::SITES, &sites_ui::UI_SITES, &sites_u4::SITES, &sites_pkg6::SITES, &crate::model::sites_hitbox::SITES, &crate::model::developer_debug::SITES, &crate::model::sites_tech_launch::SITES, &crate::model::sites_mashout::SITES];

/// The site fields at their longest.
pub const SITE_FIELDS: usize = site_fields(&TABLES);

const fn max(a: usize, b: usize) -> usize {
    if a > b {
        a
    } else {
        b
    }
}

/// The feature reports at their longest: ` <feature>=not_installed reason=<reason or site:<row>>`.
pub const FEATURE_FIELDS: usize = MAX_FEATURE_REPORTS * (1 + MAX_FEATURE_NAME + "=not_installed".len() + " reason=".len() + max(MAX_REASON, "site:".len() + longest_name(&TABLES)));

/// The two flagged lists may both contain this row. The other and external lists
/// depend on its single outcome code, so a row can contribute to at most one of them.
const fn seam_row_bytes(label_bytes: usize, code: u8) -> usize {
    let plain = label_bytes + 1; // One separator per row, including the first row.
    let coded = plain + 1 + report::code_name(code).len();
    let extra = if report::other_with_code(code) {
        coded
    } else if report::listed_as_other(code) || code == report::EXTERNAL {
        plain
    } else {
        0
    };
    2 * coded + extra
}

const fn longest_seam_code(label_bytes: usize) -> u8 {
    let mut longest = 0;
    let mut code = 1;
    while code <= report::CODE_MASK {
        if seam_row_bytes(label_bytes, code) > seam_row_bytes(label_bytes, longest) {
            longest = code;
        }
        code += 1;
    }
    longest
}

const fn seam_fields() -> usize {
    let rows = &native_seams::SITES;
    let mut lists = 0;
    let mut i = 0;
    while i < rows.len() {
        let label_bytes = rows[i].label.len();
        lists += seam_row_bytes(label_bytes, longest_seam_code(label_bytes));
        i += 1;
    }
    let missing = MISSING_SHOWN * (MAX_MISSING_LABEL + 1) + ",...".len();
    let words = "seams= seams_stock= seams_other=[] seams_skipped=[] seams_shadow_diff=[] seams_missing=[] seams_external=[] seams_unchecked= seams_images_unchecked=".len() + 4 * 5;
    lists + missing + words
}

pub const SEAM_FIELDS: usize = seam_fields();

/// The hook-sharing drill's fields (diag feature `seam-drill`): ` foreign=<mode>`, ` <row>=<form>/<code>:skipped` per drill row
/// and ` standin_refused=[<site>,…]`.
#[cfg(feature = "seam-drill")]
const fn drill_fields() -> usize {
    let sites = &native_seams::drill::SITES;
    let mut total = " foreign=far,after".len() + " standin_refused=[]".len();
    let mut i = 0;
    while i < sites.len() {
        total += sites[i].0.len() + 1;
        let rows = sites[i].1;
        let mut j = 0;
        while j < rows.len() {
            total += 1 + rows[j].len() + 1 + MAX_DRILL_FORM + 1 + report::code_name(report::OUT_OF_REGION).len() + ":skipped".len();
            j += 1;
        }
        i += 1;
    }
    total
}

#[cfg(feature = "seam-drill")]
pub const DRILL_FIELDS: usize = drill_fields();
#[cfg(not(feature = "seam-drill"))]
pub const DRILL_FIELDS: usize = 0;

/// The install line's buffer size: every part at its longest, plus the overflow ending's reserve.
pub const INSTALL_LINE_CAPACITY: usize = FIXED_FIELDS + SITE_FIELDS + FEATURE_FIELDS + SEAM_FIELDS + DRILL_FIELDS + OVERFLOW_TAIL;

#[cfg(test)]
mod tests {
    lib_unit_tests! {
    use super::*;
    use crate::model::guard::GuardOutcome;
    use crate::model::install_line::{render_into, DeveloperReport, Extra, FeatureReport, InstallLine, SettingsReport, SiteReport, Written};
    use crate::model::version::Verdict;
    use core::fmt;

    /// Render the most expensive single outcome for each row with both flags set.
    struct WorstSeams;

    impl fmt::Display for WorstSeams {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let list = |f: &mut fmt::Formatter<'_>, keep: fn(u8) -> bool, with_code: fn(u8) -> bool| -> fmt::Result {
                f.write_str("[")?;
                let mut first = true;
                for row in &native_seams::SITES {
                    let code = longest_seam_code(row.label.len());
                    if !keep(code) {
                        continue;
                    }
                    if !first {
                        f.write_str(",")?;
                    }
                    first = false;
                    f.write_str(row.label)?;
                    if with_code(code) {
                        write!(f, ":{}", report::code_name(code))?;
                    }
                }
                f.write_str("]")
            };
            write!(f, "seams=99999 seams_stock=99999 seams_other=")?;
            list(f, report::listed_as_other, report::other_with_code)?;
            f.write_str(" seams_skipped=")?;
            list(f, |_| true, |_| true)?;
            f.write_str(" seams_shadow_diff=")?;
            list(f, |_| true, |_| true)?;
            f.write_str(" seams_missing=[")?;
            for i in 0..MISSING_SHOWN {
                if i > 0 {
                    f.write_str(",")?;
                }
                f.write_str(&"m".repeat(MAX_MISSING_LABEL))?;
            }
            f.write_str(",...] seams_external=")?;
            list(f, |code| code == report::EXTERNAL, |_| false)?;
            write!(f, " seams_unchecked=99999 seams_images_unchecked=99999")
        }
    }

    /// The longest line the boot can write: every row of every table with the longest outcome words, the most feature reports
    /// with the longest names and reasons, the seam fields at their longest, every fixed field at its longest. It fits the buffer
    /// with the reserve to spare, ends with its result and allocation count, and the buffer was not reallocated.
    fn the_worst_case_line_fits_the_capacity_and_the_buffer_never_grows() {
        let reports: Vec<SiteReport> = TABLES
            .iter()
            .flat_map(|table| table.iter())
            .map(|site| SiteReport { site: site.name, found: GuardOutcome::HookedByOther { at: 0, usable: false }, written: Written::Restored })
            .collect();
        let name = "f".repeat(MAX_FEATURE_NAME);
        let reason = "r".repeat(MAX_REASON);
        let (name, reason): (&'static str, &'static str) = (Box::leak(name.into_boxed_str()), Box::leak(reason.into_boxed_str()));
        let features: Vec<FeatureReport> =
            (0..MAX_FEATURE_REPORTS).map(|_| FeatureReport { feature: name, installed: false, reason: Some(reason), site: None }).collect();
        let migration = "m".repeat(96);
        let seams = WorstSeams;
        let line = InstallLine {
            tick: u64::MAX,
            version: "0.1.0-a-long-pre-release-tag-xx",
            display: &[b'9'; 16],
            build_id: Some(&[0xff; 64]),
            verdict: Verdict::Supported,
            sites: &reports,
            features: &features,
            seams: Some(Extra(&seams)),
            developer: Some(DeveloperReport { on: false, reason: "duplicate_key" }),
            settings: Some(SettingsReport { input_delay: 255, lra_reset: false, stage_hazards: false }),
            migration: Some(&migration),
            main_image: Some((usize::MAX, Some(crate::model::main_image::Bounds { bss_start: usize::MAX, bss_end: usize::MAX, end: usize::MAX }))),
            heap_allocations: Some(u64::MAX),
        };
        let mut buffer = vec![0u8; INSTALL_LINE_CAPACITY];
        let (pointer, capacity) = (buffer.as_ptr(), buffer.capacity());
        let (text, overflow) = render_into(&mut buffer, &line);
        let length = text.len();
        assert!(!overflow, "the worst case ({length} B) overflowed {INSTALL_LINE_CAPACITY} B");
        assert!(length + OVERFLOW_TAIL <= INSTALL_LINE_CAPACITY);
        assert!(text.ends_with(" result=installed heap_allocations=18446744073709551615"));
        assert_eq!(text, line.to_string());
        assert_eq!((buffer.as_ptr(), buffer.capacity(), buffer.len()), (pointer, capacity, INSTALL_LINE_CAPACITY), "the sink reallocated");
    }

    /// The constants the bound assumes hold for every row and every word the line writes.
    fn the_bounds_cover_every_word() {
        for outcome in [
            GuardOutcome::Stock,
            GuardOutcome::HookedByOther { at: 0, usable: true },
            GuardOutcome::HookedByOther { at: 0, usable: false },
            GuardOutcome::Shared,
            GuardOutcome::Foreign { first_diff: 0 },
        ] {
            assert!(outcome.code().len() <= MAX_FOUND_WORD);
        }
        for written in [Written::Near, Written::Far, Written::Skipped, Written::Restored, Written::Checked] {
            assert!(written.word().len() <= MAX_WRITTEN_WORD);
        }
        for bits in 0..=u8::MAX {
            assert!(report::code_name(bits).len() <= report::code_name(report::OUT_OF_REGION).len());
        }
        for feature in [
            sites::Feature::Training,
            sites::Feature::CpuShieldDamage,
            sites::Feature::NroLoad,
            sites::Feature::NamedMacros,
            sites::Feature::InputDisplay,
            sites::Feature::UiTexture,
        ] {
            assert!(feature.name().len() <= MAX_FEATURE_NAME);
        }
    }


    /// rc.9 coverage. The capacity's parts are compile-time sums over the site tables. Recomputed at run time and against a plain
    /// walk of the same tables, they are the constants: every reported row is counted once, at its longest.
    fn the_capacity_parts_are_the_table_rows_at_their_longest() {
        let rows = || TABLES.iter().flat_map(|table| table.iter());
        let walked: usize = rows().map(|site| 1 + site.name.len() + 1 + MAX_FOUND_WORD + 1 + MAX_WRITTEN_WORD).sum();
        assert_eq!(site_fields(&TABLES), walked);
        assert_eq!(SITE_FIELDS, walked);
        let longest = rows().map(|site| site.name.len()).max().unwrap();
        assert_eq!(longest_name(&TABLES), longest);
        assert_eq!((max(1, 2), max(2, 1), max(3, 3)), (2, 2, 3));
        let per_report = 1 + MAX_FEATURE_NAME + "=not_installed".len() + " reason=".len() + max(MAX_REASON, "site:".len() + longest);
        assert_eq!(FEATURE_FIELDS, MAX_FEATURE_REPORTS * per_report);
        let words = "seams= seams_stock= seams_other=[] seams_skipped=[] seams_shadow_diff=[] seams_missing=[] seams_external=[] seams_unchecked= seams_images_unchecked=";
        let lists: usize = native_seams::SITES.iter().map(|row| {
            let bytes = row.label.len();
            (0..=report::CODE_MASK).map(|code| seam_row_bytes(bytes, code)).max().unwrap()
        }).sum();
        assert_eq!(seam_fields(), lists + MISSING_SHOWN * (MAX_MISSING_LABEL + 1) + ",...".len() + words.len() + 4 * 5);
        assert_eq!(SEAM_FIELDS, seam_fields());
        assert_eq!(INSTALL_LINE_CAPACITY, FIXED_FIELDS + SITE_FIELDS + FEATURE_FIELDS + SEAM_FIELDS + DRILL_FIELDS + OVERFLOW_TAIL);
        for site in &crate::model::sites_mashout::SITES {
            assert_eq!(rows().filter(|row| row.name == site.name).count(), 1, "Mash report must be counted once");
        }
    }

    /// rc.9: this module's cases in one table. Each case runs on its own thread, as the test harness ran it.
    #[test]
    fn case_table() {
        crate::test_table::run(&[
            ("the_worst_case_line_fits_the_capacity_and_the_buffer_never_grows", the_worst_case_line_fits_the_capacity_and_the_buffer_never_grows as fn()),
            ("the_bounds_cover_every_word", the_bounds_cover_every_word as fn()),
            ("the_capacity_parts_are_the_table_rows_at_their_longest", the_capacity_parts_are_the_table_rows_at_their_longest as fn()),
        ]);
    }
    }
}
