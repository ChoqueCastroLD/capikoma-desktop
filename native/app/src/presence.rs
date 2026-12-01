//! Who is where and what waits, read from `api/activity`: the people (not this person, one per person, the latest tab
//! first) and the outside agents at a work, a chapter or a page, the pages waiting for Manga LaMa, and all of it said in
//! one line. No network and no drawing here.

use std::collections::BTreeSet;

use crate::api::{Activity, AgentAt, Present};

/// An agent with no call for this long isn't working.
pub const IDLE_MS: u64 = 3 * 60_000;

/// One face: a person's or an agent's, with what its tooltip says.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// What its colours come from: a person's slug or name, an agent's id.
    pub seed: String,
    /// What its initials come from.
    pub name: String,
    pub agent: bool,
    /// A person's picture.
    pub image: Option<String>,
    pub tip: String,
}

impl Activity {
    /// As it arrives: this very run of the app is `me`, the same person's other tabs and PCs are around like anyone.
    pub fn mine(&mut self, tab: &str) {
        for t in self.people.iter_mut().filter(|t| t.me && t.tab != tab) {
            t.me = false;
            t.elsewhere = true;
        }
    }

    /// The people in work `p` (and chapter `ch`), or anywhere.
    pub fn people_at(&self, p: Option<&str>, ch: Option<&str>) -> Vec<&Present> {
        let mut seen = BTreeSet::new();
        self.people
            .iter()
            .filter(|t| !t.me && p.is_none_or(|p| t.project == p) && ch.is_none_or(|c| t.chapter == c))
            .filter(|t| seen.insert(t.user.map_or_else(|| t.name.clone(), |u| format!("#{u}"))))
            .collect()
    }

    /// The outside agents working in work `p` (and chapter `ch`).
    pub fn agents_at(&self, p: Option<&str>, ch: Option<&str>, now: u64) -> Vec<&AgentAt> {
        // (one circle an agent, on however many pages it has a session)
        let mut seen = BTreeSet::new();
        self.agents
            .iter()
            .filter(|a| !a.stopped && !(a.last > 0 && now.saturating_sub(a.last) >= IDLE_MS))
            .filter(|a| p.is_none_or(|p| a.project == p) && ch.is_none_or(|c| a.chapter == c))
            .filter(|a| a.id.is_empty() || seen.insert(a.id.as_str()))
            .collect()
    }

    /// Pages waiting for Manga LaMa: everywhere, in a work, or in one chapter of it.
    pub fn waiting_at(&self, p: Option<&str>, ch: Option<&str>) -> u64 {
        self.waiting
            .iter()
            .filter(|(w, _)| p.is_none_or(|p| p == w.as_str()))
            .flat_map(|(_, chs)| chs.iter())
            .filter(|(c, _)| ch.is_none_or(|ch| ch == c.as_str()))
            .map(|(_, n)| *n)
            .sum()
    }

