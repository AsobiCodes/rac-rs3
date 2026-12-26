//! Specialize only the area pipeline. Keep the ordinary room and actor shaders intact.
use std::borrow::Cow;

pub(super) fn apply(source: &str) -> Cow<'_, str> {
    if !source.contains("var strips=vec3f(0.);") || !source.contains("fn flashes(worldReceiver:") {
        return Cow::Borrowed(source);
    }
    let override_text = std::env::var_os("RAC_WGSL_DIR").and_then(|dir| {
        let path = std::path::Path::new(&dir).join("strip_response.wgsl");
        let text = std::fs::read_to_string(&path).ok()?;
        eprintln!("Area response from {}", path.display());
        Some(text)
    });
    let patches = override_text.as_deref().unwrap_or(include_str!("../strip_response.wgsl"));
    let mut out = source.replace("\r\n", "\n");
    // Each fragment replaces the lines between two unique, checked anchors.
    for block in patches.split("// BEGIN ").skip(1) {
        let (start, body) = block.split_once('\n').unwrap();
        let (body, end) = body.split_once("// END ").unwrap();
        let start = start.trim_end();
        let end = end.trim();
        assert_eq!(out.matches(start).count(), 1, "area start {start}");
        let a = out.find(start).unwrap() + start.len();
        let b = a + out[a..].find(end).expect("area end");
        out.replace_range(a..b, &format!("\n{body}"));
    }
    Cow::Owned(out)
}
