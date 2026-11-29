use crate::common::PYTHON;
use std::process::Command;

#[test]
fn the_python_tools_name_their_text_encoding_and_line_ending() {
    let output = Command::new(PYTHON)
        .args(["-I", "-B", "tools/test_text_io.py"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap_or_else(|error| panic!("the text I/O gate needs {PYTHON}: {error}"));
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "test_text_io.py failed:\n{text}");
}
