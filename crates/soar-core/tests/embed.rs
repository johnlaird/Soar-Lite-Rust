//! The embedding interface: input made at the input phase, a command on the output link, the
//! update event, and the status the host gives back.
use soar_core::embed::{Agent, Val};
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn echo_command_round_trip() {
    let a = Rc::new(Agent::new());
    a.execute("sp {echo (state <s> ^io.input-link.value <v> ^io.output-link <ol>) --> (<ol> ^echo <e>) (<e> ^value <v>)}").unwrap();
    a.execute("sp {done (state <s> ^io.output-link.echo.status complete) --> (halt)}").unwrap();
    let h = a.add(a.input_link(), "value", Val::Int(42));
    assert_eq!(a.timetag(h), 0, "no timetag before the input phase");
    let seen = Rc::new(RefCell::new(vec![]));
    {
        let (a2, seen2) = (a.clone(), seen.clone());
        a.set_update_handler(Some(Box::new(move || {
            for c in a2.commands() {
                let v = a2.output().into_iter().find(|w| w.attr == "value" && Some(w.id) == match c.val { soar_core::sym::Sym::Id(n) => Some(n), _ => None }).map(|w| w.val_text);
                seen2.borrow_mut().push((c.attr.clone(), v));
                a2.add(soar_core::embed::Cid::K(match c.val { soar_core::sym::Sym::Id(n) => n, _ => 0 }), "status", Val::Str("complete".into()));
            }
        })))
        .unwrap();
    }
    let (printed, result) = a.execute("run 5").unwrap();
    assert!(result.contains("decision cycle"), "{}", result);
    assert!(printed.contains("halted") || a.take_prints().concat().contains("halted"));
    assert_eq!(*seen.borrow(), vec![("echo".to_string(), Some("42".to_string()))]);
    assert!(a.timetag(h) > 0);
}