    /// The faces at a place: the people, then the agents.
    pub fn faces(&self, p: Option<&str>, ch: Option<&str>, page: Option<&str>, now: u64, title: &dyn Fn(&str) -> String) -> Vec<Face> {
        let in_work = p.is_some();
        let mut out: Vec<Face> = self
            .people_at(p, ch)
            .into_iter()
            .filter(|t| page.is_none_or(|g| t.page == g))
            .map(|t| {
                let at = if page.is_some() { "en esta página".to_string() } else { where_es(&t.project, &t.chapter, &t.page, in_work, title) };
                Face {
                    seed: t.slug.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| t.name.clone()),
                    name: t.name.clone(),
                    agent: false,
                    image: t.image_url.clone().filter(|u| !u.is_empty()),
                    tip: match (at.is_empty(), t.elsewhere) {
                        (true, false) => t.name.clone(),
                        (false, false) => format!("{}: {at}", t.name),
                        (true, true) => "Tú, en otra PC".to_string(),
                        (false, true) => format!("Tú, en otra PC: {at}"),
                    },
                }
            })
            .collect();
        out.extend(self.agents_at(p, ch, now).into_iter().filter(|a| page.is_none_or(|g| a.page == g)).map(|a| {
            let at = if page.is_some() { String::new() } else { where_es(&a.project, &a.chapter, &a.page, in_work, title) };
            let doing = agent_tip(a);
            Face {
                // (Capibot: the same face on every run)
                seed: if a.capibot { crate::capibot::NAME.to_string() } else if a.id.is_empty() { a.name.clone() } else { a.id.clone() },
                name: a.name.clone(),
                agent: true,
                image: None,
                tip: if at.is_empty() { doing } else { format!("{doing}: {at}") },
            }
        }));
        out
    }

    /// In one line, what waits for a GPU or else who is working and where; empty when nobody is. `p`: only in that work.
    pub fn line(&self, p: Option<&str>, now: u64, title: &dyn Fn(&str) -> String) -> Line {
        let in_work = p.is_some();
        let place = |project: &str, chapter: &str, page: &str| {
            let w = where_es(project, chapter, page, in_work, title);
            if w.is_empty() { String::new() } else { format!(" en {w}") }
        };
        let mut who: Vec<String> = self.people_at(p, None).into_iter().map(|t| format!("{}{}", t.name, place(&t.project, &t.chapter, &t.page))).collect();
        who.extend(
            self.agents_at(p, None, now)
                .into_iter()
                .map(|a| format!("{}{}", if a.name.is_empty() { "Agente" } else { &a.name }, place(&a.project, &a.chapter, &a.page))),
        );
        let waiting = self.waiting_at(p, None);
        let pcs = self.workers.len();
        // (what waits is what can be acted on; who is there, the faces beside it say)
        let text = if waiting > 0 {
            let w = crate::library::plural(waiting as usize, "página espera", "páginas esperan");
            format!("{w} Manga LaMa{}", if pcs > 0 { "" } else { ": ninguna PC con GPU" })
        } else {
            let first = who.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
            if who.len() > 2 { format!("{first} y {} más", who.len() - 2) } else { first }
        };
        if text.is_empty() {
            return Line::default();
        }
        let mut tip = who;
        tip.push("Clic: las PCs con GPU".into());
        Line { text, tip: tip.join("\n"), waiting, starved: waiting > 0 && pcs == 0 }
    }
}

/// The activity line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub text: String,
    pub tip: String,
    pub waiting: u64,
    /// They wait and no PC is there to take them.
    pub starved: bool,
}

/// Where someone is, in words: "c003 / p012" inside a work, with the work's title otherwise.
pub fn where_es(project: &str, chapter: &str, page: &str, in_work: bool, title: &dyn Fn(&str) -> String) -> String {
    let work = if in_work || project.is_empty() { String::new() } else { title(project) };
    let ch = chapter.rsplit('/').next().unwrap_or("");
    [work.as_str(), ch, page].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" / ")
}

/// An agent in words: "Claude de Ana trabajando en Limpieza", "… en pausa".
pub fn agent_tip(a: &AgentAt) -> String {
    let name = if a.name.is_empty() { "Agente" } else { &a.name };
    if a.paused {
        return format!("{name} en pausa");
    }
    match crate::follow::step_for_call(&a.what).and_then(step_name) {
        Some(s) => format!("{name} trabajando en {s}"),
        None => format!("{name} trabajando"),
    }
}

