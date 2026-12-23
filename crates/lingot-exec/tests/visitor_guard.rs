//! Issue #5 : `session.visitor` posé sur un fil ne survit pas à son gardien :
//! jamais d'un appelant à l'autre.
use lingot_exec::{current_visitor, enter_visitor};
use std::sync::Arc;

#[test]
fn a_guard_gives_back_what_was_there() {
    assert_eq!(current_visitor(), None);
    {
        let _a = enter_visitor(Some(Arc::from("ana")));
        assert_eq!(current_visitor().as_deref(), Some("ana"));
        {
            // Une page `cache` : aucun navigateur, même sous un autre.
            let _none = enter_visitor(None);
            assert_eq!(current_visitor(), None);
        }
        assert_eq!(current_visitor().as_deref(), Some("ana"));
    }
    assert_eq!(current_visitor(), None);
    // Un autre fil ne voit pas celui-ci.
    let _b = enter_visitor(Some(Arc::from("bob")));
    assert_eq!(std::thread::spawn(current_visitor).join().unwrap(), None);
}
