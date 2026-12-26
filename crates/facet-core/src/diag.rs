use crate::json_escape;

#[derive(Clone, Debug)]
pub struct Patch {
    pub kind: String, // "replace_line" | "insert_before" | "delete_line"
    pub line: usize,  // 1-based
    pub old: String,
    pub new: String,
    pub why: String,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub err: String,
    pub sev: String, // "error" | "warn"
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub tok: usize,
    pub byte: usize,
    pub op: String,
    pub id_kv: Vec<(String, i64)>,
    pub got: String,
    pub want: String,
    pub patch: Option<Patch>,
}

impl Diagnostic {
    pub fn to_json(&self) -> String {
        let id_str = if self.id_kv.is_empty() {
            "{}".to_string()
        } else {
            let parts: Vec<String> = self
                .id_kv
                .iter()
                .map(|(k, v)| format!("\"{}\":{}", json_escape(k), v))
                .collect();
            format!("{{{}}}", parts.join(","))
        };
        let patch_str = match &self.patch {
            None => "null".to_string(),
            Some(p) => format!(
                "{{\"kind\":\"{}\",\"line\":{},\"old\":\"{}\",\"new\":\"{}\",\"why\":\"{}\"}}",
                json_escape(&p.kind),
                p.line,
                json_escape(&p.old),
                json_escape(&p.new),
                json_escape(&p.why),
            ),
        };
        format!(
            "{{\"v\":1,\"ok\":false,\"err\":\"{}\",\"sev\":\"{}\",\"file\":\"{}\",\"line\":{},\"col\":{},\"tok\":{},\"byte\":{},\"op\":\"{}\",\"id\":{},\"got\":\"{}\",\"want\":\"{}\",\"patch\":{}}}",
            json_escape(&self.err),
            json_escape(&self.sev),
            json_escape(&self.file),
            self.line,
            self.col,
            self.tok,
            self.byte,
            json_escape(&self.op),
            id_str,
            json_escape(&self.got),
            json_escape(&self.want),
            patch_str,
        )
    }
}

/// Apply deterministic non-overlapping patches emitted by `facetc`.
/// Returns `(patched_source, applied_count)`.
pub fn apply_patches(source: &str, diags: &[Diagnostic]) -> (String, usize) {
    let had_trailing_nl = source.ends_with('\n');
    let mut lines: Vec<String> = source.lines().map(|s| s.to_string()).collect();

    // Collect patches sorted descending by line number so insertions/deletions don't shift earlier lines.
    // On the same line: apply replace_line before delete_line before insert_before, and dedupe deletes.
    let mut patches: Vec<&Patch> = diags.iter().filter_map(|d| d.patch.as_ref()).collect();
    let kind_rank = |k: &str| match k {
        "insert_before" => 2,
        "delete_line" => 1,
        _ => 0,
    };
    patches.sort_by(|a, b| b.line.cmp(&a.line).then_with(|| kind_rank(&a.kind).cmp(&kind_rank(&b.kind))));

    let mut applied = 0usize;
    let mut seen_replace_lines = std::collections::HashSet::new();
    let delete_lines: std::collections::HashSet<usize> = patches
        .iter()
        .filter(|p| p.kind == "delete_line" && p.line > 0)
        .map(|p| p.line)
        .collect();
    let mut seen_delete_lines = std::collections::HashSet::new();
    let mut seen_inserts = std::collections::HashSet::new();

    // Pre-combine multiple cap-mask updates targeting the same `P` line
    let mut p_line_mask: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
    for p in &patches {
        if p.kind == "replace_line" && p.old.starts_with("P ") && p.new.starts_with("P ") {
            if let Ok(m) = p.new[2..].trim().parse::<u32>() {
                let entry = p_line_mask.entry(p.line).or_insert_with(|| {
                    p.old[2..].trim().parse::<u32>().unwrap_or(0)
                });
                *entry |= m;
            }
        }
    }

    for p in patches {
        if p.line == 0 {
            continue;
        }
        match p.kind.as_str() {
            "replace_line" => {
                if delete_lines.contains(&p.line) || !seen_replace_lines.insert(p.line) {
                    continue;
                }
                if p.line <= lines.len() {
                    if let Some(combined) = p_line_mask.get(&p.line) {
                        lines[p.line - 1] = format!("P {}", combined);
                    } else {
                        lines[p.line - 1] = p.new.clone();
                    }
                    applied += 1;
                }
            }
            "insert_before" => {
                if !seen_inserts.insert((p.line, p.new.as_str())) {
                    continue;
                }
                let idx = (p.line - 1).min(lines.len());
                lines.insert(idx, p.new.clone());
                applied += 1;
            }
            "delete_line" => {
                if !seen_delete_lines.insert(p.line) {
                    continue;
                }
                if p.line <= lines.len() {
                    lines.remove(p.line - 1);
                    applied += 1;
                }
            }
            _ => {}
        }
    }

    let mut out = lines.join("\n");
    if had_trailing_nl && !out.is_empty() {
        out.push('\n');
    }
    (out, applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apply_patches_dedupes_identical_inserts() {
        let src = "m t 1 1\nQ\n";
        let mk = |why: &str| Diagnostic {
            err: "E_CAP".into(),
            sev: "error".into(),
            file: "t".into(),
            line: 2,
            col: 1,
            tok: 0,
            byte: 0,
            op: "Q".into(),
            id_kv: vec![],
            got: "".into(),
            want: "".into(),
            patch: Some(Patch {
                kind: "insert_before".into(),
                line: 2,
                old: "".into(),
                new: "P 512".into(),
                why: why.into(),
            }),
        };
        let (out, n) = apply_patches(src, &[mk("a"), mk("b")]);
        assert_eq!(n, 1);
        assert_eq!(out, "m t 1 1\nP 512\nQ\n");
    }
}
