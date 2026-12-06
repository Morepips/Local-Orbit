//! multi_edit: several exact text replacements in one file, all or nothing.
use serde_json::{json, Value};
pub const MAX_EDITS: usize = 20;
pub fn definitions() -> Vec<Value> { vec![
    json!({"type":"function","function":{"name":"multi_edit","description":"Make several exact text replacements in one existing text file in a single call. edits is a list of {old_text,new_text}, applied in order. Each old_text must match exactly once when it runs. If any edit fails the file is not changed. Maximum 20 edits. Relative paths start from the user's home directory. The user reviews each edit unless Full access is active.","parameters":{"type":"object","properties":{"path":{"type":"string"},"edits":{"type":"array","maxItems":20,"items":{"type":"object","properties":{"old_text":{"type":"string"},"new_text":{"type":"string"}},"required":["old_text","new_text"]}}},"required":["path","edits"]}}}),
] }
pub fn apply(content: &str, edits: Option<&Value>) -> Result<(String, usize), String> {
    let list = edits.and_then(Value::as_array).ok_or("edits must be a list.")?;
    if list.is_empty() { return Err("edits is empty.".into()); }
    if list.len() > MAX_EDITS { return Err(format!("At most {MAX_EDITS} edits per call.")); }
    let mut cur = content.to_string();
    for (i, e) in list.iter().enumerate() {
        let old = e.get("old_text").and_then(Value::as_str).ok_or(format!("Edit {} needs old_text.", i + 1))?;
        let new = e.get("new_text").and_then(Value::as_str).ok_or(format!("Edit {} needs new_text.", i + 1))?;
        if old.is_empty() { return Err(format!("Edit {} has empty old_text.", i + 1)); }
        cur = crate::tools::replace_once(&cur, old, new).map_err(|err| format!("Edit {} failed, file unchanged: {err}", i + 1))?;
    }
    Ok((cur, list.len()))
}
#[cfg(test)]
mod tests { use super::*;
    #[test] fn applies_in_order() { let r = apply("a b c", Some(&json!([{"old_text":"a","new_text":"x"},{"old_text":"c","new_text":"z"}]))).unwrap(); assert_eq!(r, ("x b z".to_string(), 2)); }
    #[test] fn one_bad_edit_fails_all() { assert!(apply("a b", Some(&json!([{"old_text":"a","new_text":"x"},{"old_text":"nope","new_text":"y"}]))).is_err()); }
    #[test] fn rejects_empty_missing_and_too_many() { assert!(apply("a", Some(&json!([]))).is_err()); assert!(apply("a", None).is_err()); let many: Vec<Value> = (0..21).map(|_| json!({"old_text":"a","new_text":"a"})).collect(); assert!(apply("a", Some(&Value::Array(many))).is_err()); }
    #[test] fn ambiguous_or_empty_old_text_fails() { assert!(apply("a a", Some(&json!([{"old_text":"a","new_text":"b"}]))).is_err()); assert!(apply("a", Some(&json!([{"old_text":"","new_text":"b"}]))).is_err()); }
    #[test] fn schema_is_valid() { assert_eq!(definitions().len(), 1); }
}