//! Atlassian Document Format (ADF) body builder.
//!
//! Minimal — paragraph split on blank line (`\n\n`), optional fenced JSON code
//! block for auto-context dump. Heading / list / inline mark conversions are
//! intentionally skipped — feedback dialog bodies are typically short free
//! text and this keeps the dependency surface tiny.

/// Plain text body + optional auto-context dump → ADF JSON (`doc` node).
///
/// Paragraphs split on `\n\n`. `auto_context` (e.g. diagnostics JSON) is
/// appended as a labeled `codeBlock` with `language: json`.
pub fn text_to_adf(body: &str, auto_context: Option<&str>) -> serde_json::Value {
    let mut content: Vec<serde_json::Value> = Vec::new();
    for para in body.split("\n\n").map(str::trim).filter(|s| !s.is_empty()) {
        content.push(serde_json::json!({
            "type": "paragraph",
            "content": [{ "type": "text", "text": para }]
        }));
    }
    if let Some(ctx) = auto_context {
        let trimmed = ctx.trim();
        if !trimmed.is_empty() {
            content.push(serde_json::json!({
                "type": "paragraph",
                "content": [{ "type": "text", "text": "자동 컨텍스트:" }]
            }));
            content.push(serde_json::json!({
                "type": "codeBlock",
                "attrs": { "language": "json" },
                "content": [{ "type": "text", "text": trimmed }]
            }));
        }
    }
    if content.is_empty() {
        content.push(serde_json::json!({ "type": "paragraph" }));
    }
    serde_json::json!({
        "type": "doc",
        "version": 1,
        "content": content,
    })
}

/// Plain text body → ADF JSON (`{ "body": { ... doc ... } }`) for the comment
/// endpoint. Each `\n` splits a paragraph (vs. `\n\n` in [`text_to_adf`]) —
/// comments are typically short and per-line splits match user mental model.
pub fn comment_text_to_adf_body(body: &str) -> serde_json::Value {
    let content: Vec<serde_json::Value> = body
        .split('\n')
        .map(|line| {
            serde_json::json!({
                "type": "paragraph",
                "content": [{ "type": "text", "text": line }],
            })
        })
        .collect();
    serde_json::json!({
        "body": {
            "type": "doc",
            "version": 1,
            "content": content,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adf_body_only_no_context() {
        let doc = text_to_adf("Hello world", None);
        let content = doc.get("content").and_then(|v| v.as_array()).unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "paragraph");
        assert_eq!(content[0]["content"][0]["text"], "Hello world");
    }

    #[test]
    fn adf_paragraph_split_on_blank_line() {
        let doc = text_to_adf("first para\n\nsecond para", None);
        let content = doc.get("content").and_then(|v| v.as_array()).unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["content"][0]["text"], "first para");
        assert_eq!(content[1]["content"][0]["text"], "second para");
    }

    #[test]
    fn adf_with_auto_context_appends_code_block() {
        let doc = text_to_adf("body", Some("{ \"k\": 1 }"));
        let content = doc.get("content").and_then(|v| v.as_array()).unwrap();
        assert_eq!(content.len(), 3);
        assert_eq!(content[1]["content"][0]["text"], "자동 컨텍스트:");
        assert_eq!(content[2]["type"], "codeBlock");
        assert_eq!(content[2]["attrs"]["language"], "json");
    }

    #[test]
    fn adf_empty_body_still_valid() {
        let doc = text_to_adf("", None);
        let content = doc.get("content").and_then(|v| v.as_array()).unwrap();
        assert_eq!(content.len(), 1);
    }

    #[test]
    fn comment_body_per_line_paragraphs() {
        let v = comment_text_to_adf_body("line1\nline2");
        let content = v["body"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["content"][0]["text"], "line1");
        assert_eq!(content[1]["content"][0]["text"], "line2");
    }
}
