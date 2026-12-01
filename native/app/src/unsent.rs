//! The texts' live ops on their way to the server, kept on this PC by page until it takes them (`nothing to save,
//! nothing lost`): an edit made offline survives leaving the page and closing the app, and goes when the server
//! answers. One post at a time, oldest first, so they arrive in the order they were made. Pure: the posting and the
//! file are the editor's and `platform::save_kept`'s.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::Value;
use web_time::Instant;

/// How soon a post that didn't go is tried again.
pub const RETRY: Duration = Duration::from_secs(5);

/// What the server's answer to a post means for its ops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Taken,
    /// The server wasn't reached, had a problem or asks to sign in: they wait.
    Later,
    /// The server refuses them (the page is gone, the op is wrong): sending them again can't help.
    Refused,
}

impl Answer {
    pub fn of(status: Option<u16>) -> Answer {
        match status {
            None => Answer::Taken,
            Some(0 | 401 | 408 | 429) => Answer::Later,
            Some(s) if s >= 500 => Answer::Later,
            Some(_) => Answer::Refused,
        }
    }
}

/// What the status line says of the person's changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Word {
    #[default]
    Nothing,
    Saving,
    Saved,
    /// The server can't be reached: they wait on this PC.
    Waiting,
}

#[derive(Debug, Default)]
pub struct Unsent {
    pages: BTreeMap<String, Vec<Value>>,
    /// The post on its way: (page, how many of its first ops).
    sending: Option<(String, usize)>,
    retry_at: Option<Instant>,
}

