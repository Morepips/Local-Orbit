use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub fn definition() -> Value {
    json!({"type":"function","function":{
        "name":"tally",
        "description":"Calculate exact counts by category from individual source entries. Use one row per item and source. Use nonnegative quantities. Add requested units, exclude cancelled or ignored rows, subtract units already supplied. No files or commands.",
        "parameters":{"type":"object","properties":{
            "entries":{"type":"array","minItems":1,"maxItems":200,"items":{
                "type":"object","properties":{
                    "source":{"type":"string","maxLength":100},
                    "category":{"type":"string","maxLength":80},
                    "quantity":{"type":"integer","minimum":0},
                    "action":{"type":"string","enum":["add","exclude","subtract"]}
                },"required":["source","category","quantity","action"],"additionalProperties":false
            }}
        },"required":["entries"],"additionalProperties":false}
    }})
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Add,
    Exclude,
    Subtract,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    source: String,
    category: String,
    quantity: i64,
    action: Action,
}

pub fn run(args: &Value) -> Result<String, String> {
    let rows = args["entries"]
        .as_array()
        .filter(|r| (1..=200).contains(&r.len()))
        .ok_or("Supply between 1 and 200 entries.")?;
    let mut totals = BTreeMap::<String, i64>::new();
    let mut total = 0i64;
    let mut excluded = 0;
    for (i, row) in rows.iter().enumerate() {
        let entry: Entry = serde_json::from_value(row.clone())
            .map_err(|e| format!("Invalid entry {}: {e}", i + 1))?;
        let key = entry.category.trim().to_lowercase();
        if key.is_empty()
            || key.chars().count() > 80
            || entry.source.trim().is_empty()
            || entry.source.chars().count() > 100
        {
            return Err(format!(
                "Entry {} needs a short source and category.",
                i + 1
            ));
        }
        if entry.quantity < 0 {
            return Err("Use a nonnegative quantity and action add, subtract or exclude.".into());
        }
        let delta = match entry.action {
            Action::Add => entry.quantity,
            Action::Subtract => -entry.quantity,
            Action::Exclude => {
                excluded += 1;
                continue;
            }
        };
        let count = totals.entry(key).or_default();
        *count = count
            .checked_add(delta)
            .ok_or("Category total out of range.")?;
        total = total.checked_add(delta).ok_or("Total out of range.")?;
    }
    Ok(json!({"by_category":totals,"net_total":total,"entries_counted":rows.len()-excluded,"entries_excluded":excluded}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combines_categories_and_deductions() {
        let result = run(&json!({"entries":[
            {"source":"A","category":"Boxes","action":"add","quantity":9},
            {"source":"B","category":"boxes ","action":"add","quantity":3},
            {"source":"stock","category":"boxes","action":"subtract","quantity":2},
            {"source":"cancelled","category":"bags","quantity":16,"action":"exclude"},
            {"source":"B","category":"bags","action":"add","quantity":4}
        ]}))
        .unwrap();
        let parsed: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(
            parsed,
            json!({"by_category":{"boxes":10,"bags":4},"net_total":14,"entries_counted":4,"entries_excluded":1})
        );
    }
    #[test]
    fn refuses_partial_counts_and_overflow() {
        assert!(run(&json!({"entries":[]})).is_err());
        assert!(run(&json!({"entries":[{"category":"a","action":"add","quantity":9}]})).is_err());
        assert!(run(&json!({"entries":[{"source":"x","category":"a","action":"add","quantity":i64::MAX},{"source":"y","category":"a","action":"add","quantity":1}]})).is_err());
    }
}
