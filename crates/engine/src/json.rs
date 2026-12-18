//! Finding things in YouTube's deeply nested answers, whose shape changes without notice.
use serde_json::Value;
use std::collections::VecDeque;

const MAX_NODES: usize = 400_000;
static NULL: Value = Value::Null;

pub trait Look {
    /// The value at a dotted path, or null.
    fn at(&self, path: &str) -> &Value;
    fn list(&self, path: &str) -> &[Value];
    fn text(&self, path: &str) -> &str;
    /// A label in any of the forms YouTube uses: a string, `simpleText`, `content` or `runs`.
    fn label(&self, path: &str) -> String;
}

impl Look for Value {
    fn at(&self, path: &str) -> &Value {
        path.split('.').filter(|p| !p.is_empty()).fold(self, |v, p| match v {
            Value::Array(a) => p.parse::<usize>().ok().and_then(|i| a.get(i)).unwrap_or(&NULL),
            _ => v.get(p).unwrap_or(&NULL),
        })
    }
    fn list(&self, path: &str) -> &[Value] {
        self.at(path).as_array().map_or(&[], Vec::as_slice)
    }
    fn text(&self, path: &str) -> &str {
        self.at(path).as_str().unwrap_or("")
    }
    fn label(&self, path: &str) -> String {
        let v = self.at(path);
        let plain = v.as_str().or_else(|| v.get("simpleText")?.as_str()).or_else(|| v.get("content")?.as_str());
        match plain {
            Some(s) => s.trim().to_owned(),
            None => v.list("runs").iter().map(|r| r.text("text")).collect::<String>().trim().to_owned(),
        }
    }
}

fn children(v: &Value) -> Box<dyn DoubleEndedIterator<Item = &Value> + '_> {
    match v {
        Value::Array(a) => Box::new(a.iter()),
        Value::Object(o) => Box::new(o.values()),
        _ => Box::new(std::iter::empty()),
    }
}

/// The first node that passes `test`, nearest to the top first.
pub fn find<'a>(root: &'a Value, test: impl Fn(&Value) -> bool) -> Option<&'a Value> {
    let mut pending = VecDeque::from([root]);
    let mut left = MAX_NODES;
    while let Some(node) = pending.pop_front() {
        if test(node) {
            return Some(node);
        }
        left = left.checked_sub(1)?;
        pending.extend(children(node).filter(|c| c.is_object() || c.is_array()));
    }
    None
}
/// The first value stored under `key`, nearest to the top first.
pub fn find_key<'a>(root: &'a Value, key: &str) -> Option<&'a Value> {
    find(root, |v| v.get(key).is_some_and(|x| !x.is_null()))?.get(key)
}
/// Visits every object in document order. `visit` returns whether to go on inside it.
pub fn each<'a>(root: &'a Value, mut visit: impl FnMut(&'a serde_json::Map<String, Value>) -> bool) {
    let mut pending = vec![root];
    let mut left = MAX_NODES;
    while let Some(node) = pending.pop() {
        let Some(n) = left.checked_sub(1) else { return };
        left = n;
        if node.as_object().is_none_or(&mut visit) {
            pending.extend(children(node).rev());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_and_labels() {
        let v = json!({"a": [{"b": {"runs": [{"text": "One "}, {"text": "two"}]}}], "c": {"simpleText": " x "}, "d": {"content": "y"}});
        assert_eq!(v.label("a.0.b"), "One two");
        assert_eq!((v.label("c"), v.label("d"), v.label("nope.1")), ("x".into(), "y".into(), String::new()));
        assert!(v.at("a.7.b").is_null());
    }

    #[test]
    fn search_order() {
        let v = json!({"deep": {"er": {"k": 1}}, "near": {"k": 2}});
        assert_eq!(find_key(&v, "k"), Some(&json!(2)));
        let mut seen = vec![];
        each(&v, |o| {
            seen.extend(o.get("k").cloned());
            true
        });
        assert_eq!(seen, [json!(1), json!(2)], "document order");
    }
}
