//! Compiles Switch crates with matching Rust metadata and readable source paths.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const TARGET: &str = "aarch64-skyline-switch.json";

fn values<'a>(args: &'a [OsString], name: &'a str) -> impl Iterator<Item = &'a str> {
    args.iter().enumerate().filter_map(move |(i, arg)| {
        if arg == name {
            let value = args.get(i + 1).and_then(|value| value.to_str());
            Some(value.expect("missing UTF-8 rustc option value"))
        } else {
            arg.to_str()?.strip_prefix(name)?.strip_prefix('=')
        }
    })
}

fn source_location(file: &str, args: &[OsString]) -> String {
    let from = Path::new(file);
    let mapped = args
        .iter()
        .rev()
        .filter_map(|arg| arg.to_str()?.strip_prefix("--remap-path-prefix="))
        .filter_map(|rule| rule.rsplit_once('='))
        .find_map(|(prefix, to)| Some(Path::new(to).join(from.strip_prefix(prefix).ok()?)))
        .unwrap_or_else(|| from.to_path_buf());
    mapped
        .to_str()
        .expect("UTF-8 source location")
        .replace('\\', "/")
}

fn metadata(args: &[OsString], version: &str) -> (String, String) {
    let name = values(args, "--crate-name")
        .next()
        .expect("target crate name");
    let source = args
        .iter()
        .filter_map(|arg| arg.to_str())
        .find(|arg| !arg.starts_with('-') && arg.ends_with(".rs"))
        .expect("target crate source");
    let source = source_location(source, args);
    assert!(
        !source.contains(':')
            && !source.starts_with("//")
            && (!source.starts_with('/')
                || source.starts_with("/rustc/")
                || source.starts_with("/cargo/build-dir/")),
        "target crate source has no portable identity: {source}"
    );
    let mut identity = vec![
        "trainingrooms-switch-v1",
        TARGET,
        name,
        version,
        source.trim_start_matches("./"),
    ];
    for option in ["--edition", "--crate-type", "--cfg"] {
        identity.push(option);
        let mut settings: Vec<_> = values(args, option).collect();
        settings.sort_unstable();
        identity.extend(settings);
    }
    let mut hash = 0xcbf29ce484222325_u64;
    for part in &identity {
        for byte in part.bytes().chain([0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    (format!("{hash:016x}"), identity.join("\t"))
}

fn target_link(args: &[OsString]) -> Option<usize> {
    let option_strings = args.iter().filter_map(|arg| arg.to_str());
    if !values(args, "--target")
        .any(|arg| arg.rsplit(['/', '\\']).next() == Some(TARGET))
        || option_strings
            .clone()
            .any(|arg| arg == "--print" || arg.starts_with("--print="))
    {
        return None;
    }
    let (index, emit) = args
        .iter()
        .enumerate()
        .find_map(|(index, arg)| Some((index, arg.to_str()?.strip_prefix("--emit=")?)))
        .expect("unsupported Switch rustc arguments: expected --emit=<outputs>");
    emit.split(',').any(|kind| kind == "link").then_some(index)
}

fn set_metadata(args: &mut [OsString], version: &str) -> (String, String) {
    let mut indices = args.windows(2).enumerate().filter_map(|(index, pair)| {
        (pair[0] == "-C"
            && pair[1]
                .to_str()
                .is_some_and(|arg| arg.starts_with("metadata=")))
        .then_some(index + 1)
    });
    // restriction: switch-build-identity
    let index = indices.next().expect("target compile requires -C metadata");
    assert!(indices.next().is_none(), "multiple -C metadata flags");
    let (id, identity) = metadata(args, version);
    args[index] = format!("metadata={id}").into();
    (id, identity)
}

fn probe_args(args: &[OsString], emit: usize, output: &Path) -> Vec<OsString> {
    let mut probe = args.to_vec();
    probe[emit] = format!("--emit=dep-info={}", output.display()).into();
    probe
}

fn with_remaps(mut args: Vec<OsString>, response: &Path) -> Vec<OsString> {
    args.push(format!("@{}", response.display()).into());
    args
}

fn exact_remaps(deps: &str, args: &[OsString], output: &Path) -> io::Result<()> {
    let mut response = fs::File::create_new(output)?;
    // Rustc's standalone dependency rules preserve the source map's native spelling.
    for file in deps.lines().filter_map(|line| line.strip_suffix(':')) {
        let file = file.replace("\\ ", " ");
        let mapped = source_location(&file, args);
        if cfg!(windows) && (file.contains('\\') || mapped != file) {
            writeln!(response, "--remap-path-prefix={file}={mapped}")?;
        }
    }
    Ok(())
}

struct ProbeFiles {
    deps: PathBuf,
    remaps: PathBuf,
}

impl Drop for ProbeFiles {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.deps);
        let _ = fs::remove_file(&self.remaps);
    }
}

fn audit(id: &str, identity: &str, probe_ms: u128) -> io::Result<()> {
    let Some(directory) = env::var_os("TR_SWITCH_AUDIT") else {
        return Ok(());
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock");
    let path =
        PathBuf::from(directory).join(format!("{}-{}.txt", std::process::id(), stamp.as_nanos()));
    writeln!(fs::File::create_new(path)?, "{id}\t{probe_ms}\t{identity}")
}

fn run(compiler: &OsStr, mut args: Vec<OsString>) -> io::Result<i32> {
    let Some(emit) = target_link(&args) else {
        // Compiler queries and host crates use the unmodified Cargo arguments.
        return Ok(Command::new(compiler)
            .args(args)
            .status()?
            .code()
            .unwrap_or(1));
    };
    let version = env::var("CARGO_PKG_VERSION").expect("target crate package version");
    let (id, identity) = set_metadata(&mut args, &version);
    let mut probe_ms = 0;
    let status = if cfg!(windows) {
        let scratch = env::temp_dir().join(format!("tr-switch-rustc-{}", std::process::id()));
        let files = ProbeFiles {
            deps: scratch.with_extension("d"),
            remaps: scratch.with_extension("rsp"),
        };
        let started = Instant::now();
        let probe = Command::new(compiler)
            .args(probe_args(&args, emit, &files.deps))
            .output()?;
        probe_ms = started.elapsed().as_millis();
        if !probe.status.success() {
            io::stdout().write_all(&probe.stdout)?;
            io::stderr().write_all(&probe.stderr)?;
            return Ok(probe.status.code().unwrap_or(1));
        }
        exact_remaps(&fs::read_to_string(&files.deps)?, &args, &files.remaps)?;
        Command::new(compiler)
            .args(with_remaps(args, &files.remaps))
            .status()?
    } else {
        Command::new(compiler).args(args).status()?
    };
    if status.success() {
        audit(&id, &identity, probe_ms)?;
    }
    Ok(status.code().unwrap_or(1))
}

fn main() -> io::Result<()> {
    let mut command = env::args_os().skip(1);
    let compiler = command.next().expect("Cargo did not supply a compiler");
    if compiler == "--trainingrooms-switch-wrapper" && command.len() == 0 {
        io::stdout().write_all(b"trainingrooms-switch-wrapper\n")?;
        return Ok(());
    }

    let status = run(&compiler, command.collect())?;
    std::process::exit(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invocation(root: &str) -> Vec<OsString> {
        [
            "--crate-name",
            "sample",
            "--edition",
            "2024",
            "src/lib.rs",
            "--cfg",
            "skyline_std_v3",
            "--cfg",
            "feature=\"some-feature\"",
            "--crate-type",
            "rlib",
            "--emit=dep-info,metadata,link",
            "-C",
            "metadata=0123456789abcdef",
            "-C",
            "extra-filename=-0123456789abcdef",
            "--target",
            &format!("{root}/{TARGET}"),
            "--out-dir",
            &format!("{root}/path with spaces"),
            "--extern",
            &format!("core={root}/libcore.rlib"),
            "--remap-path-prefix=/source=.",
            "-Z",
            "unstable-options",
        ]
        .into_iter()
        .map(OsString::from)
        .collect()
    }

    #[test]
    fn cargo_joined_edition_is_part_of_the_unit_identity() {
        let separate = invocation("/path with spaces/build=1");
        let mut joined = separate.clone();
        joined.splice(2..4, [OsString::from("--edition=2024")]);
        assert_eq!(metadata(&separate, "1.0.0"), metadata(&joined, "1.0.0"));
        joined[2] = "--edition=2021".into();
        assert_ne!(metadata(&separate, "1.0.0").0, metadata(&joined, "1.0.0").0);
    }

    #[test]
    fn metadata_does_not_hash_machine_paths_or_cargo_output_names() {
        let linux = invocation("/home/build");
        assert_eq!(metadata(&linux, "1.0.0").0, "db27d769b9852d64");
        let windows = invocation("C:\\Users\\build");
        assert_eq!(metadata(&linux, "1.0.0"), metadata(&windows, "1.0.0"));
        assert_ne!(metadata(&linux, "1.0.0"), metadata(&linux, "1.0.1"));
        let mut another_feature = windows;
        another_feature[8] = "feature=\"other-feature\"".into();
        assert_ne!(
            metadata(&linux, "1.0.0"),
            metadata(&another_feature, "1.0.0")
        );
    }

    #[test]
    fn compiler_arguments_keep_spelling_values_and_order() {
        let cargo = invocation("/home/build");
        let mut target = cargo.clone();
        let emit = target_link(&cargo).unwrap();
        set_metadata(&mut target, "1.0.0");
        let mut expected = cargo;
        expected[13] = format!("metadata={}", metadata(&expected, "1.0.0").0).into();
        assert_eq!(target, expected);

        let mut probe = expected.clone();
        probe[emit] = "--emit=dep-info=source files.d".into();
        assert_eq!(
            probe_args(&target, emit, Path::new("source files.d")),
            probe
        );
        expected.push("@source remaps.rsp".into());
        assert_eq!(
            with_remaps(target, Path::new("source remaps.rsp")),
            expected
        );
    }

    #[test]
    fn version_queries_host_crates_and_target_checks_are_not_linked_by_the_wrapper() {
        assert_eq!(target_link(&["-vV".into()]), None);
        let mut args = invocation("/home/build");
        args[17] = "x86_64-unknown-linux-gnu".into();
        assert_eq!(target_link(&args), None);
        args[17] = TARGET.into();
        args[11] = "--emit=dep-info,metadata".into();
        assert_eq!(target_link(&args), None);
    }
}