impl Unsent {
    /// What was kept, as `to_json` wrote it (anything else: nothing kept).
    pub fn from_json(json: &str) -> Unsent {
        Unsent { pages: serde_json::from_str(json).unwrap_or_default(), ..Unsent::default() }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.pages).unwrap_or_default()
    }

    pub fn push(&mut self, page: &str, ops: Vec<Value>) {
        if !ops.is_empty() {
            self.pages.entry(page.to_string()).or_default().extend(ops);
        }
    }

    /// The ops of page `page` the server hasn't taken yet.
    pub fn of(&self, page: &str) -> Vec<Value> {
        self.pages.get(page).cloned().unwrap_or_default()
    }

    /// Everything kept, page by page, emptied (the ops of this run, joined to what an earlier one kept).
    pub fn drain(&mut self) -> Vec<(String, Vec<Value>)> {
        std::mem::take(&mut self.pages).into_iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// A post didn't go and they wait for the next try: what the status line says.
    pub fn waiting(&self) -> bool {
        self.retry_at.is_some() && !self.pages.is_empty()
    }

    /// The next post to make now, if any: (page, ops).
    pub fn next(&mut self, now: Instant) -> Option<(String, Vec<Value>)> {
        if self.sending.is_some() || self.retry_at.is_some_and(|t| now < t) {
            return None;
        }
        let (page, ops) = self.pages.iter().next()?;
        self.sending = Some((page.clone(), ops.len()));
        Some((page.clone(), ops.clone()))
    }

    /// The next post of one entry, the page's oldest: (page, it).
    pub fn next_one(&mut self, now: Instant) -> Option<(String, Value)> {
        if self.sending.is_some() || self.retry_at.is_some_and(|t| now < t) {
            return None;
        }
        let (page, ops) = self.pages.iter().next()?;
        self.sending = Some((page.clone(), 1));
        Some((page.clone(), ops.first()?.clone()))
    }

    /// The post on its way answered. -> they were taken after having had to wait (worth saying).
    pub fn answered(&mut self, a: Answer, now: Instant) -> bool {
        let Some((page, n)) = self.sending.take() else { return false };
        if a == Answer::Later {
            self.retry_at = Some(now + RETRY);
            return false;
        }
        if let Some(ops) = self.pages.get_mut(&page) {
            ops.drain(..n.min(ops.len()));
            if ops.is_empty() {
                self.pages.remove(&page);
            }
        }
        let waited = self.retry_at.take().is_some();
        waited && a == Answer::Taken && self.pages.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn op(n: u32) -> Value {
        json!({"op": format!("a#{n}"), "layer": "lang_es/f", "kind": "props", "data": {"dx": 1}})
    }

    #[test]
    fn what_each_answer_means() {
        assert_eq!(Answer::of(None), Answer::Taken);
        for s in [0, 401, 429, 500, 503] {
            assert_eq!(Answer::of(Some(s)), Answer::Later, "{s}");
        }
        for s in [400, 403, 404] {
            assert_eq!(Answer::of(Some(s)), Answer::Refused, "{s}");
        }
    }

    #[test]
    fn one_post_at_a_time_in_order_and_nothing_lost_until_taken() {
        let t = Instant::now();
        let mut u = Unsent::default();
        assert_eq!(u.next(t), None);
        u.push("w/c/p1", vec![op(1), op(2)]);
        let (page, ops) = u.next(t).unwrap();
        assert_eq!((page.as_str(), ops.len()), ("w/c/p1", 2));
        // one on its way: the next waits; made meanwhile, it stays for after
        u.push("w/c/p1", vec![op(3)]);
        assert_eq!(u.next(t), None);
        // not reached: kept, said on the status line, tried again in a moment
        assert!(!u.answered(Answer::of(Some(0)), t));
        assert!(u.waiting());
        assert_eq!(u.next(t), None);
        let (_, ops) = u.next(t + RETRY).unwrap();
        assert_eq!(ops.iter().map(|o| o["op"].as_str().unwrap()).collect::<Vec<_>>(), ["a#1", "a#2", "a#3"]);
        // taken: only those; having waited, it is said
        u.push("w/c/p1", vec![op(4)]);
        assert!(!u.answered(Answer::Taken, t + RETRY), "one more still to go");
        assert_eq!(u.of("w/c/p1"), [op(4)]);
        u.next(t + RETRY).unwrap();
        assert!(!u.answered(Answer::Taken, t + RETRY), "the wait was said already");
        assert!(u.is_empty());
    }

    #[test]
    fn one_entry_at_a_time_oldest_first() {
        let t = Instant::now();
        let mut u = Unsent::default();
        u.push("w/c/p1", vec![op(1), op(2)]);
        assert_eq!(u.next_one(t).unwrap().1, op(1));
        assert_eq!(u.next_one(t), None);
        u.answered(Answer::Later, t);
        assert_eq!(u.next_one(t + RETRY).unwrap().1, op(1), "not taken: the same again");
        u.answered(Answer::Taken, t + RETRY);
        assert_eq!(u.of("w/c/p1"), [op(2)]);
        assert_eq!(u.next_one(t + RETRY).unwrap().1, op(2));
        u.answered(Answer::Taken, t + RETRY);
        assert!(u.is_empty());
    }

    #[test]
    fn taken_after_waiting_is_said_once_all_went() {
        let t = Instant::now();
        let mut u = Unsent::default();
        u.push("w/c/p1", vec![op(1)]);
        u.next(t).unwrap();
        u.answered(Answer::Later, t);
        u.next(t + RETRY).unwrap();
        assert!(u.answered(Answer::Taken, t + RETRY));
        assert!(!u.waiting());
    }

    #[test]
    fn refused_ops_are_not_sent_again() {
        let t = Instant::now();
        let mut u = Unsent::default();
        u.push("w/c/p1", vec![op(1)]);
        u.push("w/c/p2", vec![op(2)]);
        assert_eq!(u.next(t).unwrap().0, "w/c/p1");
        u.answered(Answer::of(Some(404)), t);
        assert_eq!(u.next(t).unwrap().0, "w/c/p2");
    }

    #[test]
    fn kept_across_a_restart() {
        let mut u = Unsent::default();
        u.push("w/c/p1", vec![op(1)]);
        u.push("w/c/p2", vec![op(2)]);
        let mut back = Unsent::from_json(&u.to_json());
        assert_eq!((back.of("w/c/p1"), back.of("w/c/p2")), (vec![op(1)], vec![op(2)]));
        assert_eq!(back.next(Instant::now()).unwrap().1, [op(1)]);
        // a damaged file: nothing, not a crash
        assert!(Unsent::from_json("{no").is_empty());
    }
}