fn step_name(s: &str) -> Option<&'static str> {
    match s {
        "clean" => Some("Limpieza"),
        "texts" => Some("Textos"),
        "review" => Some("Revisión"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn title(p: &str) -> String {
        format!("Obra {p}")
    }

    fn person(name: &str, user: u64, p: &str, ch: &str, pg: &str) -> Present {
        Present { name: name.into(), user: Some(user), project: p.into(), chapter: ch.into(), page: pg.into(), ..Present::default() }
    }

    fn agent(name: &str, p: &str, ch: &str, pg: &str, last: u64) -> AgentAt {
        AgentAt { name: name.into(), id: name.into(), project: p.into(), chapter: ch.into(), page: pg.into(), last, ..AgentAt::default() }
    }

    const NOW: u64 = 10_000_000;

    #[test]
    fn people_once_each_and_not_me() {
        let a = Activity {
            people: vec![
                person("Ana", 1, "w", "c1", "p1"),
                person("Ana", 1, "w", "c2", ""),
                Present { me: true, ..person("Yo", 2, "w", "c1", "p1") },
                person("Bea", 3, "x", "c9", ""),
            ],
            ..Activity::default()
        };
        assert_eq!(a.people_at(Some("w"), None).iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Ana"]);
        assert_eq!(a.people_at(Some("w"), Some("c1")).len(), 1);
        // (Ana's latest tab is c1: the second one doesn't count again, whichever chapter is asked for)
        assert_eq!(a.people_at(None, None).len(), 2);
    }

    #[test]
    fn my_other_pc_counts_and_this_one_doesnt() {
        let me = |tab: &str, pg: &str| Present { me: true, tab: tab.into(), ..person("Yo", 2, "w", "c1", pg) };
        let mut a = Activity { people: vec![me("nat1", "p1"), me("nat2", "p7")], ..Activity::default() };
        a.mine("nat1");
        let f = a.faces(Some("w"), None, None, NOW, &title);
        assert_eq!(f.iter().map(|x| x.tip.as_str()).collect::<Vec<_>>(), ["Tú, en otra PC: c1 / p7"]);
    }

    #[test]
    fn an_idle_or_stopped_agent_isnt_working() {
        let a = Activity {
            agents: vec![
                agent("Viva", "w", "c1", "p1", NOW - 1000),
                agent("Dormida", "w", "c1", "p1", NOW - IDLE_MS),
                AgentAt { stopped: true, ..agent("Parada", "w", "c1", "p1", NOW) },
            ],
            ..Activity::default()
        };
        assert_eq!(a.agents_at(Some("w"), None, NOW).iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Viva"]);
        let twice = Activity { agents: vec![agent("Viva", "w", "c1", "p1", NOW), agent("Viva", "w", "c1", "p2", NOW)], ..Activity::default() };
        assert_eq!(twice.agents_at(Some("w"), None, NOW).len(), 1, "one circle in the work");
        assert!(a.agents_at(Some("x"), None, NOW).is_empty());
    }

    #[test]
    fn faces_at_a_page_and_their_tips() {
        let a = Activity {
            people: vec![person("Ana", 1, "w", "tomo/c1", "p1"), person("Bea", 3, "w", "tomo/c1", "p2")],
            agents: vec![agent("Claude", "w", "tomo/c1", "p1", NOW)],
            ..Activity::default()
        };
        let f = a.faces(Some("w"), Some("tomo/c1"), Some("p1"), NOW, &title);
        assert_eq!(f.iter().map(|x| (x.seed.as_str(), x.agent)).collect::<Vec<_>>(), [("Ana", false), ("Claude", true)]);
        assert_eq!(f[0].tip, "Ana: en esta página");
        assert_eq!(f[1].tip, "Claude trabajando");
        let f = a.faces(None, None, None, NOW, &title);
        assert_eq!(f[0].tip, "Ana: Obra w / c1 / p1");
        let f = a.faces(Some("w"), None, None, NOW, &title);
        assert_eq!(f[0].tip, "Ana: c1 / p1");
    }

    #[test]
    fn waiting_by_place() {
        let mut waiting = BTreeMap::new();
        waiting.insert("w".to_string(), BTreeMap::from([("c1".to_string(), 2), ("c2".to_string(), 3)]));
        waiting.insert("x".to_string(), BTreeMap::from([("c1".to_string(), 1)]));
        let a = Activity { waiting, ..Activity::default() };
        assert_eq!(a.waiting_at(None, None), 6);
        assert_eq!(a.waiting_at(Some("w"), None), 5);
        assert_eq!(a.waiting_at(Some("w"), Some("c2")), 3);
    }

    #[test]
    fn the_line_says_the_first_two_and_what_waits() {
        let mut a = Activity {
            people: vec![person("Ana", 1, "w", "c1", "p1"), person("Bea", 3, "w", "c2", "")],
            agents: vec![agent("Claude", "w", "c1", "p1", NOW)],
            ..Activity::default()
        };
        let l = a.line(Some("w"), NOW, &title);
        assert_eq!(l.text, "Ana en c1 / p1, Bea en c2 y 1 más");
        assert!(l.tip.contains("Claude en c1 / p1"));
        assert_eq!(l.waiting, 0);
        a.people.clear();
        a.agents.clear();
        assert_eq!(a.line(None, NOW, &title), Line::default());
        a.waiting.insert("w".to_string(), BTreeMap::from([("c1".to_string(), 2)]));
        let l = a.line(None, NOW, &title);
        assert_eq!(l.text, "2 páginas esperan Manga LaMa: ninguna PC con GPU");
        assert!(l.starved && l.tip.contains("las PCs con GPU"));
        a.workers.push(crate::api::Worker::default());
        let l = a.line(None, NOW, &title);
        assert_eq!(l.text, "2 páginas esperan Manga LaMa");
        assert!(!l.starved);
    }

    #[test]
    fn an_agent_says_what_it_does() {
        assert_eq!(agent_tip(&AgentAt { name: "Claude".into(), paused: true, ..AgentAt::default() }), "Claude en pausa");
        assert_eq!(agent_tip(&AgentAt::default()), "Agente trabajando");
    }
}
