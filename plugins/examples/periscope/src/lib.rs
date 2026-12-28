//! Periscope tickets: the reference plugin for the network capability (API 8). It reads projects and
//! tickets from a server the user allowed and shows them in a docked panel. It only reads.
//!
//! The requests it makes (the host adds the access token, `Authorization: Bearer …`):
//!
//! - `GET /api/projects` → `[{"id", "key"?, "name"}]`, or `{"projects": [...]}`
//! - `GET /api/projects/{id}/issues` → `[{"id", "key"?, "title", "status"?, "description"?, "url"?}]`,
//!   or `{"issues": [...]}`

use std::cell::RefCell;

use figcraft_plugin_sdk::{Input, Result, Value, entry, http_request, json, open_url, show_ui};

/// The most tickets listed at once (a panel's list takes 64 options).
const LISTED: usize = 60;
/// Every status.
const ANY: &str = "All";

#[derive(Clone, Default)]
struct Project {
    id: String,
    title: String,
}

#[derive(Clone, Default)]
struct Ticket {
    id: String,
    key: String,
    title: String,
    status: String,
    description: String,
    url: String,
}

impl Ticket {
    /// Its line in the list.
    fn line(&self) -> String {
        let status = if self.status.is_empty() { String::new() } else { format!(" [{}]", self.status) };
        label(&format!("{} {}{status}", self.key, self.title))
    }
}

/// What the panel shows; the module stays loaded while it is open.
#[derive(Default)]
struct State {
    origin: String,
    projects: Vec<Project>,
    project: String,
    tickets: Vec<Ticket>,
    query: String,
    status: String,
    selected: String,
    /// A request is out.
    loading: bool,
    /// Why the last request gave nothing.
    problem: String,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// `text` as one line a panel takes: no control characters, at most 80 characters.
fn label(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(80).collect::<String>().trim().to_string()
}

fn text(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// An id that can go into a path.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The list in an answer: the array itself, or under `key`.
fn items<'a>(answer: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    answer.as_array().or_else(|| answer.get(key).and_then(Value::as_array)).ok_or_else(|| format!("the server's answer holds no {key}"))
}

fn projects(answer: &Value) -> Result<Vec<Project>> {
    let one = |p: &Value| {
        let (id, key, name) = (text(p, "id"), text(p, "key"), text(p, "name"));
        let title = label(&if key.is_empty() { name } else { format!("{key} · {name}") });
        (safe_id(&id) && !title.is_empty()).then_some(Project { id, title })
    };
    Ok(items(answer, "projects")?.iter().filter_map(one).take(LISTED).collect())
}

fn tickets(answer: &Value) -> Result<Vec<Ticket>> {
    let one = |t: &Value| {
        let id = text(t, "id");
        let key = text(t, "key");
        safe_id(&id).then(|| Ticket {
            key: if key.is_empty() { id.clone() } else { key },
            title: text(t, "title"),
            status: label(&text(t, "status")),
            description: text(t, "description"),
            url: text(t, "url"),
            id,
        })
    };
    Ok(items(answer, "issues")?.iter().filter_map(one).collect())
}

impl State {
    fn shown(&self) -> impl Iterator<Item = &Ticket> {
        let query = self.query.to_lowercase();
        self.tickets
            .iter()
            .filter(move |t| self.status.is_empty() || self.status == ANY || t.status == self.status)
            .filter(move |t| query.is_empty() || format!("{} {}", t.key, t.title).to_lowercase().contains(&query))
    }

    fn selected(&self) -> Option<&Ticket> {
        self.tickets.iter().find(|t| t.id == self.selected)
    }

    /// The panel for what is known now.
    fn panel(&self) -> Value {
        let note = |label: &str| json!({"type": "note", "label": label});
        let button = |name: &str, label: &str| json!({"type": "button", "name": name, "label": label});
        let mut controls = Vec::new();
        if self.origin.is_empty() {
            controls.push(note("Allow your Periscope server in Plugins ▸ Manage plugins and enter its access token, then press Retry."));
            controls.push(button("retry", "Retry"));
        } else if !self.problem.is_empty() {
            controls.push(note(&self.problem.chars().take(400).collect::<String>()));
            controls.push(button("retry", "Retry"));
        } else if !self.projects.is_empty() {
            let titles: Vec<&str> = self.projects.iter().map(|p| p.title.as_str()).collect();
            let current = self.projects.iter().find(|p| p.id == self.project).map_or("", |p| p.title.as_str());
            controls.push(json!({"type": "select", "name": "project", "label": "Project", "options": titles, "value": current}));
            controls.push(button("load", "Load tickets"));
        }
        if self.loading {
            controls.push(note("Loading…"));
        } else if !self.tickets.is_empty() && self.problem.is_empty() {
            let mut statuses = vec![ANY.to_string()];
            for t in self.tickets.iter().filter(|t| !t.status.is_empty()) {
                if !statuses.contains(&t.status) && statuses.len() < LISTED {
                    statuses.push(t.status.clone());
                }
            }
            let status = if statuses.contains(&self.status) { self.status.as_str() } else { ANY };
            controls.push(json!({"type": "text", "name": "query", "label": "Search", "value": self.query}));
            controls.push(json!({"type": "select", "name": "status", "label": "Status", "options": statuses, "value": status}));
            let lines: Vec<String> = self.shown().take(LISTED).map(Ticket::line).collect();
            if lines.is_empty() {
                controls.push(note("No tickets match."));
            } else {
                let current = self.selected().map(Ticket::line).filter(|l| lines.contains(l)).unwrap_or_default();
                let more = self.shown().count().saturating_sub(lines.len());
                controls.push(json!({"type": "list", "name": "ticket", "label": "Tickets", "options": lines, "value": current}));
                if more > 0 {
                    controls.push(note(&format!("{more} more: narrow the search.")));
                }
            }
            if let Some(t) = self.selected() {
                controls.push(note(&label(&format!("{} {}", t.key, t.title))));
                if !t.status.is_empty() {
                    controls.push(note(&format!("Status: {}", t.status)));
                }
                let body: String = t.description.chars().map(|c| if c.is_control() { ' ' } else { c }).take(900).collect();
                if !body.trim().is_empty() {
                    controls.push(note(body.trim()));
                }
                controls.push(button("open", "Open in browser"));
            }
        } else if !self.project.is_empty() && self.problem.is_empty() {
            controls.push(note("No tickets."));
        }
        json!({"title": "Periscope", "placement": "sidebar", "controls": controls})
    }

