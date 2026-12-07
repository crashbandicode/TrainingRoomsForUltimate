//! Native Windows release wrapper for the pinned Skyline compiler.
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};

fn option<'a>(args: &'a [OsString], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .and_then(|pair| pair[1].to_str())
}

fn release_metadata(args: &[OsString]) -> String {
    let name = option(args, "--crate-name").expect("target crate name");
    let source = args
        .iter()
        .filter_map(|arg| arg.to_str())
        .find(|arg| !arg.starts_with('-') && arg.ends_with(".rs"))
        .expect("target crate source")
        .replace('\\', "/");
    let mut parts: Vec<_> = source.rsplit('/').take(3).collect();
    parts.reverse();
    let source = parts.join("/");
    let mut features: Vec<_> = args
        .iter()
        .filter_map(|arg| arg.to_str())
        .filter(|arg| arg.starts_with("feature=\""))
        .collect();
    features.sort_unstable();
    let key = format!("{name}\t{source}\t{}", features.join(","));
    let recipe = fs::read_to_string(
        env::var_os("TR_NATIVE_RELEASE_UNITS").expect("target crate metadata recipe path"),
    )
    .expect("read target crate metadata recipe");
    let mut values = recipe
        .lines()
        .filter_map(|line| line.rsplit_once('\t'))
        .filter(|(unit, _)| *unit == key)
        .map(|(_, value)| value);
    let metadata = values
        .next()
        .unwrap_or_else(|| panic!("refresh the release metadata recipe for {key}"));
    assert!(values.next().is_none(), "duplicate release unit {key}");
    assert!(
        metadata.len() == 16 && metadata.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid release metadata for {key}"
    );
    format!("metadata={metadata}")
}

fn exact_remaps(deps: &str, args: &[OsString], output: &Path) -> io::Result<()> {
    let prefixes: Vec<_> = args
        .iter()
        .filter_map(|arg| arg.to_str()?.strip_prefix("--remap-path-prefix="))
        .filter_map(|rule| rule.rsplit_once('='))
        .collect();
    let mut response = fs::File::create_new(output)?;
    // Rustc writes one standalone rule per input file. Those rules keep the
    // native spelling used by the source map, including any parent segments.
    for file in deps.lines().filter_map(|line| line.strip_suffix(':')) {
        let file = file.replace("\\ ", " ");
        let from = Path::new(&file);
        let mapped = prefixes
            .iter()
            .rev()
            .find_map(|(prefix, to)| {
                let rest = from.strip_prefix(prefix).ok()?;
                Some(if rest.as_os_str().is_empty() {
                    PathBuf::from(to)
                } else {
                    Path::new(to).join(rest)
                })
            })
            .unwrap_or_else(|| from.to_path_buf());
        let mapped = mapped.to_str().expect("source location must be UTF-8");
        if mapped.contains('\\') {
            writeln!(
                response,
                "--remap-path-prefix={file}={}",
                mapped.replace('\\', "/")
            )?;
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

fn run(compiler: &OsString, args: &mut Vec<OsString>) -> io::Result<i32> {
    let emit = args.iter().position(|arg| {
        arg.to_str()
            .is_some_and(|arg| arg.starts_with("--emit=dep-info,") && arg.contains("link"))
    });
    let metadata = args.windows(2).position(|pair| {
        pair[0] == "-C"
            && pair[1]
                .to_str()
                .is_some_and(|arg| arg.starts_with("metadata="))
    });
    if option(args, "--target").is_some_and(|path| path.ends_with("aarch64-skyline-switch.json")) {
        if let (Some(emit), Some(metadata)) = (emit, metadata) {
            args[metadata + 1] = release_metadata(args).into();
            let scratch = env::temp_dir().join(format!("tr-native-release-{}", std::process::id()));
            let files = ProbeFiles {
                deps: scratch.with_extension("d"),
                remaps: scratch.with_extension("rsp"),
            };
            let dep_only = format!("--emit=dep-info={}", files.deps.display());
            let original_emit = std::mem::replace(&mut args[emit], dep_only.into());
            let probe = Command::new(compiler).args(&*args).output()?;
            args[emit] = original_emit;
            if !probe.status.success() {
                io::stdout().write_all(&probe.stdout)?;
                io::stderr().write_all(&probe.stderr)?;
                return Ok(probe.status.code().unwrap_or(1));
            }
            exact_remaps(&fs::read_to_string(&files.deps)?, args, &files.remaps)?;
            let remaps = format!("@{}", files.remaps.display());
            let status = Command::new(compiler).args(&*args).arg(remaps).status()?;
            return Ok(status.code().unwrap_or(1));
        }
    }
    // Version queries and host build scripts/proc macros keep their Cargo args.
    Ok(Command::new(compiler)
        .args(args)
        .status()?
        .code()
        .unwrap_or(1))
}

fn main() -> io::Result<()> {
    let mut command = env::args_os().skip(1);
    let compiler = command.next().expect("Cargo did not supply a compiler");
    let mut args = command.collect();
    let status = run(&compiler, &mut args)?;
    std::process::exit(status)
}
