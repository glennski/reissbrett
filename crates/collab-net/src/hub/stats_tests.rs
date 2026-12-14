//! What the hub says about its open files, for the server's memory report.

use std::collections::HashMap;
use std::sync::mpsc::channel;

use reissbrett_collab::{Limits, Server};
use reissbrett_doc::Document;

use super::{Admission, Backend, Closing, Hub, HubIn, InFlight, Room};

struct Nothing;

impl Backend for Nothing {
    fn admit(&mut self, _file: &str, _token: &str) -> Result<Admission, String> {
        Err("no".into())
    }

    fn open(&mut self, _file: &str) -> Result<Server, String> {
        Err("no".into())
    }

    fn closing(&self) -> Closing {
        Closing::Restarting
    }
}

fn room(name: &str) -> Room {
    let mut doc = Document::new(name);
    doc.repair();
    Room::new(Server::new(doc, "", Limits::default()))
}

#[test]
fn every_open_file_is_reported_with_the_size_of_its_document() {
    let mut hub = Hub {
        in_flight: InFlight(Default::default()),
        backend: Nothing,
        rooms: HashMap::from([("a".to_string(), room("A")), ("b".to_string(), room("B"))]),
        conns: HashMap::new(),
        local: None,
        outbox: Vec::new(),
        barred: HashMap::new(),
    };
    let (tx, rx) = channel();
    hub.handle(HubIn::Stats(tx));
    let mut rooms = rx.recv().unwrap();
    rooms.sort_by(|x, y| x.file.cmp(&y.file));
    assert_eq!(rooms.iter().map(|r| r.file.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    assert!(rooms.iter().all(|r| r.nodes > 0 && r.people == 0), "a repaired document has its page; nobody is in it");
}