    /// Ask for `path` on the server; the answer comes back under `id`.
    fn ask(&mut self, id: &str, path: &str) {
        self.problem.clear();
        match http_request(&json!({"id": id, "url": format!("{}{path}", self.origin)})) {
            Ok(()) => self.loading = true,
            Err(why) => self.problem = why,
        }
    }

    fn start(&mut self, origins: &[String]) {
        self.origin = origins.first().cloned().unwrap_or_default();
        self.tickets.clear();
        self.projects.clear();
        self.problem.clear();
        self.loading = false;
        if !self.origin.is_empty() {
            self.ask("projects", "/api/projects");
        }
    }

    fn load(&mut self) {
        let Some(project) = self.projects.iter().find(|p| p.id == self.project).map(|p| p.id.clone()) else { return };
        self.tickets.clear();
        self.selected.clear();
        self.ask("issues", &format!("/api/projects/{project}/issues"));
    }

    /// An answer arrived.
    fn answered(&mut self, id: &str, answer: Result<Value>) {
        self.loading = false;
        let taken = answer.and_then(|a| match id {
            "projects" => {
                self.projects = projects(&a)?;
                self.project = self.projects.first().map(|p| p.id.clone()).unwrap_or_default();
                if self.projects.is_empty() {
                    return Err("the server has no projects for this token".to_string());
                }
                Ok(())
            }
            _ => {
                self.tickets = tickets(&a)?;
                Ok(())
            }
        });
        if let Err(why) = taken {
            self.problem = why;
        }
    }

    /// A control was used.
    fn used(&mut self, control: &str, value: &Value, origins: &[String]) -> Result<()> {
        let chosen = value.as_str().unwrap_or_default();
        match control {
            "retry" => self.start(origins),
            "project" => {
                self.project = self.projects.iter().find(|p| p.title == chosen).map(|p| p.id.clone()).unwrap_or_default();
                self.load();
            }
            "load" => self.load(),
            "query" => self.query = chosen.to_string(),
            "status" => self.status = chosen.to_string(),
            "ticket" => self.selected = self.tickets.iter().find(|t| t.line() == chosen).map(|t| t.id.clone()).unwrap_or_default(),
            "open" => {
                if let Some(t) = self.selected() {
                    // The server's own address for it when it gives one; the host refuses any
                    // origin the user didn't allow.
                    let url = if t.url.is_empty() { format!("{}/issues/{}", self.origin, t.id) } else { t.url.clone() };
                    open_url(&url)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn run(input: Input) -> Result<Value> {
    STATE.with_borrow_mut(|state| {
        if let Some(r) = &input.response {
            state.answered(&r.id, r.json());
        } else if let Some(e) = &input.event {
            state.used(&e.control, &e.value, &input.origins)?;
        } else {
            *state = State::default();
            state.start(&input.origins);
        }
        show_ui(&state.panel())?;
        Ok(json!({"projects": state.projects.len(), "tickets": state.tickets.len(), "problem": state.problem}))
    })
}

entry!(run);

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> State {
        let mut s = State { origin: "https://periscope.test".into(), ..State::default() };
        s.answered("projects", Ok(json!({"projects": [{"id": "p1", "key": "RSB", "name": "Board"}, {"id": "../x", "name": "no"}]})));
        s.answered(
            "issues",
            Ok(json!([{"id": "1", "key": "RSB-1", "title": "Folders", "status": "Done"}, {"id": "2", "key": "RSB-2", "title": "Presence\nnow", "status": "Open"}])),
        );
        s
    }

    fn labels(panel: &Value) -> Vec<String> {
        panel["controls"].as_array().into_iter().flatten().map(|c| text(c, "label")).collect()
    }

    #[test]
    fn answers_become_projects_tickets_and_a_filtered_list() {
        let mut s = loaded();
        assert_eq!((s.projects.len(), s.project.as_str(), s.tickets.len()), (1, "p1", 2));
        s.status = "Open".into();
        assert_eq!(s.shown().map(Ticket::line).collect::<Vec<_>>(), ["RSB-2 Presence now [Open]"]);
        s.query = "nothing".into();
        assert!(labels(&s.panel()).contains(&"No tickets match.".to_string()));
    }

    #[test]
    fn a_failed_answer_is_said_with_a_way_to_try_again() {
        let mut s = loaded();
        s.answered("issues", Err("the server answered 401".into()));
        let panel = s.panel();
        assert_eq!(labels(&panel)[..2], ["the server answered 401".to_string(), "Retry".to_string()]);
    }

    #[test]
    fn without_an_allowed_server_it_says_what_to_do() {
        let mut s = State::default();
        s.start(&[]);
        assert_eq!(labels(&s.panel())[1], "Retry");
    }
}
